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
    compute_dhash, compute_phash, full_blake3, hamming_distance, load_oriented_image,
    partial_blake3, BkTree,
};
use crate::models::{
    DuplicateGroup, FolderWaste, MatchKind, MediaCategory, ScanConfig, ScanProgress, ScanResult,
    ScanStats, ScannedFile,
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
    // STAGE 1: Recursive Folder Traversal
    // -------------------------------------------------------------------------
    emit_progress(ScanProgress {
        scan_id: scan_id.clone(),
        phase: "walking".to_string(),
        message: "Traversing folders and classifying files…".to_string(),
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

    // Step 2a: Partial hash on size collisions in parallel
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

    // Step 2b: Full BLAKE3 hash (cache-accelerated)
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

    // Enrich metadata for exact duplicate media items (so Smart Keep can see resolution/EXIF)
    let exact_media_indices: Vec<usize> = by_full_hash
        .values()
        .filter(|g| g.len() > 1)
        .flat_map(|g| g.iter().copied())
        .filter(|&i| files[i].category != MediaCategory::Other)
        .collect();

    enrich_media_metadata(&mut files, &exact_media_indices, cache, false, cancel_flag);

    let mut groups: Vec<DuplicateGroup> = Vec::new();
    // Track non-master exact duplicate indices so they don't duplicate work in Stage 3,
    // while keeping ONE representative per exact group eligible to match compressed/similar variants!
    let mut exact_redundant_indices: HashSet<usize> = HashSet::new();
    let mut exact_representative_to_group: HashMap<usize, usize> = HashMap::new();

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
        let mut keeper_idx = indices[0];
        for &idx in indices {
            if files[idx].id == keeper_id {
                keeper_idx = idx;
            } else {
                exact_redundant_indices.insert(idx);
            }
        }
        let group_pos = groups.len();
        exact_representative_to_group.insert(keeper_idx, group_pos);
        groups.push(group);
    }

    let exact_reclaimable: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    emit_progress(ScanProgress {
        scan_id: scan_id.clone(),
        phase: "perceptual".to_string(),
        message: format!(
            "Found {} exact groups. Analyzing photos & videos for compressed copies…",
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
    // STAGE 3 & 4: Perceptual Fingerprinting + SSIM Compression Verification
    // -------------------------------------------------------------------------
    if (config.include_compressed || config.include_similar)
        && !cancel_flag.load(Ordering::Relaxed)
    {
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

        // Fingerprint images (EXIF + dimensions + pHash + dHash)
        enrich_media_metadata(&mut files, &image_indices, cache, true, cancel_flag);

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

        let photo_groups = cluster_and_verify_images(
            &files,
            &image_indices,
            config,
            cancel_flag,
        );
        groups.extend(photo_groups);

        // Fingerprint & verify videos (ffprobe + duration bucketing + 5 keyframes)
        if ffmpeg_available && video_indices.len() > 1 && !cancel_flag.load(Ordering::Relaxed) {
            emit_progress(ScanProgress {
                scan_id: scan_id.clone(),
                phase: "videos".to_string(),
                message: format!(
                    "Analyzing {} videos for re-encoded & compressed copies…",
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
            let video_groups = cluster_and_verify_videos(
                &files,
                &video_indices,
                config,
                cancel_flag,
            );
            groups.extend(video_groups);
        }
    }

    // Sort groups by reclaimable bytes descending (highest impact first)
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

        // Count wasted space per folder from non-keeper items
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
            duration_ms: start.elapsed().as_millis() as u64,
            ffmpeg_available,
        },
        groups,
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
                    MediaCategory::Image => cached.phash.is_some() && cached.dhash.is_some(),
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

    // Map similarity_threshold (50..100) to max Hamming distance on 64-bit pHash.
    // Default 88% -> max pHash dist ~ 10 (plus dHash verification).
    let threshold = config.similarity_threshold.clamp(60, 99);
    let max_phash_dist: u32 = (((100 - threshold) as f64 / 100.0) * 64.0).round().clamp(4.0, 16.0) as u32;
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

    // Verify each cluster with SSIM in parallel to separate `Compressed` from `Similar / Burst`
    candidate_clusters
        .par_iter()
        .filter_map(|cluster| {
            if cancel_flag.load(Ordering::Relaxed) {
                return None;
            }

            // Pick highest-quality master file in the cluster first
            let &master_idx = cluster
                .iter()
                .max_by(|&&a, &&b| {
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

            // Build final group: if any verified Compressed copies exist and enabled, emit Compressed group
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
            // Duration bucketing tolerance
            if (da - db).abs() > 1.5 {
                continue;
            }
            if !aspect_ratio_compatible(fa, fb) {
                continue;
            }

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
            let avg_dist = total_dist as f64 / count as f64;
            if matched_frames * 5 >= count * 3 && avg_dist <= 12.0 {
                let sim = ((1.0 - avg_dist / 64.0) * 100.0).clamp(0.0, 100.0);
                uf.union(a, b);
                pair_sim.insert((valid[a].min(valid[b]), valid[a].max(valid[b])), sim);
            }
        }
    }

    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for (local_idx, &file_idx) in valid.iter().enumerate() {
        clusters.entry(uf.find(local_idx)).or_default().push(file_idx);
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
            let master_frames = extract_video_keyframes(
                Path::new(&master.path),
                master.meta.duration_sec.unwrap_or(0.0),
            );

            let mut compressed_members = Vec::new();
            let mut similar_members = Vec::new();

            for &idx in cluster {
                if idx == master_idx {
                    continue;
                }
                let cand = &files[idx];
                let cand_frames = extract_video_keyframes(
                    Path::new(&cand.path),
                    cand.meta.duration_sec.unwrap_or(0.0),
                );
                let n = master_frames.len().min(cand_frames.len());
                let avg_ssim = if n > 0 {
                    let s: f64 = (0..n)
                        .map(|k| compute_ssim(&master_frames[k], &cand_frames[k]))
                        .sum();
                    s / n as f64
                } else {
                    let key = (master_idx.min(idx), master_idx.max(idx));
                    pair_sim.get(&key).copied().unwrap_or(88.0) / 100.0
                };

                if let Some(comp) = verify_video_compression(master, cand, avg_ssim) {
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
