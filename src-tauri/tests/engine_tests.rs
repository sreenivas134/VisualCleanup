use std::fs;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use image::{ImageBuffer, Rgb};
use tempfile::tempdir;

use visual_cleanup_lib::cache::AppCache;
use visual_cleanup_lib::cleaner::{execute_cleanup, restore_quarantine_batch};
use visual_cleanup_lib::engine::run_full_scan;
use visual_cleanup_lib::models::{
    CleanupFileTarget, CleanupRequest, DeleteMode, ItemRole, MatchKind, ScanConfig,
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

    // Create nested mobile-like folder structure
    let dcim = root.join("DCIM/Camera");
    let wa_sent = root.join("WhatsApp/Media/Sent");
    let docs_a = root.join("Documents/2025");
    let docs_b = root.join("Downloads/Backups");
    fs::create_dir_all(&dcim).unwrap();
    fs::create_dir_all(&wa_sent).unwrap();
    fs::create_dir_all(&docs_a).unwrap();
    fs::create_dir_all(&docs_b).unwrap();

    // 1. Exact duplicate document
    let doc_bytes = vec![42u8; 64 * 1024];
    let doc_orig = docs_a.join("passport_scan.pdf");
    let doc_copy = docs_b.join("passport_scan (1).pdf");
    fs::write(&doc_orig, &doc_bytes).unwrap();
    fs::write(&doc_copy, &doc_bytes).unwrap();

    // 2. Original high-quality photo in DCIM + Live Photo MOV sidecar + Compressed downscaled WhatsApp copy
    let orig_img = generate_textured_image(1200, 900, 1);
    let orig_photo_path = dcim.join("IMG_2026.jpg");
    {
        let mut f = fs::File::create(&orig_photo_path).unwrap();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 96);
        enc.encode_image(&orig_img).unwrap();
    }
    let live_mov_path = dcim.join("IMG_2026.mov");
    fs::write(&live_mov_path, vec![0x00, 0x00, 0x00, 0x18, b'f', b't', b'y', b'p']).unwrap();

    // Downscale to 600x450 and save as lossy JPEG (classic WhatsApp compression)
    let dyn_orig = image::DynamicImage::ImageRgb8(orig_img);
    let downscaled = dyn_orig.resize_exact(600, 450, image::imageops::FilterType::Lanczos3);
    let wa_copy_path = wa_sent.join("IMG-20260512-WA0001.jpg");
    {
        let mut f = fs::File::create(&wa_copy_path).unwrap();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 45);
        enc.encode_image(&downscaled).unwrap();
    }

    // 3. Unrelated photo (must NOT match)
    let unrelated = generate_textured_image(800, 800, 99);
    unrelated.save(dcim.join("IMG_OTHER.jpg")).unwrap();

    let config = ScanConfig {
        roots: vec![root.to_string_lossy().to_string()],
        include_compressed: true,
        include_similar: true,
        similarity_threshold: 88,
        ignore_system_junk: true,
        min_file_size_bytes: 1,
        preferred_folders: vec!["DCIM".to_string()],
    };

    let cancel = Arc::new(AtomicBool::new(false));
    let result = run_full_scan("test-scan".to_string(), &config, &cache, &cancel, |_| {});

    // Verify exact group found
    let exact_group = result
        .groups
        .iter()
        .find(|g| g.match_kind == MatchKind::Exact)
        .expect("Expected exact duplicate group for passport_scan.pdf");
    assert_eq!(exact_group.items.len(), 2);
    assert_eq!(exact_group.items[0].role, ItemRole::Original);
    assert_eq!(exact_group.items[1].role, ItemRole::ExactCopy);

    // Verify compressed photo group found & accurately tagged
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
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
    };
    let report = execute_cleanup(&req, &cache);
    assert_eq!(report.succeeded, 1);
    assert_eq!(report.failed, 0);
    assert!(!wa_copy_path.exists(), "File should be moved to Quarantine");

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
        }],
        quarantine_root: None,
        include_live_photo_pairs: false,
    };
    let guard_report = execute_cleanup(&stale_req, &cache);
    assert_eq!(guard_report.succeeded, 0);
    assert_eq!(guard_report.failed, 1);
    assert!(doc_copy.exists(), "Modified file must not be deleted");

    // Verify saved session can be deleted individually
    assert_eq!(cache.list_sessions().unwrap().len(), 1);
    cache.delete_session("test-scan").unwrap();
    assert!(cache.list_sessions().unwrap().is_empty());
}

#[test]
fn detects_compressed_video_versions_with_ffmpeg() {
    let Some(ffmpeg) = visual_cleanup_lib::video::ffmpeg_path() else {
        return; // Skip if ffmpeg is not installed in CI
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

    // Generate a 3-second synthetic 1280x720 high-bitrate clip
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

    // Transcode into a downscaled, low-bitrate 640x360 WhatsApp-style compressed copy
    let ok2 = std::process::Command::new(&ffmpeg)
        .args([
            "-y",
            "-v",
            "error",
            "-i",
        ])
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
        include_compressed: true,
        include_similar: true,
        similarity_threshold: 88,
        ignore_system_junk: true,
        min_file_size_bytes: 1,
        preferred_folders: vec!["DCIM".to_string()],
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

    // encodeURIComponent style (%20 for spaces, %2B for literal '+')
    let q1 = parse_query("path=%2FUsers%2Ftest%2FWhatsApp%20Video%2Fclip%20%2B%201%20(1).mp4&video=1");
    assert_eq!(
        q1.get("path").map(String::as_str),
        Some("/Users/test/WhatsApp Video/clip + 1 (1).mp4")
    );
    assert_eq!(q1.get("video").map(String::as_str), Some("1"));

    // URLSearchParams form-encoded style ('+' for spaces, %2B for literal '+')
    let q2 = parse_query("path=%2FUsers%2Ftest%2FVID_2026+%28copy+1%29.mp4&video=1");
    assert_eq!(
        q2.get("path").map(String::as_str),
        Some("/Users/test/VID_2026 (copy 1).mp4")
    );
}
