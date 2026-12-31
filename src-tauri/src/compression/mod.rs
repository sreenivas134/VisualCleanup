use image::imageops::FilterType;
use image::DynamicImage;

use crate::models::{CompressionDetails, ScannedFile};

/// Compute Structural Similarity Index (SSIM) on normalized luminance buffers.
/// Both images are resized to the same canonical working size (up to 256px longest edge)
/// so downscaled / recompressed versions of the exact same frame score >= 0.92.
pub fn compute_ssim(a: &DynamicImage, b: &DynamicImage) -> f64 {
    let (w, h) = normalized_work_dims(a.width(), a.height(), 256);
    if w < 8 || h < 8 {
        return 0.0;
    }

    let ga = a.resize_exact(w, h, FilterType::Lanczos3).to_luma8();
    let gb = b.resize_exact(w, h, FilterType::Lanczos3).to_luma8();

    let c1 = (0.01f64 * 255.0).powi(2);
    let c2 = (0.03f64 * 255.0).powi(2);

    let win = 8u32;
    let step = 4u32;
    let mut total_ssim = 0.0;
    let mut windows = 0usize;

    let mut y = 0;
    while y + win <= h {
        let mut x = 0;
        while x + win <= w {
            let mut sum_a = 0.0;
            let mut sum_b = 0.0;
            let n = (win * win) as f64;
            for dy in 0..win {
                for dx in 0..win {
                    sum_a += ga.get_pixel(x + dx, y + dy)[0] as f64;
                    sum_b += gb.get_pixel(x + dx, y + dy)[0] as f64;
                }
            }
            let mu_a = sum_a / n;
            let mu_b = sum_b / n;

            let mut var_a = 0.0;
            let mut var_b = 0.0;
            let mut cov = 0.0;
            for dy in 0..win {
                for dx in 0..win {
                    let da = ga.get_pixel(x + dx, y + dy)[0] as f64 - mu_a;
                    let db = gb.get_pixel(x + dx, y + dy)[0] as f64 - mu_b;
                    var_a += da * da;
                    var_b += db * db;
                    cov += da * db;
                }
            }
            var_a /= n - 1.0;
            var_b /= n - 1.0;
            cov /= n - 1.0;

            let num = (2.0 * mu_a * mu_b + c1) * (2.0 * cov + c2);
            let den = (mu_a * mu_a + mu_b * mu_b + c1) * (var_a + var_b + c2);
            if den > 0.0 {
                total_ssim += (num / den).clamp(0.0, 1.0);
                windows += 1;
            }
            x += step;
        }
        y += step;
    }

    if windows == 0 {
        0.0
    } else {
        total_ssim / windows as f64
    }
}

fn normalized_work_dims(w: u32, h: u32, max_edge: u32) -> (u32, u32) {
    if w == 0 || h == 0 {
        return (0, 0);
    }
    let scale = (max_edge as f64 / w.max(h) as f64).min(1.0);
    let nw = ((w as f64 * scale).round() as u32).max(16);
    let nh = ((h as f64 * scale).round() as u32).max(16);
    (nw, nh)
}

/// Checks whether two media items share essentially the same aspect ratio (< 2.5% diff).
/// Prevents heavily cropped edits from being misclassified as pure compressed copies.
pub fn aspect_ratio_compatible(a: &ScannedFile, b: &ScannedFile) -> bool {
    let (Some(wa), Some(ha), Some(wb), Some(hb)) =
        (a.meta.width, a.meta.height, b.meta.width, b.meta.height)
    else {
        return true;
    };
    if ha == 0 || hb == 0 {
        return true;
    }
    let ar_a = wa as f64 / ha as f64;
    let ar_b = wb as f64 / hb as f64;
    let diff = (ar_a - ar_b).abs() / ar_a.max(ar_b);
    diff <= 0.025
}

fn format_tier(ext: &str) -> u8 {
    match ext.to_lowercase().as_str() {
        "dng" | "cr2" | "cr3" | "nef" | "arw" | "raw" | "tiff" | "tif" => 5,
        "png" | "bmp" => 4,
        "heic" | "heif" | "avif" => 3,
        "webp" => 2,
        "jpg" | "jpeg" => 1,
        _ => 1,
    }
}

/// Evaluates whether `candidate` is an accurately verified **Compressed** copy of `original`
/// for images. Returns `Some(CompressionDetails)` if verified as compressed, or `None` if it
/// should be treated as a `Similar / Burst` variation instead.
pub fn verify_image_compression(
    original: &ScannedFile,
    candidate: &ScannedFile,
    ssim: f64,
) -> Option<CompressionDetails> {
    if !aspect_ratio_compatible(original, candidate) {
        return None;
    }
    // Tight structural lock so burst photos (blinks, hand movement) are NOT falsely marked Compressed
    if ssim < 0.92 {
        return None;
    }

    let orig_pixels = original
        .meta
        .width
        .zip(original.meta.height)
        .map(|(w, h)| w as u64 * h as u64)
        .unwrap_or(0);
    let cand_pixels = candidate
        .meta
        .width
        .zip(candidate.meta.height)
        .map(|(w, h)| w as u64 * h as u64)
        .unwrap_or(0);

    let downscaled = orig_pixels > 0
        && cand_pixels > 0
        && (cand_pixels as f64) < (orig_pixels as f64 * 0.92);

    let size_reduction_pct = if original.size > 0 && candidate.size < original.size {
        (((original.size - candidate.size) as f64 / original.size as f64) * 100.0).round() as i32
    } else {
        0
    };

    let format_downgrade = format_tier(&candidate.extension) < format_tier(&original.extension);
    let exif_stripped = original.meta.has_exif && !candidate.meta.has_exif;
    let reencoded = size_reduction_pct >= 12 || format_downgrade;

    // Require at least one concrete compression/degradation signal (or very high SSIM >= 0.965 with size drop)
    if !(downscaled || reencoded || exif_stripped || (ssim >= 0.965 && candidate.size < original.size)) {
        return None;
    }

    let mut parts = vec!["Compressed".to_string()];
    if size_reduction_pct >= 5 {
        parts.push(format!("-{size_reduction_pct}%"));
    }
    if downscaled {
        if let (Some(w), Some(h)) = (candidate.meta.width, candidate.meta.height) {
            parts.push(format!("{w}×{h}"));
        }
    } else if format_downgrade {
        parts.push(format!("{} copy", candidate.meta.format_label));
    } else {
        parts.push("Re-encoded".to_string());
    }
    if exif_stripped {
        parts.push("No EXIF".to_string());
    }

    Some(CompressionDetails {
        ssim: (ssim * 1000.0).round() / 1000.0,
        size_reduction_pct,
        downscaled,
        reencoded,
        exif_stripped,
        lower_bitrate: false,
        trimmed: false,
        summary_label: parts.join(" · "),
    })
}

/// Evaluates whether `candidate` is a verified **Compressed** (or **Trimmed**) version of `original` for videos.
pub fn verify_video_compression(
    original: &ScannedFile,
    candidate: &ScannedFile,
    avg_ssim: f64,
    is_trimmed: bool,
) -> Option<CompressionDetails> {
    if !aspect_ratio_compatible(original, candidate) {
        return None;
    }
    if avg_ssim < 0.88 {
        return None;
    }

    if let (Some(da), Some(db)) = (original.meta.duration_sec, candidate.meta.duration_sec) {
        let max_dur_diff = if is_trimmed { 15.0 } else { 1.5 };
        if (da - db).abs() > max_dur_diff {
            return None;
        }
    }

    let orig_pixels = original
        .meta
        .width
        .zip(original.meta.height)
        .map(|(w, h)| w as u64 * h as u64)
        .unwrap_or(0);
    let cand_pixels = candidate
        .meta
        .width
        .zip(candidate.meta.height)
        .map(|(w, h)| w as u64 * h as u64)
        .unwrap_or(0);

    let downscaled = orig_pixels > 0
        && cand_pixels > 0
        && (cand_pixels as f64) < (orig_pixels as f64 * 0.90);

    let lower_bitrate = match (original.meta.bitrate_bps, candidate.meta.bitrate_bps) {
        (Some(ba), Some(bb)) if ba > 0 => (bb as f64) < (ba as f64 * 0.85),
        _ => false,
    };

    let size_reduction_pct = if original.size > 0 && candidate.size < original.size {
        (((original.size - candidate.size) as f64 / original.size as f64) * 100.0).round() as i32
    } else {
        0
    };

    let reencoded = size_reduction_pct >= 10 || lower_bitrate;
    if !(downscaled || reencoded || is_trimmed) {
        return None;
    }

    let mut parts = vec![if is_trimmed {
        "Trimmed".to_string()
    } else {
        "Compressed".to_string()
    }];
    if size_reduction_pct >= 5 {
        parts.push(format!("-{size_reduction_pct}%"));
    }
    if let Some(h) = candidate.meta.height {
        if downscaled {
            parts.push(format!("{h}p"));
        }
    }
    if let Some(bps) = candidate.meta.bitrate_bps {
        let mbps = bps as f64 / 1_000_000.0;
        if mbps >= 0.1 {
            parts.push(format!("{mbps:.1} Mbps"));
        }
    }

    Some(CompressionDetails {
        ssim: (avg_ssim * 1000.0).round() / 1000.0,
        size_reduction_pct,
        downscaled,
        reencoded,
        exif_stripped: false,
        lower_bitrate,
        trimmed: is_trimmed,
        summary_label: parts.join(" · "),
    })
}
