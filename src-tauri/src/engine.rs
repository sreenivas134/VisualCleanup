use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use rayon::prelude::*;

use crate::cache::{AppCache, CachedFingerprint};
use crate::compression::{
    aspect_ratio_compatible, compute_ssim, verify_image_compression, verify_video_compression,
};
use crate::hasher::{
    compute_dhash, compute_phash, compute_sharpness, full_blake3, hamming_distance,
    load_oriented_image, partial_blake3, BkTree,
};
use crate::models::{
    ClutterItem, ClutterKind, DuplicateFolderEntry, DuplicateFolderGroup, DuplicateGroup,
    FolderWaste, MatchKind, MediaCategory, ScanConfig, ScanProgress, ScanResult, ScanStats,
    ScannedFile,
};
use crate::ranker::{assemble_group, score_file, GroupMemberInput};
use crate::scanner::{read_image_exif, walk_roots};
use crate::video::{extract_video_keyframes, is_ffmpeg_available, probe_video};

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]];
            x = self.parent[x];
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[rb] = ra;
        }
    }
}

pub fn run_full_scan<F>(
    scan_id: String,
    config: &ScanConfig,
    cache: &AppCache,
    cancel_flag: &Arc<AtomicBool>,
    mut emit_progress: F,
) -> ScanResult
where
    F: FnMut(ScanProgress) + Send,
{
    let start = Instant::now();
    let ffmpeg_available = is_ffmpeg_available();

    // -------------------------------------------------------------------------
    // STAGE 1: Recursive Folder Traversal (with Cloud Stub Guard & Sidecars)
    // -------------------------------------------------------------------------
    emit_progress(ScanProgress {
        scan_id: scan_id.clone(),
        phase: "walking".to_string(),
        message: "Traversing folders, linking sidecars & checking cloud stubs…".to_string(),
        files_discovered: 0,
        files_processed: 0,
        folders_scanned: 0,
        groups_found: 0,
        reclaimable_bytes: 0,
        percent: 2.0,
    });

    let walk = walk_roots(config, cancel_flag, |files_count, folders_count| {
        emit_progress(ScanProgress {
            scan_id: scan_id.clone(),
            phase: "walking".to_string(),
            message: format!("Discovered {files_count} files across {folders_count} folders…"),
            files_discovered: files_count,
            files_processed: 0,
            folders_scanned: folders_count,
            groups_found: 0,
            reclaimable_bytes: 0,
            percent: 12.0,
        });
    });

    let mut files = walk.files;
    let total_files = files.len();
    let total_bytes_scanned: u64 = files.iter().map(|f| f.size).sum();

    // -------------------------------------------------------------------------
    // STAGE 2: 3-Stage Exact Duplicate Funnel (Size -> Partial -> Full BLAKE3)
    // -------------------------------------------------------------------------
    emit_progress(ScanProgress {
        scan_id: scan_id.clone(),
        phase: "exact".to_string(),
        message: format!("Checking {total_files} files for exact duplicates…"),
        files_discovered: total_files,
        files_processed: 0,
        folders_scanned: walk.folders_scanned,
        groups_found: 0,
        reclaimable_bytes: 0,
        percent: 20.0,
    });

    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, f) in files.iter().enumerate() {
        by_size.entry(f.size).or_default().push(idx);
    }

    let size_collision_indices: Vec<usize> = by_size
        .values()
        .filter(|g| g.len() > 1)
        .flat_map(|g| g.iter().copied())
        .collect();

    let partial_hashes: Vec<(usize, Option<String>)> = size_collision_indices
        .par_iter()
        .map(|&idx| {
            if cancel_flag.load(Ordering::Relaxed) {
                return (idx, None);
            }
            let f = &files[idx];
            (idx, partial_blake3(Path::new(&f.path), f.size))
        })
        .collect();

    let mut by_partial: HashMap<(u64, String), Vec<usize>> = HashMap::new();
    for (idx, ph_opt) in partial_hashes {
        if let Some(ph) = ph_opt {
            by_partial.entry((files[idx].size, ph)).or_default().push(idx);
        }
    }

    let full_hash_candidates: Vec<usize> = by_partial
        .values()
        .filter(|g| g.len() > 1)
        .flat_map(|g| g.iter().copied())
        .collect();

    let full_hashes: Vec<(usize, Option<String>)> = full_hash_candidates
        .par_iter()
        .map(|&idx| {
            if cancel_flag.load(Ordering::Relaxed) {
                return (idx, None);
            }
            let f = &files[idx];
            if let Some(cached) = cache.get_fingerprint(&f.path, f.size, f.mtime_ms) {
                if cached.full_hash.is_some() {
                    return (idx, cached.full_hash);
                }
            }
            let h = full_blake3(Path::new(&f.path));
            (idx, h)
        })
        .collect();

    let mut by_full_hash: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, h_opt) in full_hashes {
        if let Some(h) = h_opt {
            files[idx].full_hash = Some(h.clone());
            by_full_hash.entry(h).or_default().push(idx);
        }
    }

    let exact_media_indices: Vec<usize> = by_full_hash
        .values()
        .filter(|g| g.len() > 1)
        .flat_map(|g| g.iter().copied())
        .filter(|&i| files[i].category != MediaCategory::Other)
        .collect();

    enrich_media_metadata(&mut files, &exact_media_indices, cache, false, cancel_flag);

    let mut groups: Vec<DuplicateGroup> = Vec::new();
    let mut exact_redundant_indices: HashSet<usize> = HashSet::new();

    for indices in by_full_hash.values() {
        if indices.len() < 2 {
            continue;
        }
        let members: Vec<GroupMemberInput<'_>> = indices
            .iter()
            .map(|&idx| GroupMemberInput {
                file: &files[idx],
                similarity_pct: 100.0,
                compression: None,
            })
            .collect();
        let group = assemble_group(MatchKind::Exact, members, &config.preferred_folders);
        let keeper_id = group.items[0].id.clone();
        for &idx in indices {
            if files[idx].id != keeper_id {
                exact_redundant_indices.insert(idx);
            }
        }
        groups.push(group);
    }

    // Detect Duplicate Folders (directories whose exact contents are 100% identical)
    let duplicate_folders = detect_duplicate_folders(&files);

    let exact_reclaimable: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    emit_progress(ScanProgress {
        scan_id: scan_id.clone(),
        phase: "perceptual".to_string(),
        message: format!(
            "Found {} exact groups. Analyzing sharpness, compressed copies & bursts…",
            groups.len()
        ),
        files_discovered: total_files,
        files_processed: exact_media_indices.len(),
        folders_scanned: walk.folders_scanned,
        groups_found: groups.len(),
        reclaimable_bytes: exact_reclaimable,
        percent: 42.0,
    });

    // -------------------------------------------------------------------------
    // STAGE 3 & 4: Perceptual Fingerprinting, Sharpness & SSIM Compression
    // -------------------------------------------------------------------------
    let need_image_analysis = config.include_compressed || config.include_similar || config.scan_clutter;

    if need_image_analysis && !cancel_flag.load(Ordering::Relaxed) {
        let image_indices: Vec<usize> = (0..files.len())
            .filter(|i| {
                files[*i].category == MediaCategory::Image && !exact_redundant_indices.contains(i)
            })
            .collect();

        let video_indices: Vec<usize> = (0..files.len())
            .filter(|i| {
                files[*i].category == MediaCategory::Video && !exact_redundant_indices.contains(i)
            })
            .collect();

        enrich_media_metadata(&mut files, &image_indices, cache, true, cancel_flag);

        if config.include_compressed || config.include_similar {
            emit_progress(ScanProgress {
                scan_id: scan_id.clone(),
                phase: "compression".to_string(),
                message: format!(
                    "Clustering {} photos & verifying compressed versions with SSIM…",
                    image_indices.len()
                ),
                files_discovered: total_files,
                files_processed: image_indices.len(),
                folders_scanned: walk.folders_scanned,
                groups_found: groups.len(),
                reclaimable_bytes: groups.iter().map(|g| g.reclaimable_bytes).sum(),
                percent: 68.0,
            });

            let photo_groups =
                cluster_and_verify_images(&files, &image_indices, config, cancel_flag);
            groups.extend(photo_groups);

            if ffmpeg_available && video_indices.len() > 1 && !cancel_flag.load(Ordering::Relaxed) {
                emit_progress(ScanProgress {
                    scan_id: scan_id.clone(),
                    phase: "videos".to_string(),
                    message: format!(
                        "Analyzing {} videos for compressed & trimmed copies…",
                        video_indices.len()
                    ),
                    files_discovered: total_files,
                    files_processed: image_indices.len() + video_indices.len(),
                    folders_scanned: walk.folders_scanned,
                    groups_found: groups.len(),
                    reclaimable_bytes: groups.iter().map(|g| g.reclaimable_bytes).sum(),
                    percent: 84.0,
                });

                enrich_media_metadata(&mut files, &video_indices, cache, true, cancel_flag);
                let video_groups =
                    cluster_and_verify_videos(&files, &video_indices, config, cancel_flag);
                groups.extend(video_groups);
            }
        }
    }

    // Optional "Compare Across Folders Only" filter (Find Externally)
    if config.compare_across_roots_only && config.roots.len() > 1 {
        groups.retain(|g| {
            let distinct_roots: HashSet<&str> = g.items.iter().map(|i| i.root.as_str()).collect();
            distinct_roots.len() > 1
        });
    }

    // Smart Mobile Clutter Finder (Screenshots, Blurry Photos, Space Hogs)
    let clutter_items = if config.scan_clutter && !cancel_flag.load(Ordering::Relaxed) {
        detect_smart_clutter(&files)
    } else {
        Vec::new()
    };

    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| b.items.len().cmp(&a.items.len()))
    });

    // Aggregate stats & Top Wasted Folders
    let mut exact_groups = 0usize;
    let mut compressed_groups = 0usize;
    let mut similar_groups = 0usize;
    let mut exact_reclaimable_bytes = 0u64;
    let mut compressed_reclaimable_bytes = 0u64;
    let mut similar_reclaimable_bytes = 0u64;
    let mut image_reclaimable_bytes = 0u64;
    let mut video_reclaimable_bytes = 0u64;
    let mut other_reclaimable_bytes = 0u64;
    let mut folder_waste_map: HashMap<String, (usize, u64)> = HashMap::new();

    for g in &groups {
        match g.match_kind {
            MatchKind::Exact => {
                exact_groups += 1;
                exact_reclaimable_bytes += g.reclaimable_bytes;
            }
            MatchKind::Compressed => {
                compressed_groups += 1;
                compressed_reclaimable_bytes += g.reclaimable_bytes;
            }
            MatchKind::Similar => {
                similar_groups += 1;
                similar_reclaimable_bytes += g.reclaimable_bytes;
            }
        }
        match g.category {
            MediaCategory::Image => image_reclaimable_bytes += g.reclaimable_bytes,
            MediaCategory::Video => video_reclaimable_bytes += g.reclaimable_bytes,
            MediaCategory::Other => other_reclaimable_bytes += g.reclaimable_bytes,
        }

        for item in g.items.iter().skip(1) {
            let folder_key = if item.parent_rel.is_empty() {
                "(Root Folder)".to_string()
            } else {
                item.parent_rel.clone()
            };
            let entry = folder_waste_map.entry(folder_key).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += item.size;
        }
    }

    let mut top_wasted_folders: Vec<FolderWaste> = folder_waste_map
        .into_iter()
        .map(|(folder_path, (duplicate_count, reclaimable_bytes))| FolderWaste {
            folder_path,
            duplicate_count,
            reclaimable_bytes,
        })
        .collect();
    top_wasted_folders.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));
    top_wasted_folders.truncate(20);

    let total_reclaimable_bytes =
        exact_reclaimable_bytes + compressed_reclaimable_bytes + similar_reclaimable_bytes;

    let result = ScanResult {
        scan_id: scan_id.clone(),
        roots: config.roots.clone(),
        protected_roots: config.protected_roots.clone(),
        created_at: Utc::now().to_rfc3339(),
        stats: ScanStats {
            total_files_scanned: total_files,
            total_folders_scanned: walk.folders_scanned,
            total_bytes_scanned,
            exact_groups,
            compressed_groups,
            similar_groups,
            exact_reclaimable_bytes,
            compressed_reclaimable_bytes,
            similar_reclaimable_bytes,
            total_reclaimable_bytes,
            image_reclaimable_bytes,
            video_reclaimable_bytes,
            other_reclaimable_bytes,
            skipped_unreadable: walk.skipped_unreadable,
            skipped_cloud_placeholders: walk.skipped_cloud_placeholders,
            duplicate_folder_groups: duplicate_folders.len(),
            clutter_items_count: clutter_items.len(),
            duration_ms: start.elapsed().as_millis() as u64,
            ffmpeg_available,
        },
        groups,
        duplicate_folders,
        clutter_items,
        top_wasted_folders,
    };

    let _ = cache.save_session(&result);

    emit_progress(ScanProgress {
        scan_id,
        phase: "complete".to_string(),
        message: "Scan complete".to_string(),
        files_discovered: total_files,
        files_processed: total_files,
        folders_scanned: walk.folders_scanned,
        groups_found: result.groups.len(),
        reclaimable_bytes: total_reclaimable_bytes,
        percent: 100.0,
    });

    result
}

/// Identifies subdirectories (with >= 2 files) whose exact file contents are 100% identical.
fn detect_duplicate_folders(files: &[ScannedFile]) -> Vec<DuplicateFolderGroup> {
    let mut by_dir: HashMap<String, Vec<&ScannedFile>> = HashMap::new();
    for f in files {
        let dir_path = Path::new(&f.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        if !dir_path.is_empty() {
            by_dir.entry(dir_path).or_default().push(f);
        }
    }

    // Group directories by their exact content signature (sorted (size, full_hash) pairs).
    // Only directories where every direct file has a known full_hash can be exact folder twins.
    let mut by_sig: HashMap<String, Vec<(String, String, bool, u64, Vec<String>)>> = HashMap::new();

    for (dir_path, dir_files) in by_dir {
        if dir_files.len() < 2 {
            continue;
        }
        if !dir_files.iter().all(|f| f.full_hash.is_some()) {
            continue;
        }
        let mut parts: Vec<String> = dir_files
            .iter()
            .map(|f| format!("{}:{}", f.size, f.full_hash.as_deref().unwrap_or("")))
            .collect();
        parts.sort();
        let sig = blake3::hash(parts.join("|").as_bytes()).to_hex().to_string();

        let total_bytes: u64 = dir_files.iter().map(|f| f.size).sum();
        let rel_path = dir_files[0].parent_rel.clone();
        let is_protected = dir_files.iter().any(|f| f.is_protected);
        let file_paths: Vec<String> = dir_files.iter().map(|f| f.path.clone()).collect();

        by_sig
            .entry(sig)
            .or_default()
            .push((dir_path, rel_path, is_protected, total_bytes, file_paths));
    }

    let mut out = Vec::new();
    for mut entries in by_sig.into_values() {
        if entries.len() < 2 {
            continue;
        }
        // Pin protected folders first, then shorter paths
        entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.len().cmp(&b.1.len())));
        let folder_bytes = entries[0].3;
        let file_count = entries[0].4.len();
        let reclaimable_bytes = folder_bytes * (entries.len() as u64 - 1);

        let folders = entries
            .into_iter()
            .map(|(folder_path, rel_path, is_protected, _, file_paths)| {
                let display_rel = if rel_path.is_empty() {
                    folder_path.clone()
                } else {
                    rel_path
                };
                DuplicateFolderEntry {
                    folder_path,
                    rel_path: display_rel,
                    is_protected,
                    file_paths,
                }
            })
            .collect();

        out.push(DuplicateFolderGroup {
            id: uuid::Uuid::new_v4().to_string(),
            file_count,
            folder_bytes,
            reclaimable_bytes,
            folders,
        });
    }

    out.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));
    out
}

/// Surfaces mobile clutter beyond duplicates: Screenshots/Recordings, Blurry Photos, and Top Space Hogs.
fn detect_smart_clutter(files: &[ScannedFile]) -> Vec<ClutterItem> {
    let mut clutter = Vec::new();

    for f in files {
        let lower_name = f.file_name.to_lowercase();
        let lower_path = f.rel_path.to_lowercase();

        // 1. Screenshots & Screen Recordings
        let is_named_screenshot = lower_name.contains("screenshot")
            || lower_name.contains("screen shot")
            || lower_name.contains("screen_shot")
            || lower_name.contains("screen recording")
            || lower_name.contains("screen_recording")
            || lower_name.contains("screenrecording")
            || lower_name.starts_with("rpreplay_")
            || lower_path.contains("/screenshots/")
            || lower_path.contains("\\screenshots\\");

        let is_mobile_png_screen = f.category == MediaCategory::Image
            && f.extension == "png"
            && !f.meta.has_exif
            && f.meta
                .width
                .zip(f.meta.height)
                .map(|(w, h)| {
                    let ratio = (w.max(h) as f64) / (w.min(h).max(1) as f64);
                    w.max(h) >= 1000 && (1.72..=2.25).contains(&ratio)
                })
                .unwrap_or(false);

        if (f.category == MediaCategory::Image || f.category == MediaCategory::Video)
            && (is_named_screenshot || is_mobile_png_screen)
        {
            clutter.push(ClutterItem {
                id: format!("scr_{}", f.id),
                path: f.path.clone(),
                rel_path: f.rel_path.clone(),
                parent_rel: f.parent_rel.clone(),
                file_name: f.file_name.clone(),
                extension: f.extension.clone(),
                size: f.size,
                mtime_ms: f.mtime_ms,
                category: f.category,
                meta: f.meta.clone(),
                clutter_kind: ClutterKind::Screenshot,
                reason: if f.category == MediaCategory::Video {
                    "Screen Recording".to_string()
                } else {
                    "Screenshot".to_string()
                },
                is_protected: f.is_protected,
                sidecar_paths: f.sidecar_paths.clone(),
            });
        }

        // 2. Blurry / Out-of-Focus Photos (Laplacian variance < 45.0 on photos >= 200px)
        if f.category == MediaCategory::Image && !is_named_screenshot {
            if let Some(sharp) = f.meta.sharpness_score {
                let min_dim = f
                    .meta
                    .width
                    .zip(f.meta.height)
                    .map(|(w, h)| w.min(h))
                    .unwrap_or(0);
                if min_dim >= 200 && sharp < 45.0 {
                    clutter.push(ClutterItem {
                        id: format!("blur_{}", f.id),
                        path: f.path.clone(),
                        rel_path: f.rel_path.clone(),
                        parent_rel: f.parent_rel.clone(),
                        file_name: f.file_name.clone(),
                        extension: f.extension.clone(),
                        size: f.size,
                        mtime_ms: f.mtime_ms,
                        category: f.category,
                        meta: f.meta.clone(),
                        clutter_kind: ClutterKind::BlurryPhoto,
                        reason: format!("Low sharpness ({sharp:.1})"),
                        is_protected: f.is_protected,
                        sidecar_paths: f.sidecar_paths.clone(),
                    });
                }
            }
        }
    }

    // 3. Top 50 Space Hogs (largest videos & files >= 10 MB, or top 20 if folder is smaller)
    let mut largest: Vec<&ScannedFile> = files
        .iter()
        .filter(|f| f.size >= 10 * 1024 * 1024)
        .collect();
    if largest.is_empty() {
        largest = files
            .iter()
            .filter(|f| f.size >= 1024 * 1024)
            .collect();
    }
    largest.sort_by(|a, b| b.size.cmp(&a.size));
    for f in largest.into_iter().take(50) {
        clutter.push(ClutterItem {
            id: format!("hog_{}", f.id),
            path: f.path.clone(),
            rel_path: f.rel_path.clone(),
            parent_rel: f.parent_rel.clone(),
            file_name: f.file_name.clone(),
            extension: f.extension.clone(),
            size: f.size,
            mtime_ms: f.mtime_ms,
            category: f.category,
            meta: f.meta.clone(),
            clutter_kind: ClutterKind::SpaceHog,
            reason: match f.category {
                MediaCategory::Video => "Large Video".to_string(),
                MediaCategory::Image => "Large Image".to_string(),
                MediaCategory::Other => "Large File".to_string(),
            },
            is_protected: f.is_protected,
            sidecar_paths: f.sidecar_paths.clone(),
        });
    }

    clutter
}

fn enrich_media_metadata(
    files: &mut [ScannedFile],
    indices: &[usize],
    cache: &AppCache,
    compute_perceptual: bool,
    cancel_flag: &Arc<AtomicBool>,
) {
    let snapshots: Vec<(usize, String, u64, i64, MediaCategory, String)> = indices
        .iter()
        .map(|&i| {
            let f = &files[i];
            (
                i,
                f.path.clone(),
                f.size,
                f.mtime_ms,
                f.category,
                f.meta.format_label.clone(),
            )
        })
        .collect();

    let processed = AtomicUsize::new(0);
    let results: Vec<(usize, CachedFingerprint)> = snapshots
        .par_iter()
        .filter_map(|(idx, path_str, size, mtime_ms, category, fmt_label)| {
            if cancel_flag.load(Ordering::Relaxed) {
                return None;
            }
            processed.fetch_add(1, Ordering::Relaxed);

            if let Some(cached) = cache.get_fingerprint(path_str, *size, *mtime_ms) {
                let perceptual_ready = match category {
                    MediaCategory::Image => {
                        cached.phash.is_some()
                            && cached.dhash.is_some()
                            && cached.meta.sharpness_score.is_some()
                    }
                    MediaCategory::Video => !cached.video_keyframes.is_empty(),
                    MediaCategory::Other => true,
                };
                if !compute_perceptual || perceptual_ready {
                    return Some((*idx, cached));
                }
            }

            let path = Path::new(path_str);
            let mut meta = crate::models::MediaMetadata::default();
            meta.format_label = fmt_label.clone();

            let mut phash = None;
            let mut dhash = None;
            let mut video_keyframes = Vec::new();

            match category {
                MediaCategory::Image => {
                    read_image_exif(path, &mut meta);
                    if let Ok((w, h)) = image::image_dimensions(path) {
                        if matches!(meta.orientation, 5 | 6 | 7 | 8) {
                            meta.width = Some(h);
                            meta.height = Some(w);
                        } else {
                            meta.width = Some(w);
                            meta.height = Some(h);
                        }
                    }
                    if compute_perceptual {
                        if let Some(img) = load_oriented_image(path, meta.orientation) {
                            if meta.width.is_none() {
                                meta.width = Some(img.width());
                                meta.height = Some(img.height());
                            }
                            phash = Some(compute_phash(&img));
                            dhash = Some(compute_dhash(&img));
                            meta.sharpness_score = Some(compute_sharpness(&img));
                        }
                    }
                }
                MediaCategory::Video => {
                    if let Some(info) = probe_video(path) {
                        meta.width = info.width;
                        meta.height = info.height;
                        meta.duration_sec = info.duration_sec;
                        meta.bitrate_bps = info.bitrate_bps;
                        meta.video_codec = info.video_codec;
                        meta.fps = info.fps;
                        meta.date_taken = info.creation_time;
                        meta.has_exif = meta.date_taken.is_some();
                        if compute_perceptual {
                            let dur = info.duration_sec.unwrap_or(0.0);
                            let frames = extract_video_keyframes(path, dur);
                            video_keyframes = frames.iter().map(compute_phash).collect();
                        }
                    }
                }
                MediaCategory::Other => {}
            }

            let fp = CachedFingerprint {
                full_hash: None,
                phash,
                dhash,
                video_keyframes,
                meta,
            };
            let _ = cache.put_fingerprint(path_str, *size, *mtime_ms, &fp);
            Some((*idx, fp))
        })
        .collect();

    for (idx, fp) in results {
        files[idx].meta = fp.meta;
        if fp.phash.is_some() {
            files[idx].phash = fp.phash;
        }
        if fp.dhash.is_some() {
            files[idx].dhash = fp.dhash;
        }
        if !fp.video_keyframes.is_empty() {
            files[idx].video_keyframes = fp.video_keyframes;
        }
    }
}

fn cluster_and_verify_images(
    files: &[ScannedFile],
    image_indices: &[usize],
    config: &ScanConfig,
    cancel_flag: &Arc<AtomicBool>,
) -> Vec<DuplicateGroup> {
    let valid: Vec<usize> = image_indices
        .iter()
        .copied()
        .filter(|&i| files[i].phash.is_some() && files[i].dhash.is_some())
        .collect();

    if valid.len() < 2 {
        return Vec::new();
    }

    let threshold = config.similarity_threshold.clamp(60, 99);
    let max_phash_dist: u32 = (((100 - threshold) as f64 / 100.0) * 64.0)
        .round()
        .clamp(4.0, 16.0) as u32;
    let max_dhash_dist: u32 = max_phash_dist + 4;

    let mut tree = BkTree::new();
    for (local_idx, &file_idx) in valid.iter().enumerate() {
        tree.insert(files[file_idx].phash.unwrap(), local_idx);
    }

    let mut uf = UnionFind::new(valid.len());
    let mut pair_sim: HashMap<(usize, usize), f64> = HashMap::new();

    for (local_a, &file_a) in valid.iter().enumerate() {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }
        let ph_a = files[file_a].phash.unwrap();
        let dh_a = files[file_a].dhash.unwrap();

        for (local_b, p_dist) in tree.query(ph_a, max_phash_dist) {
            if local_b <= local_a {
                continue;
            }
            let file_b = valid[local_b];
            let dh_b = files[file_b].dhash.unwrap();
            let d_dist = hamming_distance(dh_a, dh_b);

            if d_dist <= max_dhash_dist {
                let combined_dist = (p_dist + d_dist) as f64;
                let sim_pct = ((1.0 - combined_dist / 128.0) * 100.0).clamp(0.0, 100.0);
                uf.union(local_a, local_b);
                pair_sim.insert((file_a.min(file_b), file_a.max(file_b)), sim_pct);
            }
        }
    }

    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for (local_idx, &file_idx) in valid.iter().enumerate() {
        let root = uf.find(local_idx);
        clusters.entry(root).or_default().push(file_idx);
    }

    let candidate_clusters: Vec<Vec<usize>> = clusters
        .into_values()
        .filter(|c| c.len() >= 2)
        .collect();

    candidate_clusters
        .par_iter()
        .filter_map(|cluster| {
            if cancel_flag.load(Ordering::Relaxed) {
                return None;
            }

            let &master_idx = cluster.iter().max_by(|&&a, &&b| {
                let sa = score_file(&files[a], &config.preferred_folders).0;
                let sb = score_file(&files[b], &config.preferred_folders).0;
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            })?;

            let master = &files[master_idx];
            let master_img = load_oriented_image(Path::new(&master.path), master.meta.orientation);

            let mut compressed_members: Vec<GroupMemberInput<'_>> = Vec::new();
            let mut similar_members: Vec<GroupMemberInput<'_>> = Vec::new();

            for &idx in cluster {
                if idx == master_idx {
                    continue;
                }
                let cand = &files[idx];
                let key = (master_idx.min(idx), master_idx.max(idx));
                let hash_sim = pair_sim.get(&key).copied().unwrap_or(90.0);

                let ssim_opt = if let Some(ref m_img) = master_img {
                    load_oriented_image(Path::new(&cand.path), cand.meta.orientation)
                        .map(|c_img| compute_ssim(m_img, &c_img))
                } else {
                    None
                };

                if let Some(ssim) = ssim_opt {
                    let visual_sim = ((ssim * 100.0).max(hash_sim)).min(99.9);
                    if let Some(comp) = verify_image_compression(master, cand, ssim) {
                        compressed_members.push(GroupMemberInput {
                            file: cand,
                            similarity_pct: (ssim * 100.0).min(99.9),
                            compression: Some(comp),
                        });
                    } else if ssim >= (config.similarity_threshold as f64 / 100.0) - 0.14 {
                        similar_members.push(GroupMemberInput {
                            file: cand,
                            similarity_pct: visual_sim,
                            compression: None,
                        });
                    }
                } else {
                    similar_members.push(GroupMemberInput {
                        file: cand,
                        similarity_pct: hash_sim,
                        compression: None,
                    });
                }
            }

            let mut out_groups = Vec::new();
            if config.include_compressed && !compressed_members.is_empty() {
                let mut members = vec![GroupMemberInput {
                    file: master,
                    similarity_pct: 100.0,
                    compression: None,
                }];
                members.extend(compressed_members);
                out_groups.push(assemble_group(
                    MatchKind::Compressed,
                    members,
                    &config.preferred_folders,
                ));
            }
            if config.include_similar && !similar_members.is_empty() {
                let mut members = vec![GroupMemberInput {
                    file: master,
                    similarity_pct: 100.0,
                    compression: None,
                }];
                members.extend(similar_members);
                out_groups.push(assemble_group(
                    MatchKind::Similar,
                    members,
                    &config.preferred_folders,
                ));
            }

            if out_groups.is_empty() {
                None
            } else {
                Some(out_groups)
            }
        })
        .flatten()
        .collect()
}

/// Checks whether `short` video keyframes match a subsequence of `long` video keyframes
/// (detects trimmed clips where 1–15s were cut off the start or end).
fn best_subsequence_match(a: &[u64], b: &[u64]) -> (usize, f64) {
    let mut best_matches = 0usize;
    let mut best_avg_dist = 64.0f64;

    // Try aligned offsets (-2..=2) so trimmed start/end clips still align keyframes
    for shift in -2isize..=2isize {
        let mut matched = 0usize;
        let mut dist_sum = 0u32;
        let mut pairs = 0usize;
        for (i, &ha) in a.iter().enumerate() {
            let j = i as isize + shift;
            if j >= 0 && (j as usize) < b.len() {
                let d = hamming_distance(ha, b[j as usize]);
                dist_sum += d;
                pairs += 1;
                if d <= 12 {
                    matched += 1;
                }
            }
        }
        if pairs >= 3 {
            let avg = dist_sum as f64 / pairs as f64;
            if matched > best_matches || (matched == best_matches && avg < best_avg_dist) {
                best_matches = matched;
                best_avg_dist = avg;
            }
        }
    }
    (best_matches, best_avg_dist)
}

fn cluster_and_verify_videos(
    files: &[ScannedFile],
    video_indices: &[usize],
    config: &ScanConfig,
    cancel_flag: &Arc<AtomicBool>,
) -> Vec<DuplicateGroup> {
    let valid: Vec<usize> = video_indices
        .iter()
        .copied()
        .filter(|&i| !files[i].video_keyframes.is_empty() && files[i].meta.duration_sec.is_some())
        .collect();

    if valid.len() < 2 {
        return Vec::new();
    }

    let mut uf = UnionFind::new(valid.len());
    let mut pair_sim: HashMap<(usize, usize), f64> = HashMap::new();

    for a in 0..valid.len() {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }
        let fa = &files[valid[a]];
        let da = fa.meta.duration_sec.unwrap_or(0.0);

        for b in (a + 1)..valid.len() {
            let fb = &files[valid[b]];
            let db = fb.meta.duration_sec.unwrap_or(0.0);
            let dur_diff = (da - db).abs();
            // Allow up to 15s difference to catch trimmed clips via subsequence matching
            if dur_diff > 15.0 {
                continue;
            }
            if !aspect_ratio_compatible(fa, fb) {
                continue;
            }

            let (matched, avg_dist) = if dur_diff <= 1.5 {
                let count = fa.video_keyframes.len().min(fb.video_keyframes.len());
                if count == 0 {
                    continue;
                }
                let mut total_dist = 0u32;
                let mut matched_frames = 0usize;
                for k in 0..count {
                    let d = hamming_distance(fa.video_keyframes[k], fb.video_keyframes[k]);
                    total_dist += d;
                    if d <= 12 {
                        matched_frames += 1;
                    }
                }
                (matched_frames, total_dist as f64 / count as f64)
            } else {
                best_subsequence_match(&fa.video_keyframes, &fb.video_keyframes)
            };

            let required = if dur_diff <= 1.5 { 3 } else { 3 };
            let max_avg = if dur_diff <= 1.5 { 12.0 } else { 10.0 };
            if matched >= required && avg_dist <= max_avg {
                let sim = ((1.0 - avg_dist / 64.0) * 100.0).clamp(0.0, 100.0);
                uf.union(a, b);
                pair_sim.insert((valid[a].min(valid[b]), valid[a].max(valid[b])), sim);
            }
        }
    }

    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for (local_idx, &file_idx) in valid.iter().enumerate() {
        clusters
            .entry(uf.find(local_idx))
            .or_default()
            .push(file_idx);
    }

    let candidate_clusters: Vec<Vec<usize>> = clusters
        .into_values()
        .filter(|c| c.len() >= 2)
        .collect();

    candidate_clusters
        .par_iter()
        .filter_map(|cluster| {
            let &master_idx = cluster.iter().max_by(|&&a, &&b| {
                let sa = score_file(&files[a], &config.preferred_folders).0;
                let sb = score_file(&files[b], &config.preferred_folders).0;
                sa.partial_cmp(&sb).unwrap_or(std::cmp::Ordering::Equal)
            })?;
            let master = &files[master_idx];
            let master_dur = master.meta.duration_sec.unwrap_or(0.0);
            let master_frames = extract_video_keyframes(Path::new(&master.path), master_dur);

            let mut compressed_members = Vec::new();
            let mut similar_members = Vec::new();

            for &idx in cluster {
                if idx == master_idx {
                    continue;
                }
                let cand = &files[idx];
                let cand_dur = cand.meta.duration_sec.unwrap_or(0.0);
                let is_trimmed = (master_dur - cand_dur).abs() > 1.5;
                let cand_frames = extract_video_keyframes(Path::new(&cand.path), cand_dur);

                let avg_ssim = if !master_frames.is_empty() && !cand_frames.is_empty() {
                    if !is_trimmed {
                        let n = master_frames.len().min(cand_frames.len());
                        let s: f64 = (0..n)
                            .map(|k| compute_ssim(&master_frames[k], &cand_frames[k]))
                            .sum();
                        s / n as f64
                    } else {
                        // Best aligned SSIM across shifted frame windows for trimmed clips
                        let mut best = 0.0f64;
                        for shift in -2isize..=2isize {
                            let mut sum = 0.0;
                            let mut cnt = 0usize;
                            for (i, mf) in master_frames.iter().enumerate() {
                                let j = i as isize + shift;
                                if j >= 0 && (j as usize) < cand_frames.len() {
                                    sum += compute_ssim(mf, &cand_frames[j as usize]);
                                    cnt += 1;
                                }
                            }
                            if cnt >= 2 {
                                best = best.max(sum / cnt as f64);
                            }
                        }
                        best
                    }
                } else {
                    let key = (master_idx.min(idx), master_idx.max(idx));
                    pair_sim.get(&key).copied().unwrap_or(88.0) / 100.0
                };

                if let Some(comp) = verify_video_compression(master, cand, avg_ssim, is_trimmed) {
                    compressed_members.push(GroupMemberInput {
                        file: cand,
                        similarity_pct: (avg_ssim * 100.0).min(99.9),
                        compression: Some(comp),
                    });
                } else if avg_ssim >= 0.78 {
                    similar_members.push(GroupMemberInput {
                        file: cand,
                        similarity_pct: (avg_ssim * 100.0).min(99.9),
                        compression: None,
                    });
                }
            }

            let mut out = Vec::new();
            if config.include_compressed && !compressed_members.is_empty() {
                let mut members = vec![GroupMemberInput {
                    file: master,
                    similarity_pct: 100.0,
                    compression: None,
                }];
                members.extend(compressed_members);
                out.push(assemble_group(
                    MatchKind::Compressed,
                    members,
                    &config.preferred_folders,
                ));
            }
            if config.include_similar && !similar_members.is_empty() {
                let mut members = vec![GroupMemberInput {
                    file: master,
                    similarity_pct: 100.0,
                    compression: None,
                }];
                members.extend(similar_members);
                out.push(assemble_group(
                    MatchKind::Similar,
                    members,
                    &config.preferred_folders,
                ));
            }
            if out.is_empty() {
                None
            } else {
                Some(out)
            }
        })
        .flatten()
        .collect()
}
