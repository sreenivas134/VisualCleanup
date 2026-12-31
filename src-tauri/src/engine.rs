use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use chrono::Utc;
use image::DynamicImage;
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
use crate::power::AwakeGuard;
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

/// Throttled thread-safe progress + ETA tracker shared across parallel Rayon workers.
struct ProgressReporter<F>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    scan_id: String,
    started_at: Instant,
    last_emit_ms: AtomicU64,
    awake_lock_active: bool,
    emit_fn: F,
}

impl<F> ProgressReporter<F>
where
    F: Fn(ScanProgress) + Send + Sync,
{
    fn new(scan_id: String, awake_lock_active: bool, emit_fn: F) -> Self {
        Self {
            scan_id,
            started_at: Instant::now(),
            last_emit_ms: AtomicU64::new(0),
            awake_lock_active,
            emit_fn,
        }
    }

    fn emit_now(&self, mut p: ScanProgress) {
        p.scan_id = self.scan_id.clone();
        p.awake_lock_active = self.awake_lock_active;
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        self.last_emit_ms.store(now_ms, Ordering::Relaxed);
        (self.emit_fn)(p);
    }

    fn emit_throttled(&self, mut p: ScanProgress) {
        let now_ms = self.started_at.elapsed().as_millis() as u64;
        let prev = self.last_emit_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(prev) < 160 {
            return;
        }
        if self
            .last_emit_ms
            .compare_exchange(prev, now_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        {
            p.scan_id = self.scan_id.clone();
            p.awake_lock_active = self.awake_lock_active;
            (self.emit_fn)(p);
        }
    }
}

fn compute_eta(phase_start: Instant, done: usize, total: usize) -> (Option<u64>, Option<f64>) {
    if done == 0 || total == 0 || done >= total {
        return (None, None);
    }
    let elapsed = phase_start.elapsed().as_secs_f64();
    if elapsed < 0.35 && done < 3 {
        return (None, None);
    }
    let rate = done as f64 / elapsed.max(0.05);
    let remaining = total.saturating_sub(done) as f64;
    let eta = (remaining / rate).ceil().max(1.0) as u64;
    (Some(eta), Some((rate * 10.0).round() / 10.0))
}

fn build_bounded_pool(threads: usize) -> Option<rayon::ThreadPool> {
    rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .build()
        .ok()
}

fn scan_worker_count() -> usize {
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    // Use ~50% of logical cores (clamped 2..=6) so desktop UI & OS never freeze at 96%+ CPU
    (cpus / 2).clamp(2, 6)
}

fn video_worker_count() -> usize {
    let cpus = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    // Keep concurrent ffmpeg/ffprobe workers conservative (1..=3) to prevent CPU & disk thrashing
    (cpus / 3).clamp(1, 3)
}

fn run_in_pool<R: Send, F: FnOnce() -> R + Send>(
    pool: Option<&rayon::ThreadPool>,
    f: F,
) -> R {
    match pool {
        Some(p) => p.install(f),
        None => f(),
    }
}

pub fn run_full_scan<F>(
    scan_id: String,
    config: &ScanConfig,
    cache: &AppCache,
    cancel_flag: &Arc<AtomicBool>,
    emit_progress: F,
) -> ScanResult
where
    F: Fn(ScanProgress) + Send + Sync,
{
    let start = Instant::now();
    // Prevent macOS/Windows/Linux idle sleep automatically for the duration of the scan
    let awake_guard = AwakeGuard::acquire("Scanning media library for duplicates");
    let reporter = ProgressReporter::new(scan_id.clone(), awake_guard.is_active(), emit_progress);
    let ffmpeg_available = is_ffmpeg_available();
    let scan_pool = build_bounded_pool(scan_worker_count());
    let video_pool = build_bounded_pool(video_worker_count());

    // -------------------------------------------------------------------------
    // STAGE 1: Recursive Folder Traversal (with Cloud Stub Guard & Sidecars)
    // -------------------------------------------------------------------------
    reporter.emit_now(ScanProgress {
        scan_id: String::new(),
        phase: "walking".to_string(),
        message: "Traversing folders, linking sidecars & checking cloud stubs…".to_string(),
        files_discovered: 0,
        files_processed: 0,
        folders_scanned: 0,
        groups_found: 0,
        reclaimable_bytes: 0,
        percent: 2.0,
        phase_completed: 0,
        phase_total: 0,
        eta_seconds: None,
        items_per_sec: None,
        current_item: None,
        awake_lock_active: awake_guard.is_active(),
    });

    let walk = walk_roots(config, cancel_flag, |files_count, folders_count| {
        reporter.emit_throttled(ScanProgress {
            scan_id: String::new(),
            phase: "walking".to_string(),
            message: format!("Discovered {files_count} files across {folders_count} folders…"),
            files_discovered: files_count,
            files_processed: 0,
            folders_scanned: folders_count,
            groups_found: 0,
            reclaimable_bytes: 0,
            percent: 10.0,
            phase_completed: files_count,
            phase_total: 0,
            eta_seconds: None,
            items_per_sec: None,
            current_item: None,
            awake_lock_active: awake_guard.is_active(),
        });
    });

    let mut files = walk.files;
    let total_files = files.len();
    let total_bytes_scanned: u64 = files.iter().map(|f| f.size).sum();

    // -------------------------------------------------------------------------
    // STAGE 2: 3-Stage Exact Duplicate Funnel (Size -> Partial -> Full BLAKE3)
    // -------------------------------------------------------------------------
    reporter.emit_now(ScanProgress {
        scan_id: String::new(),
        phase: "exact".to_string(),
        message: format!("Checking {total_files} files for exact duplicates…"),
        files_discovered: total_files,
        files_processed: 0,
        folders_scanned: walk.folders_scanned,
        groups_found: 0,
        reclaimable_bytes: 0,
        percent: 16.0,
        phase_completed: 0,
        phase_total: total_files,
        eta_seconds: None,
        items_per_sec: None,
        current_item: None,
        awake_lock_active: awake_guard.is_active(),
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

    let partial_hashes: Vec<(usize, Option<String>)> = run_in_pool(scan_pool.as_ref(), || {
        size_collision_indices
            .par_iter()
            .map(|&idx| {
                if cancel_flag.load(Ordering::Relaxed) {
                    return (idx, None);
                }
                let f = &files[idx];
                (idx, partial_blake3(Path::new(&f.path), f.size))
            })
            .collect()
    });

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

    let hash_phase_start = Instant::now();
    let hash_done = AtomicUsize::new(0);
    let hash_total = full_hash_candidates.len();

    let full_hashes: Vec<(usize, Option<String>)> = run_in_pool(scan_pool.as_ref(), || {
        full_hash_candidates
            .par_iter()
            .map(|&idx| {
                if cancel_flag.load(Ordering::Relaxed) {
                    return (idx, None);
                }
                let f = &files[idx];
                let res = if let Some(cached) = cache.get_fingerprint(&f.path, f.size, f.mtime_ms) {
                    if cached.full_hash.is_some() {
                        cached.full_hash
                    } else {
                        full_blake3(Path::new(&f.path))
                    }
                } else {
                    full_blake3(Path::new(&f.path))
                };
                let done = hash_done.fetch_add(1, Ordering::Relaxed) + 1;
                let (eta, rate) = compute_eta(hash_phase_start, done, hash_total);
                let pct = 16.0 + (done as f64 / hash_total.max(1) as f64) * 14.0;
                reporter.emit_throttled(ScanProgress {
                    scan_id: String::new(),
                    phase: "exact".to_string(),
                    message: format!("Hashing exact match candidates ({done}/{hash_total})…"),
                    files_discovered: total_files,
                    files_processed: done,
                    folders_scanned: walk.folders_scanned,
                    groups_found: 0,
                    reclaimable_bytes: 0,
                    percent: pct,
                    phase_completed: done,
                    phase_total: hash_total,
                    eta_seconds: eta,
                    items_per_sec: rate,
                    current_item: Some(f.file_name.clone()),
                    awake_lock_active: awake_guard.is_active(),
                });
                (idx, res)
            })
            .collect()
    });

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

    run_in_pool(video_pool.as_ref(), || {
        probe_only_media_metadata(&mut files, &exact_media_indices, cache, cancel_flag, None);
    });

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

    let duplicate_folders = detect_duplicate_folders(&files);

    let exact_reclaimable: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    reporter.emit_now(ScanProgress {
        scan_id: String::new(),
        phase: "perceptual".to_string(),
        message: format!("Found {} exact groups. Preparing media analysis…", groups.len()),
        files_discovered: total_files,
        files_processed: exact_media_indices.len(),
        folders_scanned: walk.folders_scanned,
        groups_found: groups.len(),
        reclaimable_bytes: exact_reclaimable,
        percent: 32.0,
        phase_completed: 0,
        phase_total: 0,
        eta_seconds: None,
        items_per_sec: None,
        current_item: None,
        awake_lock_active: awake_guard.is_active(),
    });

    // -------------------------------------------------------------------------
    // STAGE 3: Photo Fingerprinting + Sharpness + SSIM Compression
    // -------------------------------------------------------------------------
    let need_image_analysis =
        config.include_compressed || config.include_similar || config.scan_clutter;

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

        if !image_indices.is_empty() {
            let img_start = Instant::now();
            let img_done = AtomicUsize::new(0);
            let img_total = image_indices.len();
            let current_groups = groups.len();
            let current_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();

            run_in_pool(scan_pool.as_ref(), || {
                fingerprint_images_parallel(
                    &mut files,
                    &image_indices,
                    cache,
                    cancel_flag,
                    |fname| {
                        let done = img_done.fetch_add(1, Ordering::Relaxed) + 1;
                        let (eta, rate) = compute_eta(img_start, done, img_total);
                        let pct = 32.0 + (done as f64 / img_total.max(1) as f64) * 26.0;
                        reporter.emit_throttled(ScanProgress {
                            scan_id: String::new(),
                            phase: "perceptual".to_string(),
                            message: format!("Analyzing photos & sharpness ({done}/{img_total})…"),
                            files_discovered: total_files,
                            files_processed: done,
                            folders_scanned: walk.folders_scanned,
                            groups_found: current_groups,
                            reclaimable_bytes: current_reclaim,
                            percent: pct,
                            phase_completed: done,
                            phase_total: img_total,
                            eta_seconds: eta,
                            items_per_sec: rate,
                            current_item: Some(fname.to_string()),
                            awake_lock_active: awake_guard.is_active(),
                        });
                    },
                );
            });

            if config.include_compressed || config.include_similar {
                let photo_groups = run_in_pool(scan_pool.as_ref(), || {
                    cluster_and_verify_images(&files, &image_indices, config, cancel_flag)
                });
                groups.extend(photo_groups);
            }
        }

        // ---------------------------------------------------------------------
        // STAGE 4: Optimized 2-Phase Video Pipeline
        //   4a. Fast ffprobe metadata pass (SQLite cached)
        //   4b. Duration & aspect-ratio pre-filter (skips unique-duration videos!)
        //   4c. Single-pass raw-gray FFmpeg extraction (-threads 1, ZERO PNG)
        //       keeping 64×64 frames in memory for instant SSIM (ZERO 2nd ffmpeg!)
        // ---------------------------------------------------------------------
        if (config.include_compressed || config.include_similar)
            && ffmpeg_available
            && video_indices.len() > 1
            && !cancel_flag.load(Ordering::Relaxed)
        {
            let probe_start = Instant::now();
            let probe_done = AtomicUsize::new(0);
            let probe_total = video_indices.len();
            let current_groups = groups.len();
            let current_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();

            reporter.emit_now(ScanProgress {
                scan_id: String::new(),
                phase: "videos".to_string(),
                message: format!("Probing {probe_total} video durations & bitrates…"),
                files_discovered: total_files,
                files_processed: image_indices.len(),
                folders_scanned: walk.folders_scanned,
                groups_found: current_groups,
                reclaimable_bytes: current_reclaim,
                percent: 62.0,
                phase_completed: 0,
                phase_total: probe_total,
                eta_seconds: None,
                items_per_sec: None,
                current_item: None,
                awake_lock_active: awake_guard.is_active(),
            });

            run_in_pool(video_pool.as_ref(), || {
                probe_only_media_metadata(
                    &mut files,
                    &video_indices,
                    cache,
                    cancel_flag,
                    Some(&|fname: &str| {
                        let done = probe_done.fetch_add(1, Ordering::Relaxed) + 1;
                        let (eta, rate) = compute_eta(probe_start, done, probe_total);
                        let pct = 62.0 + (done as f64 / probe_total.max(1) as f64) * 10.0;
                        reporter.emit_throttled(ScanProgress {
                            scan_id: String::new(),
                            phase: "videos".to_string(),
                            message: format!("Probing video metadata ({done}/{probe_total})…"),
                            files_discovered: total_files,
                            files_processed: image_indices.len() + done,
                            folders_scanned: walk.folders_scanned,
                            groups_found: current_groups,
                            reclaimable_bytes: current_reclaim,
                            percent: pct,
                            phase_completed: done,
                            phase_total: probe_total,
                            eta_seconds: eta,
                            items_per_sec: rate,
                            current_item: Some(fname.to_string()),
                            awake_lock_active: awake_guard.is_active(),
                        });
                    }),
                );
            });

            // Duration + aspect ratio pre-filter: ONLY decode keyframes for videos that have
            // at least one potential partner within ±15s duration & compatible aspect ratio!
            let candidate_video_indices = filter_video_candidates(&files, &video_indices);

            if candidate_video_indices.len() >= 2 && !cancel_flag.load(Ordering::Relaxed) {
                let kf_start = Instant::now();
                let kf_done = AtomicUsize::new(0);
                let kf_total = candidate_video_indices.len();

                reporter.emit_now(ScanProgress {
                    scan_id: String::new(),
                    phase: "videos".to_string(),
                    message: format!(
                        "Fingerprinting {kf_total} candidate videos (skipped {} unique-duration clips)…",
                        video_indices.len().saturating_sub(kf_total)
                    ),
                    files_discovered: total_files,
                    files_processed: image_indices.len(),
                    folders_scanned: walk.folders_scanned,
                    groups_found: current_groups,
                    reclaimable_bytes: current_reclaim,
                    percent: 72.0,
                    phase_completed: 0,
                    phase_total: kf_total,
                    eta_seconds: None,
                    items_per_sec: None,
                    current_item: None,
                    awake_lock_active: awake_guard.is_active(),
                });

                let in_memory_frames = run_in_pool(video_pool.as_ref(), || {
                    extract_video_fingerprints_parallel(
                        &mut files,
                        &candidate_video_indices,
                        cache,
                        cancel_flag,
                        |fname| {
                            let done = kf_done.fetch_add(1, Ordering::Relaxed) + 1;
                            let (eta, rate) = compute_eta(kf_start, done, kf_total);
                            let pct = 72.0 + (done as f64 / kf_total.max(1) as f64) * 22.0;
                            reporter.emit_throttled(ScanProgress {
                                scan_id: String::new(),
                                phase: "videos".to_string(),
                                message: format!(
                                    "Extracting video keyframes ({done}/{kf_total})…"
                                ),
                                files_discovered: total_files,
                                files_processed: image_indices.len() + done,
                                folders_scanned: walk.folders_scanned,
                                groups_found: current_groups,
                                reclaimable_bytes: current_reclaim,
                                percent: pct,
                                phase_completed: done,
                                phase_total: kf_total,
                                eta_seconds: eta,
                                items_per_sec: rate,
                                current_item: Some(fname.to_string()),
                                awake_lock_active: awake_guard.is_active(),
                            });
                        },
                    )
                });

                let video_groups = run_in_pool(video_pool.as_ref(), || {
                    cluster_and_verify_videos(
                        &files,
                        &candidate_video_indices,
                        &in_memory_frames,
                        config,
                        cancel_flag,
                    )
                });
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

    reporter.emit_now(ScanProgress {
        scan_id,
        phase: "complete".to_string(),
        message: "Scan complete".to_string(),
        files_discovered: total_files,
        files_processed: total_files,
        folders_scanned: walk.folders_scanned,
        groups_found: result.groups.len(),
        reclaimable_bytes: total_reclaimable_bytes,
        percent: 100.0,
        phase_completed: total_files,
        phase_total: total_files,
        eta_seconds: Some(0),
        items_per_sec: None,
        current_item: None,
        awake_lock_active: false,
    });

    // Explicitly drop awake_guard here (also happens automatically on return/panic)
    drop(awake_guard);
    result
}

/// Returns only videos that share a compatible duration (±15s) and aspect ratio with at least
/// one other video, avoiding unnecessary FFmpeg decoding on unique-duration videos.
fn filter_video_candidates(files: &[ScannedFile], video_indices: &[usize]) -> Vec<usize> {
    let mut candidates = Vec::new();
    for (i, &idx_a) in video_indices.iter().enumerate() {
        let fa = &files[idx_a];
        let Some(da) = fa.meta.duration_sec else {
            continue;
        };
        let has_partner = video_indices.iter().enumerate().any(|(j, &idx_b)| {
            if i == j {
                return false;
            }
            let fb = &files[idx_b];
            let Some(db) = fb.meta.duration_sec else {
                return false;
            };
            (da - db).abs() <= 15.0 && aspect_ratio_compatible(fa, fb)
        });
        if has_partner {
            candidates.push(idx_a);
        }
    }
    candidates
}

/// Fast metadata-only probe (EXIF/dimensions for images, ffprobe for videos) without keyframe decoding.
fn probe_only_media_metadata(
    files: &mut [ScannedFile],
    indices: &[usize],
    cache: &AppCache,
    cancel_flag: &Arc<AtomicBool>,
    on_item: Option<&(dyn Fn(&str) + Send + Sync)>,
) {
    let snapshots: Vec<(usize, String, String, u64, i64, MediaCategory, String)> = indices
        .iter()
        .map(|&i| {
            let f = &files[i];
            (
                i,
                f.path.clone(),
                f.file_name.clone(),
                f.size,
                f.mtime_ms,
                f.category,
                f.meta.format_label.clone(),
            )
        })
        .collect();

    let results: Vec<(usize, CachedFingerprint)> = snapshots
        .par_iter()
        .filter_map(|(idx, path_str, fname, size, mtime_ms, category, fmt_label)| {
            if cancel_flag.load(Ordering::Relaxed) {
                return None;
            }
            let fp = if let Some(cached) = cache.get_fingerprint(path_str, *size, *mtime_ms) {
                cached
            } else {
                let path = Path::new(path_str);
                let mut meta = crate::models::MediaMetadata::default();
                meta.format_label = fmt_label.clone();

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
                        }
                    }
                    MediaCategory::Other => {}
                }

                let new_fp = CachedFingerprint {
                    full_hash: None,
                    phash: None,
                    dhash: None,
                    video_keyframes: Vec::new(),
                    meta,
                };
                let _ = cache.put_fingerprint(path_str, *size, *mtime_ms, &new_fp);
                new_fp
            };

            if let Some(cb) = on_item {
                cb(fname);
            }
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

fn fingerprint_images_parallel<F>(
    files: &mut [ScannedFile],
    indices: &[usize],
    cache: &AppCache,
    cancel_flag: &Arc<AtomicBool>,
    on_item: F,
) where
    F: Fn(&str) + Send + Sync,
{
    let snapshots: Vec<(usize, String, String, u64, i64, String)> = indices
        .iter()
        .map(|&i| {
            let f = &files[i];
            (
                i,
                f.path.clone(),
                f.file_name.clone(),
                f.size,
                f.mtime_ms,
                f.meta.format_label.clone(),
            )
        })
        .collect();

    let results: Vec<(usize, CachedFingerprint)> = snapshots
        .par_iter()
        .filter_map(|(idx, path_str, fname, size, mtime_ms, fmt_label)| {
            if cancel_flag.load(Ordering::Relaxed) {
                return None;
            }
            let fp = if let Some(cached) = cache.get_fingerprint(path_str, *size, *mtime_ms) {
                if cached.phash.is_some()
                    && cached.dhash.is_some()
                    && cached.meta.sharpness_score.is_some()
                {
                    on_item(fname);
                    return Some((*idx, cached));
                }
                cached
            } else {
                CachedFingerprint {
                    full_hash: None,
                    phash: None,
                    dhash: None,
                    video_keyframes: Vec::new(),
                    meta: crate::models::MediaMetadata {
                        format_label: fmt_label.clone(),
                        ..Default::default()
                    },
                }
            };

            let path = Path::new(path_str);
            let mut meta = fp.meta;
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

            let mut phash = fp.phash;
            let mut dhash = fp.dhash;
            if let Some(img) = load_oriented_image(path, meta.orientation) {
                if meta.width.is_none() {
                    meta.width = Some(img.width());
                    meta.height = Some(img.height());
                }
                phash = Some(compute_phash(&img));
                dhash = Some(compute_dhash(&img));
                meta.sharpness_score = Some(compute_sharpness(&img));
            }

            let out = CachedFingerprint {
                full_hash: fp.full_hash,
                phash,
                dhash,
                video_keyframes: Vec::new(),
                meta,
            };
            let _ = cache.put_fingerprint(path_str, *size, *mtime_ms, &out);
            on_item(fname);
            Some((*idx, out))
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
    }
}

/// Extracts video keyframe hashes in a single FFmpeg pass per candidate video AND returns the
/// 64×64 grayscale frames in memory so SSIM verification avoids any second FFmpeg pass.
fn extract_video_fingerprints_parallel<F>(
    files: &mut [ScannedFile],
    indices: &[usize],
    cache: &AppCache,
    cancel_flag: &Arc<AtomicBool>,
    on_item: F,
) -> HashMap<usize, Vec<DynamicImage>>
where
    F: Fn(&str) + Send + Sync,
{
    let snapshots: Vec<(usize, String, String, u64, i64, f64, crate::models::MediaMetadata, bool)> =
        indices
            .iter()
            .map(|&i| {
                let f = &files[i];
                (
                    i,
                    f.path.clone(),
                    f.file_name.clone(),
                    f.size,
                    f.mtime_ms,
                    f.meta.duration_sec.unwrap_or(0.0),
                    f.meta.clone(),
                    !f.video_keyframes.is_empty(),
                )
            })
            .collect();

    let results: Vec<(usize, Vec<u64>, Vec<DynamicImage>)> = snapshots
        .par_iter()
        .filter_map(
            |(idx, path_str, fname, size, mtime_ms, dur, meta, already_has_kf)| {
                if cancel_flag.load(Ordering::Relaxed) {
                    return None;
                }
                if *already_has_kf {
                    on_item(fname);
                    return None;
                }
                let frames = extract_video_keyframes(Path::new(path_str), *dur);
                let hashes: Vec<u64> = frames.iter().map(compute_phash).collect();
                if !hashes.is_empty() {
                    let fp = CachedFingerprint {
                        full_hash: None,
                        phash: None,
                        dhash: None,
                        video_keyframes: hashes.clone(),
                        meta: meta.clone(),
                    };
                    let _ = cache.put_fingerprint(path_str, *size, *mtime_ms, &fp);
                }
                on_item(fname);
                Some((*idx, hashes, frames))
            },
        )
        .collect();

    let mut frame_map = HashMap::with_capacity(results.len());
    for (idx, hashes, frames) in results {
        if !hashes.is_empty() {
            files[idx].video_keyframes = hashes;
        }
        if !frames.is_empty() {
            frame_map.insert(idx, frames);
        }
    }
    frame_map
}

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

fn detect_smart_clutter(files: &[ScannedFile]) -> Vec<ClutterItem> {
    let mut clutter = Vec::new();

    for f in files {
        let lower_name = f.file_name.to_lowercase();
        let lower_path = f.rel_path.to_lowercase();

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

fn best_subsequence_match(a: &[u64], b: &[u64]) -> (usize, f64) {
    let mut best_matches = 0usize;
    let mut best_avg_dist = 64.0f64;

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
    in_memory_frames: &HashMap<usize, Vec<DynamicImage>>,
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

            let min_required = fa.video_keyframes.len().min(fb.video_keyframes.len()).min(3);
            let max_avg = if dur_diff <= 1.5 { 12.0 } else { 10.0 };
            if matched >= min_required && avg_dist <= max_avg {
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
            // Reuse in-memory 64×64 frames when available (zero second FFmpeg spawn!);
            // only fall back to FFmpeg when hashes came from SQLite cache on a warm re-scan.
            let master_frames_owned;
            let master_frames: &[DynamicImage] = match in_memory_frames.get(&master_idx) {
                Some(v) => v.as_slice(),
                None => {
                    master_frames_owned =
                        extract_video_keyframes(Path::new(&master.path), master_dur);
                    master_frames_owned.as_slice()
                }
            };

            let mut compressed_members = Vec::new();
            let mut similar_members = Vec::new();

            for &idx in cluster {
                if idx == master_idx {
                    continue;
                }
                let cand = &files[idx];
                let cand_dur = cand.meta.duration_sec.unwrap_or(0.0);
                let is_trimmed = (master_dur - cand_dur).abs() > 1.5;

                let cand_frames_owned;
                let cand_frames: &[DynamicImage] = match in_memory_frames.get(&idx) {
                    Some(v) => v.as_slice(),
                    None => {
                        cand_frames_owned =
                            extract_video_keyframes(Path::new(&cand.path), cand_dur);
                        cand_frames_owned.as_slice()
                    }
                };

                let avg_ssim = if !master_frames.is_empty() && !cand_frames.is_empty() {
                    if !is_trimmed {
                        let n = master_frames.len().min(cand_frames.len());
                        let s: f64 = (0..n)
                            .map(|k| compute_ssim(&master_frames[k], &cand_frames[k]))
                            .sum();
                        s / n as f64
                    } else {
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
