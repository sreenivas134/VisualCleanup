use image::DynamicImage;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct VideoProbeInfo {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_sec: Option<f64>,
    pub bitrate_bps: Option<u64>,
    pub video_codec: Option<String>,
    pub fps: Option<f64>,
    pub creation_time: Option<String>,
    pub content_identifier: Option<String>,
}

fn find_binary(name: &str) -> Option<PathBuf> {
    // 1. Check alongside current executable (bundled sidecar)
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for candidate in [dir.join(name), dir.join(format!("{name}.exe"))] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    // 2. Common macOS/Linux/Windows install paths
    let extra_dirs = [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/bin",
    ];
    for dir in extra_dirs {
        let p = Path::new(dir).join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    // 3. Fallback to PATH lookup
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            for candidate in [dir.join(name), dir.join(format!("{name}.exe"))] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

pub fn ffmpeg_path() -> Option<PathBuf> {
    find_binary("ffmpeg")
}

pub fn ffprobe_path() -> Option<PathBuf> {
    find_binary("ffprobe")
}

pub fn is_ffmpeg_available() -> bool {
    ffmpeg_path().is_some()
}

pub fn is_ffprobe_available() -> bool {
    ffprobe_path().is_some()
}

#[derive(Deserialize)]
struct FfprobeOutput {
    streams: Option<Vec<FfprobeStream>>,
    format: Option<FfprobeFormat>,
}

#[derive(Deserialize)]
struct FfprobeStream {
    codec_type: Option<String>,
    codec_name: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    r_frame_rate: Option<String>,
    bit_rate: Option<String>,
    duration: Option<String>,
}

#[derive(Deserialize)]
struct FfprobeFormat {
    duration: Option<String>,
    bit_rate: Option<String>,
    tags: Option<serde_json::Map<String, serde_json::Value>>,
}

fn parse_fps(raw: &str) -> Option<f64> {
    if let Some((num, den)) = raw.split_once('/') {
        let n: f64 = num.parse().ok()?;
        let d: f64 = den.parse().ok()?;
        if d > 0.0 && n > 0.0 {
            let val = n / d;
            if val <= 240.0 {
                return Some((val * 100.0).round() / 100.0);
            }
        }
    } else if let Ok(v) = raw.parse::<f64>() {
        if v > 0.0 && v <= 240.0 {
            return Some(v);
        }
    }
    None
}

pub fn probe_video(path: &Path) -> Option<VideoProbeInfo> {
    let bin = ffprobe_path()?;
    let output = Command::new(bin)
        .args([
            "-v",
            "quiet",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
        ])
        .arg(path)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }

    let parsed: FfprobeOutput = serde_json::from_slice(&output.stdout).ok()?;
    let video_stream = parsed
        .streams
        .as_ref()
        .and_then(|streams| streams.iter().find(|s| s.codec_type.as_deref() == Some("video")));

    let duration_sec = parsed
        .format
        .as_ref()
        .and_then(|f| f.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .or_else(|| {
            video_stream
                .and_then(|s| s.duration.as_deref())
                .and_then(|d| d.parse::<f64>().ok())
        });

    let bitrate_bps = video_stream
        .and_then(|s| s.bit_rate.as_deref())
        .and_then(|b| b.parse::<u64>().ok())
        .or_else(|| {
            parsed
                .format
                .as_ref()
                .and_then(|f| f.bit_rate.as_deref())
                .and_then(|b| b.parse::<u64>().ok())
        });

    let tags = parsed.format.as_ref().and_then(|f| f.tags.as_ref());
    let creation_time = tags.and_then(|t| {
        t.get("creation_time")
            .or_else(|| t.get("com.apple.quicktime.creationdate"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });
    let content_identifier = tags.and_then(|t| {
        t.get("com.apple.quicktime.content.identifier")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    });

    Some(VideoProbeInfo {
        width: video_stream.and_then(|s| s.width),
        height: video_stream.and_then(|s| s.height),
        duration_sec,
        bitrate_bps,
        video_codec: video_stream.and_then(|s| s.codec_name.clone()),
        fps: video_stream
            .and_then(|s| s.r_frame_rate.as_deref())
            .and_then(parse_fps),
        creation_time,
        content_identifier,
    })
}

/// Extract up to 7 evenly-spaced keyframes from a video as in-memory DynamicImages
/// for perceptual hashing, trimmed-clip subsequence matching, and SSIM verification.
pub fn extract_video_keyframes(path: &Path, duration_sec: f64) -> Vec<DynamicImage> {
    let Some(bin) = ffmpeg_path() else {
        return Vec::new();
    };
    let fractions = [0.08, 0.22, 0.36, 0.50, 0.64, 0.78, 0.92];
    let mut frames = Vec::with_capacity(fractions.len());

    for frac in fractions {
        let ts = if duration_sec > 0.5 {
            (duration_sec * frac).max(0.0)
        } else {
            0.0
        };
        if let Some(img) = extract_single_frame(&bin, path, ts, 256) {
            frames.push(img);
        }
        if duration_sec <= 0.5 {
            break;
        }
    }
    frames
}

pub fn extract_single_frame(
    ffmpeg_bin: &Path,
    path: &Path,
    timestamp_sec: f64,
    max_width: u32,
) -> Option<DynamicImage> {
    let scale = format!("scale='min({max_width},iw)':-2");
    let ts_str = format!("{timestamp_sec:.3}");
    let output = Command::new(ffmpeg_bin)
        .args([
            "-v",
            "error",
            "-ss",
            &ts_str,
            "-i",
        ])
        .arg(path)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &scale,
            "-f",
            "image2pipe",
            "-vcodec",
            "png",
            "-",
        ])
        .output()
        .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    image::load_from_memory(&output.stdout).ok()
}

/// Decode HEIC/HEIF/DNG or unusual formats via ffmpeg (or macOS `sips` fallback) into a DynamicImage.
pub fn decode_with_external_tool(path: &Path, max_dim: u32) -> Option<DynamicImage> {
    if let Some(bin) = ffmpeg_path() {
        let scale = format!("scale='min({max_dim},iw)':-2");
        if let Ok(output) = Command::new(&bin)
            .args(["-v", "error", "-i"])
            .arg(path)
            .args([
                "-frames:v",
                "1",
                "-vf",
                &scale,
                "-f",
                "image2pipe",
                "-vcodec",
                "png",
                "-",
            ])
            .output()
        {
            if output.status.success() && !output.stdout.is_empty() {
                if let Ok(img) = image::load_from_memory(&output.stdout) {
                    return Some(img);
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let tmp = std::env::temp_dir().join(format!("vc_sips_{}.jpg", uuid::Uuid::new_v4()));
        let status = Command::new("/usr/bin/sips")
            .args(["-s", "format", "jpeg", "-Z", &max_dim.to_string()])
            .arg(path)
            .args(["--out"])
            .arg(&tmp)
            .output();
        if let Ok(out) = status {
            if out.status.success() {
                let loaded = image::open(&tmp).ok();
                let _ = std::fs::remove_file(&tmp);
                return loaded;
            }
        }
        let _ = std::fs::remove_file(&tmp);
    }

    None
}

fn save_jpg_atomically(img: &DynamicImage, dest_jpg: &Path) -> bool {
    let tmp_name = format!(
        ".{}.{}.tmp.jpg",
        dest_jpg
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "thumb".to_string()),
        uuid::Uuid::new_v4()
    );
    let tmp_path = dest_jpg.with_file_name(tmp_name);
    if img.to_rgb8().save(&tmp_path).is_ok() {
        if std::fs::rename(&tmp_path, dest_jpg).is_ok() {
            return true;
        }
        let _ = std::fs::remove_file(&tmp_path);
    }
    false
}

/// Generate a cached JPEG thumbnail for any image or video.
pub fn generate_thumbnail(
    source_path: &Path,
    dest_jpg: &Path,
    is_video: bool,
    duration_sec: Option<f64>,
    orientation: u32,
) -> bool {
    if let Ok(md) = std::fs::metadata(dest_jpg) {
        if md.is_file() && md.len() > 0 {
            return true;
        }
    }

    if is_video {
        if let Some(bin) = ffmpeg_path() {
            let ts = duration_sec.map(|d| (d * 0.2).min(5.0)).unwrap_or(0.0);
            if let Some(frame) = extract_single_frame(&bin, source_path, ts, 480) {
                return save_jpg_atomically(&frame, dest_jpg);
            }
            // Fallback to first frame (t = 0.0) if seeking failed on short/re-encoded clips
            if ts > 0.0 {
                if let Some(frame) = extract_single_frame(&bin, source_path, 0.0, 480) {
                    return save_jpg_atomically(&frame, dest_jpg);
                }
            }
        }
        return false;
    }

    // Standard image path
    let img_opt = image::open(source_path)
        .ok()
        .map(|img| apply_exif_orientation(img, orientation))
        .or_else(|| decode_with_external_tool(source_path, 480));

    if let Some(img) = img_opt {
        let thumb = img.thumbnail(480, 480);
        return save_jpg_atomically(&thumb, dest_jpg);
    }
    false
}

pub fn apply_exif_orientation(img: DynamicImage, orientation: u32) -> DynamicImage {
    match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    }
}
