use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use image::{ImageBuffer, Rgb};
use tempfile::tempdir;

use visual_cleanup_lib::cache::AppCache;
use visual_cleanup_lib::cleaner::{execute_cleanup, restore_quarantine_batch};
use visual_cleanup_lib::engine::run_full_scan;
use visual_cleanup_lib::hasher::compute_sharpness;
use visual_cleanup_lib::models::{
    CleanupFileTarget, CleanupRequest, ClutterKind, DeleteMode, ItemRole, MatchKind, ScanConfig,
};

fn generate_textured_image(w: u32, h: u32, seed: u32) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
    ImageBuffer::from_fn(w, h, |x, y| {
        let fx = x as f64 / w as f64;
        let fy = y as f64 / h as f64;
        let wave1 = ((fx * 9.0 + seed as f64).sin() * 0.5 + 0.5) * 200.0;
        let wave2 = ((fy * 7.0 + (seed as f64) * 1.7).cos() * 0.5 + 0.5) * 200.0;
        let diag = (((fx + fy) * 11.0).sin() * 0.5 + 0.5) * 180.0;
        let sky = if fy < 0.45 { 55.0 } else { 0.0 };
        let r = (wave1 * 0.7 + diag * 0.3).clamp(0.0, 255.0) as u8;
        let g = (wave2 * 0.6 + sky + diag * 0.25).clamp(0.0, 255.0) as u8;
        let b = (diag * 0.8 + sky).clamp(0.0, 255.0) as u8;
        Rgb([r, g, b])
    })
}

#[test]
fn detects_exact_and_compressed_and_quarantines_safely() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let cache_dir = tempdir().unwrap();
    let cache = AppCache::open_at(cache_dir.path().to_path_buf()).unwrap();

    let dcim = root.join("DCIM/Camera");
    let wa_sent = root.join("WhatsApp/Media/Sent");
    let docs_a = root.join("Documents/2025");
    let docs_b = root.join("Downloads/Backups");
    fs::create_dir_all(&dcim).unwrap();
    fs::create_dir_all(&wa_sent).unwrap();
    fs::create_dir_all(&docs_a).unwrap();
    fs::create_dir_all(&docs_b).unwrap();

    let doc_bytes = vec![42u8; 64 * 1024];
    let doc_orig = docs_a.join("passport_scan.pdf");
    let doc_copy = docs_b.join("passport_scan (1).pdf");
    fs::write(&doc_orig, &doc_bytes).unwrap();
    fs::write(&doc_copy, &doc_bytes).unwrap();

    let orig_img = generate_textured_image(1200, 900, 1);
    let orig_photo_path = dcim.join("IMG_2026.jpg");
    {
        let mut f = fs::File::create(&orig_photo_path).unwrap();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 96);
        enc.encode_image(&orig_img).unwrap();
    }
    let live_mov_path = dcim.join("IMG_2026.mov");
    fs::write(&live_mov_path, vec![0x00, 0x00, 0x00, 0x18, b'f', b't', b'y', b'p']).unwrap();

    let dyn_orig = image::DynamicImage::ImageRgb8(orig_img);
    let downscaled = dyn_orig.resize_exact(600, 450, image::imageops::FilterType::Lanczos3);
    let wa_copy_path = wa_sent.join("IMG-20260512-WA0001.jpg");
    {
        let mut f = fs::File::create(&wa_copy_path).unwrap();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 45);
        enc.encode_image(&downscaled).unwrap();
    }

    let unrelated = generate_textured_image(800, 800, 99);
    unrelated.save(dcim.join("IMG_OTHER.jpg")).unwrap();

    let config = ScanConfig {
        roots: vec![root.to_string_lossy().to_string()],
        preferred_folders: vec!["DCIM".to_string()],
        ..Default::default()
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_full_scan("test-scan".to_string(), &config, &cache, &cancel, |_| {});

    let exact_group = result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::Exact)
        .expect("Expected exact duplicate group for passport_scan.pdf");
    assert_eq!(exact_group.items.len(), 2);
    assert_eq!(exact_group.items[0].role, ItemRole::Original);
    assert_eq!(exact_group.items[1].role, ItemRole::ExactCopy);

    let comp_group = result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::Compressed)
        .expect("Expected Compressed group for WhatsApp downscaled photo");
    assert_eq!(comp_group.items.len(), 2);
    assert_eq!(comp_group.items[0].role, ItemRole::Original);
    assert!(comp_group.items[0].rel_path.contains("DCIM/Camera"));
    assert!(
        comp_group.items[0].live_photo_pair_path.is_some(),
        "Expected Apple Live Photo MOV sidecar to be paired with IMG_2026"
    );

    let comp_copy = &comp_group.items[1];
    assert_eq!(comp_copy.role, ItemRole::CompressedCopy);
    let details = comp_copy
        .compression
        .as_ref()
        .expect("Expected CompressionDetails on compressed copy");
    assert!(details.downscaled);
    assert!(details.ssim >= 0.92, "SSIM was {}", details.ssim);
    assert!(details.size_reduction_pct >= 50);
    assert!(details.summary_label.starts_with("Compressed"));

    // Verify Quarantine + One-Click Restore round-trip
    let req = CleanupRequest {
        mode: DeleteMode::Quarantine,
        targets: vec![CleanupFileTarget {
            path: comp_copy.path.clone(),
            expected_size: comp_copy.size,
            expected_mtime_ms: comp_copy.mtime_ms,
            group_id: comp_group.id.clone(),
            live_photo_pair_path: None,
            sidecar_paths: Vec::new(),
            keep_original_path: Some(comp_group.items[0].path.clone()),
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
        include_sidecars: false,
        preserve_earliest_timestamp: false,
        remove_empty_dirs: false,
        scan_roots: vec![root.to_string_lossy().to_string()],
        protected_roots: Vec::new(),
    };
    let report = execute_cleanup(&req, &cache);
    assert_eq!(report.succeeded, 1);
    assert_eq!(report.failed, 0);
    assert!(!wa_copy_path.exists(), "File should be moved to Quarantine");

    // Verify loading the saved session automatically prunes the removed compressed copy
    // and updates reclaimable bytes in SQLite!
    let reloaded = cache.load_session("test-scan").unwrap().unwrap();
    assert!(
        reloaded
            .groups
            .iter()
            .all(|g| g.match_kind != MatchKind::Compressed),
        "Resolved Compressed group should be pruned from saved session after cleanup"
    );
    let summary_after = cache.list_sessions().unwrap();
    assert_eq!(summary_after[0].total_groups, reloaded.groups.len());
    assert_eq!(
        summary_after[0].reclaimable_bytes,
        reloaded.stats.total_reclaimable_bytes
    );

    let restored = restore_quarantine_batch(&report.batch_id, &cache).unwrap();
    assert_eq!(restored, 1);
    assert!(wa_copy_path.exists(), "File should be restored from Quarantine");

    // Verify Pre-Delete Modification Guard blocks deleting a modified file
    fs::write(&doc_copy, b"modified externally!").unwrap();
    let stale_req = CleanupRequest {
        mode: DeleteMode::Permanent,
        targets: vec![CleanupFileTarget {
            path: doc_copy.to_string_lossy().to_string(),
            expected_size: doc_bytes.len() as u64,
            expected_mtime_ms: 0,
            group_id: exact_group.id.clone(),
            live_photo_pair_path: None,
            sidecar_paths: Vec::new(),
            keep_original_path: None,
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
        include_sidecars: false,
        preserve_earliest_timestamp: false,
        remove_empty_dirs: false,
        scan_roots: vec![root.to_string_lossy().to_string()],
        protected_roots: Vec::new(),
    };
    let guard_report = execute_cleanup(&stale_req, &cache);
    assert_eq!(guard_report.succeeded, 0);
    assert_eq!(guard_report.failed, 1);
    assert!(doc_copy.exists(), "Modified file must not be deleted");

    // Verify saved session deletion
    assert_eq!(cache.list_sessions().unwrap().len(), 1);
    cache.delete_session("test-scan").unwrap();
    assert!(cache.list_sessions().unwrap().is_empty());
}

#[test]
fn detects_compressed_video_versions_with_ffmpeg() {
    let Some(ffmpeg) = visual_cleanup_lib::video::ffmpeg_path() else {
        return;
    };

    let dir = tempdir().unwrap();
    let root = dir.path();
    let cache_dir = tempdir().unwrap();
    let cache = AppCache::open_at(cache_dir.path().to_path_buf()).unwrap();

    let camera = root.join("DCIM/Camera");
    let wa = root.join("WhatsApp/Video/Sent");
    fs::create_dir_all(&camera).unwrap();
    fs::create_dir_all(&wa).unwrap();

    let orig_vid = camera.join("VID_2026.mp4");
    let comp_vid = wa.join("VID-2026-WA0001.mp4");

    let ok1 = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc=duration=3:size=1280x720:rate=30",
            "-c:v",
            "libx264",
            "-b:v",
            "2500k",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&orig_vid)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !ok1 {
        return;
    }

    let ok2 = std::process::Command::new(&ffmpeg)
        .args(["-y", "-v", "error", "-i"])
        .arg(&orig_vid)
        .args([
            "-vf",
            "scale=640:360",
            "-c:v",
            "libx264",
            "-b:v",
            "350k",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&comp_vid)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    assert!(ok2, "Failed to transcode compressed video fixture");

    let config = ScanConfig {
        roots: vec![root.to_string_lossy().to_string()],
        preferred_folders: vec!["DCIM".to_string()],
        ..Default::default()
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_full_scan("test-vid-scan".to_string(), &config, &cache, &cancel, |_| {});

    let vid_group = result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::Compressed)
        .expect("Expected Compressed video group");
    assert_eq!(vid_group.items.len(), 2);
    assert_eq!(vid_group.items[0].role, ItemRole::Original);
    assert!(vid_group.items[0].rel_path.contains("DCIM/Camera"));
    assert_eq!(vid_group.items[1].role, ItemRole::CompressedCopy);
    let details = vid_group.items[1]
        .compression
        .as_ref()
        .expect("Expected CompressionDetails on compressed video");
    assert!(details.downscaled);
    assert!(details.lower_bitrate);
    assert!(details.summary_label.starts_with("Compressed"));
}

#[test]
fn parses_vcmedia_query_paths_with_spaces_parens_and_pluses() {
    use visual_cleanup_lib::media_protocol::parse_query;

    let q1 = parse_query("path=%2FUsers%2Ftest%2FWhatsApp%20Video%2Fclip%20%2B%201%20(1).mp4&video=1");
    assert_eq!(
        q1.get("path").map(String::as_str),
        Some("/Users/test/WhatsApp Video/clip + 1 (1).mp4")
    );
    assert_eq!(q1.get("video").map(String::as_str), Some("1"));

    let q2 = parse_query("path=%2FUsers%2Ftest%2FVID_2026+%28copy+1%29.mp4&video=1");
    assert_eq!(
        q2.get("path").map(String::as_str),
        Some("/Users/test/VID_2026 (copy 1).mp4")
    );

    // Windows drive-letter path with backslashes and spaces
    let q3 = parse_query("path=C%3A%5CUsers%5CAlice%5CVideos%5Cclip%20(1).mp4&video=1");
    assert_eq!(
        q3.get("path").map(String::as_str),
        Some("C:\\Users\\Alice\\Videos\\clip (1).mp4")
    );
}

#[test]
fn verifies_protected_master_duplicate_folders_clutter_sidecars_and_hardlinks() {
    let dir = tempdir().unwrap();
    let master_root = dir.path().join("MasterArchive");
    let drop_root = dir.path().join("PhoneDump");
    let cache_dir = tempdir().unwrap();
    let cache = AppCache::open_at(cache_dir.path().to_path_buf()).unwrap();

    let master_trip = master_root.join("Trip2026");
    let drop_trip = drop_root.join("Trip2026_Copy");
    fs::create_dir_all(&master_trip).unwrap();
    fs::create_dir_all(&drop_trip).unwrap();

    // Two identical files in both folders -> triggers Duplicate Folder detection
    let payload_a = vec![7u8; 32 * 1024];
    let payload_b = vec![9u8; 40 * 1024];
    let m_a = master_trip.join("doc_a.bin");
    let m_b = master_trip.join("doc_b.bin");
    let d_a = drop_trip.join("doc_a.bin");
    let d_b = drop_trip.join("doc_b.bin");
    fs::write(&m_a, &payload_a).unwrap();
    fs::write(&m_b, &payload_b).unwrap();
    fs::write(&d_a, &payload_a).unwrap();
    fs::write(&d_b, &payload_b).unwrap();

    // Cloud stub (.icloud) -> must be skipped safely
    fs::write(drop_root.join(".IMG_9999.HEIC.icloud"), b"stub").unwrap();

    // Screenshot clutter + Google Takeout .json sidecar
    let shot_img = generate_textured_image(400, 800, 3);
    let shot_path = drop_root.join("Screenshot_2026-05-01.png");
    shot_img.save(&shot_path).unwrap();
    let sidecar_json = drop_root.join("Screenshot_2026-05-01.png.json");
    fs::write(&sidecar_json, r#"{"title":"Screenshot"}"#).unwrap();

    // Verify sharpness metric distinguishes sharp vs blurred
    let sharp_dyn = image::DynamicImage::ImageRgb8(generate_textured_image(400, 400, 5));
    let blurry_dyn = sharp_dyn.blur(6.0);
    assert!(
        compute_sharpness(&sharp_dyn) > compute_sharpness(&blurry_dyn) * 3.0,
        "Sharp image should score far higher than blurred image"
    );

    let config = ScanConfig {
        roots: vec![
            master_root.to_string_lossy().to_string(),
            drop_root.to_string_lossy().to_string(),
        ],
        protected_roots: vec![master_root.to_string_lossy().to_string()],
        compare_across_roots_only: true,
        skip_cloud_placeholders: true,
        scan_clutter: true,
        ..Default::default()
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_full_scan("sprint-test".to_string(), &config, &cache, &cancel, |_| {});

    // 1. Cloud placeholder skipped
    assert_eq!(result.stats.skipped_cloud_placeholders, 1);

    // 2. Duplicate folder detected with Master pinned first and marked Protected
    assert_eq!(result.duplicate_folders.len(), 1);
    assert_eq!(result.duplicate_folders[0].file_count, 2);
    assert!(result.duplicate_folders[0].folders[0].is_protected);

    // 3. Screenshot detected in Smart Clutter with Google Takeout .json sidecar linked
    let shot_clutter = result
        .clutter_items
        .iter()
        .find(|c| c.clutter_kind == ClutterKind::Screenshot)
        .expect("Expected Screenshot clutter item");
    assert_eq!(shot_clutter.sidecar_paths.len(), 1);

    // 4. Backend strictly blocks deleting a file inside Protected Master folder
    let blocked_req = CleanupRequest {
        mode: DeleteMode::Permanent,
        targets: vec![CleanupFileTarget {
            path: m_a.to_string_lossy().to_string(),
            expected_size: payload_a.len() as u64,
            expected_mtime_ms: 0,
            group_id: "g".to_string(),
            live_photo_pair_path: None,
            sidecar_paths: Vec::new(),
            keep_original_path: None,
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
        include_sidecars: false,
        preserve_earliest_timestamp: false,
        remove_empty_dirs: false,
        scan_roots: config.roots.clone(),
        protected_roots: config.protected_roots.clone(),
    };
    let blocked_report = execute_cleanup(&blocked_req, &cache);
    assert_eq!(blocked_report.succeeded, 0);
    assert_eq!(blocked_report.failed, 1);
    assert!(m_a.exists(), "Protected Master file must never be deleted");

    // 5. Hardlink mode replaces drop copy with a hardlink to Master while preserving both paths
    let hl_req = CleanupRequest {
        mode: DeleteMode::Hardlink,
        targets: vec![CleanupFileTarget {
            path: d_a.to_string_lossy().to_string(),
            expected_size: payload_a.len() as u64,
            expected_mtime_ms: 0,
            group_id: "g".to_string(),
            live_photo_pair_path: None,
            sidecar_paths: Vec::new(),
            keep_original_path: Some(m_a.to_string_lossy().to_string()),
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
        include_sidecars: false,
        preserve_earliest_timestamp: false,
        remove_empty_dirs: false,
        scan_roots: config.roots.clone(),
        protected_roots: config.protected_roots.clone(),
    };
    let hl_report = execute_cleanup(&hl_req, &cache);
    assert_eq!(hl_report.succeeded, 1);
    assert!(d_a.exists() && m_a.exists());
    assert_eq!(fs::read(&d_a).unwrap(), payload_a);

    // 6. Deleting remaining files in drop_trip with remove_empty_dirs prunes empty folder
    let prune_req = CleanupRequest {
        mode: DeleteMode::Permanent,
        targets: vec![
            CleanupFileTarget {
                path: d_a.to_string_lossy().to_string(),
                expected_size: payload_a.len() as u64,
                expected_mtime_ms: 0,
                group_id: "g".to_string(),
                live_photo_pair_path: None,
                sidecar_paths: Vec::new(),
                keep_original_path: None,
            },
            CleanupFileTarget {
                path: d_b.to_string_lossy().to_string(),
                expected_size: payload_b.len() as u64,
                expected_mtime_ms: 0,
                group_id: "g".to_string(),
                live_photo_pair_path: None,
                sidecar_paths: Vec::new(),
                keep_original_path: None,
            },
            CleanupFileTarget {
                path: shot_path.to_string_lossy().to_string(),
                expected_size: 0,
                expected_mtime_ms: 0,
                group_id: "clutter".to_string(),
                live_photo_pair_path: None,
                sidecar_paths: vec![sidecar_json.to_string_lossy().to_string()],
                keep_original_path: None,
            },
        ],
        quarantine_root: None,
        include_live_photo_pairs: false,
        include_sidecars: true,
        preserve_earliest_timestamp: false,
        remove_empty_dirs: true,
        scan_roots: config.roots.clone(),
        protected_roots: config.protected_roots.clone(),
    };
    let prune_report = execute_cleanup(&prune_req, &cache);
    assert_eq!(prune_report.succeeded, 4); // 3 targets + 1 Takeout .json sidecar
    assert_eq!(prune_report.empty_dirs_removed, 1);
    assert!(!drop_trip.exists(), "Empty Trip2026_Copy directory should be pruned");
    assert!(!sidecar_json.exists(), "Linked Takeout .json sidecar should be cleaned");
    assert!(drop_root.exists(), "Scan root itself must never be pruned");
}
