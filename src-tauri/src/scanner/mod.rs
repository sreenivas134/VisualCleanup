use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use jwalk::WalkDir;

use crate::models::{MediaCategory, MediaMetadata, ScanConfig, ScannedFile};

const SYSTEM_JUNK_NAMES: &[&str] = &[
    ".ds_store",
    "thumbs.db",
    "desktop.ini",
    ".localized",
    "icon\r",
];

const SYSTEM_JUNK_DIRS: &[&str] = &[
    ".spotlight-v100",
    ".trashes",
    ".fseventsd",
    "@eadir",
    "$recycle.bin",
    "system volume information",
    "_visualcleanup_quarantine",
    ".git",
    "node_modules",
];

const IMAGE_EXTS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "heic", "heif", "gif", "bmp", "tif", "tiff", "avif", "dng",
    "cr2", "cr3", "nef", "arw", "orf", "rw2",
];

const VIDEO_EXTS: &[&str] = &[
    "mp4", "mov", "m4v", "mkv", "avi", "3gp", "3g2", "webm", "wmv", "flv", "mts", "m2ts", "mpg",
    "mpeg", "ts",
];

pub fn is_junk_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    if lower.starts_with("._") {
        return true;
    }
    SYSTEM_JUNK_NAMES.contains(&lower.as_str())
}

pub fn is_junk_dir(name: &str) -> bool {
    let lower = name.to_lowercase();
    SYSTEM_JUNK_DIRS.contains(&lower.as_str())
}

pub fn classify_file(path: &Path, ext_lower: &str) -> (MediaCategory, String) {
    // Fast magic-byte header sniff (first 64 bytes)
    if let Ok(mut f) = File::open(path) {
        let mut buf = [0u8; 64];
        if let Ok(n) = f.read(&mut buf) {
            if let Some(kind) = infer::get(&buf[..n]) {
                let mime = kind.mime_type();
                let label = kind.extension().to_uppercase();
                if mime.starts_with("image/") {
                    return (MediaCategory::Image, label);
                }
                if mime.starts_with("video/") {
                    return (MediaCategory::Video, label);
                }
            }
        }
    }

    if IMAGE_EXTS.contains(&ext_lower) {
        return (MediaCategory::Image, ext_lower.to_uppercase());
    }
    if VIDEO_EXTS.contains(&ext_lower) {
        return (MediaCategory::Video, ext_lower.to_uppercase());
    }

    let label = if ext_lower.is_empty() {
        "FILE".to_string()
    } else {
        ext_lower.to_uppercase()
    };
    (MediaCategory::Other, label)
}

pub fn read_image_exif(path: &Path, meta: &mut MediaMetadata) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let mut bufreader = BufReader::new(file);
    let Ok(exif_data) = exif::Reader::new().read_from_container(&mut bufreader) else {
        return;
    };

    let mut meaningful_exif = false;

    if let Some(field) = exif_data.get_field(exif::Tag::Orientation, exif::In::PRIMARY) {
        if let Some(v) = field.value.get_uint(0) {
            meta.orientation = v;
        }
    }
    if let Some(field) = exif_data.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY) {
        let val = field.display_value().to_string();
        if !val.trim().is_empty() {
            meta.date_taken = Some(val);
            meaningful_exif = true;
        }
    }
    if let Some(field) = exif_data.get_field(exif::Tag::Model, exif::In::PRIMARY) {
        let val = field.display_value().with_unit(&exif_data).to_string();
        let cleaned = val.trim().trim_matches('"').to_string();
        if !cleaned.is_empty() {
            meta.camera_model = Some(cleaned);
            meaningful_exif = true;
        }
    }
    if exif_data
        .get_field(exif::Tag::GPSLatitude, exif::In::PRIMARY)
        .is_some()
    {
        meta.has_gps = true;
        meaningful_exif = true;
    }

    meta.has_exif = meaningful_exif;
}

pub struct WalkOutput {
    pub files: Vec<ScannedFile>,
    pub folders_scanned: usize,
    pub skipped_unreadable: usize,
}

pub fn walk_roots<F>(
    config: &ScanConfig,
    cancel_flag: &Arc<AtomicBool>,
    mut on_progress: F,
) -> WalkOutput
where
    F: FnMut(usize, usize),
{
    let mut files = Vec::new();
    let mut seen_canonical: HashSet<PathBuf> = HashSet::new();
    let folders_scanned = AtomicUsize::new(0);
    let skipped_unreadable = AtomicUsize::new(0);

    for root_str in &config.roots {
        if cancel_flag.load(Ordering::Relaxed) {
            break;
        }
        let root_path = PathBuf::from(root_str);
        if !root_path.exists() {
            continue;
        }
        let ignore_junk = config.ignore_system_junk;

        let walker = WalkDir::new(&root_path)
            .skip_hidden(false)
            .follow_links(false)
            .process_read_dir(move |_depth, _path, _state, children| {
                if ignore_junk {
                    children.retain(|entry_res| {
                        if let Ok(entry) = entry_res {
                            let name = entry.file_name.to_string_lossy();
                            if entry.file_type.is_dir() && is_junk_dir(&name) {
                                return false;
                            }
                            if entry.file_type.is_file() && is_junk_file(&name) {
                                return false;
                            }
                        }
                        true
                    });
                }
            });

        for entry_res in walker {
            if cancel_flag.load(Ordering::Relaxed) {
                break;
            }
            let entry = match entry_res {
                Ok(e) => e,
                Err(_) => {
                    skipped_unreadable.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };

            if entry.file_type.is_dir() {
                folders_scanned.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if !entry.file_type.is_file() {
                continue;
            }

            let path = entry.path();
            let canonical = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
            if !seen_canonical.insert(canonical) {
                continue;
            }

            let md = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => {
                    skipped_unreadable.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };

            let size = md.len();
            if size < config.min_file_size_bytes {
                continue;
            }

            let mtime_ms = md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);

            let created_ms = md
                .created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(mtime_ms);

            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let extension = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();

            let (category, format_label) = classify_file(&path, &extension);

            let rel_path = path
                .strip_prefix(&root_path)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let parent_rel = Path::new(&rel_path)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();

            let mut meta = MediaMetadata::default();
            meta.format_label = format_label;

            files.push(ScannedFile {
                id: uuid::Uuid::new_v4().to_string(),
                path: path.to_string_lossy().to_string(),
                root: root_str.clone(),
                rel_path,
                parent_rel,
                file_name,
                extension,
                size,
                mtime_ms,
                created_ms,
                category,
                meta,
                full_hash: None,
                phash: None,
                dhash: None,
                video_keyframes: Vec::new(),
                live_photo_pair_path: None,
            });

            if files.len() % 150 == 0 {
                on_progress(files.len(), folders_scanned.load(Ordering::Relaxed));
            }
        }
    }

    // Detect Apple Live Photo pairs: matching parent directory + matching stem
    // where one is HEIC/JPG and the other is a short MOV clip (< 10 MB / same stem)
    link_live_photo_pairs(&mut files);

    let total_folders = folders_scanned.load(Ordering::Relaxed);
    on_progress(files.len(), total_folders);

    WalkOutput {
        files,
        folders_scanned: total_folders,
        skipped_unreadable: skipped_unreadable.load(Ordering::Relaxed),
    }
}

fn link_live_photo_pairs(files: &mut [ScannedFile]) {
    let mut mov_index: HashMap<(String, String), String> = HashMap::new();
    for f in files.iter() {
        if f.extension == "mov" && f.size <= 15 * 1024 * 1024 {
            let parent = Path::new(&f.path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let stem = Path::new(&f.file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            mov_index.insert((parent, stem), f.path.clone());
        }
    }

    for f in files.iter_mut() {
        if f.category == MediaCategory::Image
            && matches!(f.extension.as_str(), "heic" | "heif" | "jpg" | "jpeg")
        {
            let parent = Path::new(&f.path)
                .parent()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default();
            let stem = Path::new(&f.file_name)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if let Some(mov_path) = mov_index.get(&(parent, stem)) {
                f.live_photo_pair_path = Some(mov_path.clone());
            }
        }
    }
}
