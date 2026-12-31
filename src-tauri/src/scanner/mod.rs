use std::collections::{HashMap, HashSet};
use std::fs::{File, Metadata};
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

/// Detect cloud-only placeholder stubs (iCloud Drive dataless files on macOS,
/// OneDrive/Dropbox Recall-on-Data-Access files on Windows) so scanning never
/// triggers gigabytes of unwanted cloud downloads.
pub fn is_cloud_placeholder(path: &Path, md: &Metadata) -> bool {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let lower = name.to_lowercase();
        if lower.ends_with(".icloud") || lower.ends_with(".gdoc") || lower.ends_with(".gsheet") {
            return true;
        }
    }

    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        // SF_DATALESS = 0x40000000 on APFS / macOS FileProvider / iCloud Drive
        const SF_DATALESS: u32 = 0x4000_0000;
        if (md.st_flags() & SF_DATALESS) != 0 {
            return true;
        }
    }

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_OFFLINE: u32 = 0x0000_1000;
        const FILE_ATTRIBUTE_RECALL_ON_OPEN: u32 = 0x0004_0000;
        const FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
        let attrs = md.file_attributes();
        if (attrs
            & (FILE_ATTRIBUTE_OFFLINE
                | FILE_ATTRIBUTE_RECALL_ON_OPEN
                | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS))
            != 0
        {
            return true;
        }
    }

    let _ = md;
    false
}

/// Match user-supplied exclusion patterns (supports simple `*` wildcard or path substring).
pub fn matches_exclude_pattern(rel_path: &str, file_name: &str, patterns: &[String]) -> bool {
    if patterns.is_empty() {
        return false;
    }
    let rel_lower = rel_path.to_lowercase();
    let name_lower = file_name.to_lowercase();

    for raw in patterns {
        let pat = raw.trim().to_lowercase();
        if pat.is_empty() {
            continue;
        }
        if let Some(ext_pat) = pat.strip_prefix("*.") {
            if name_lower.ends_with(&format!(".{ext_pat}")) {
                return true;
            }
        } else if pat.contains('*') {
            let parts: Vec<&str> = pat.split('*').filter(|s| !s.is_empty()).collect();
            if parts.iter().all(|part| rel_lower.contains(part)) {
                return true;
            }
        } else if rel_lower.contains(&pat) || name_lower.contains(&pat) {
            return true;
        }
    }
    false
}

pub fn path_is_under_protected(path: &Path, protected_roots: &[PathBuf]) -> bool {
    if protected_roots.is_empty() {
        return false;
    }
    let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    protected_roots.iter().any(|pr| canon.starts_with(pr))
}

pub fn classify_file(path: &Path, ext_lower: &str) -> (MediaCategory, String) {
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
    pub skipped_cloud_placeholders: usize,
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
    let skipped_cloud_placeholders = AtomicUsize::new(0);

    let protected_canon: Vec<PathBuf> = config
        .protected_roots
        .iter()
        .map(|r| {
            let p = PathBuf::from(r);
            std::fs::canonicalize(&p).unwrap_or(p)
        })
        .collect();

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
            .parallelism(jwalk::Parallelism::RayonNewPool(2))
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
            if !seen_canonical.insert(canonical.clone()) {
                continue;
            }

            let md = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => {
                    skipped_unreadable.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };

            if config.skip_cloud_placeholders && is_cloud_placeholder(&path, &md) {
                skipped_cloud_placeholders.fetch_add(1, Ordering::Relaxed);
                continue;
            }

            let size = md.len();
            if size < config.min_file_size_bytes {
                continue;
            }
            if let Some(max_sz) = config.max_file_size_bytes {
                if max_sz > 0 && size > max_sz {
                    continue;
                }
            }

            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            let rel_path = path
                .strip_prefix(&root_path)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");

            if matches_exclude_pattern(&rel_path, &file_name, &config.exclude_patterns) {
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

            let extension = path
                .extension()
                .map(|e| e.to_string_lossy().to_lowercase())
                .unwrap_or_default();

            let (category, format_label) = classify_file(&path, &extension);

            let parent_rel = Path::new(&rel_path)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();

            let mut meta = MediaMetadata::default();
            meta.format_label = format_label;
            let is_protected = protected_canon.iter().any(|pr| canonical.starts_with(pr));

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
                sidecar_paths: Vec::new(),
                is_protected,
            });

            if files.len() % 150 == 0 {
                on_progress(files.len(), folders_scanned.load(Ordering::Relaxed));
            }
        }
    }

    // Link mobile ecosystem sidecars (Apple Live Photo .MOV, Apple .AAE, Google Takeout .json)
    // and remove linked .AAE / Takeout .json files from standalone duplicate scanning noise.
    link_mobile_sidecars(&mut files);

    let total_folders = folders_scanned.load(Ordering::Relaxed);
    on_progress(files.len(), total_folders);

    WalkOutput {
        files,
        folders_scanned: total_folders,
        skipped_unreadable: skipped_unreadable.load(Ordering::Relaxed),
        skipped_cloud_placeholders: skipped_cloud_placeholders.load(Ordering::Relaxed),
    }
}

fn link_mobile_sidecars(files: &mut Vec<ScannedFile>) {
    let mut mov_index: HashMap<(String, String), String> = HashMap::new();
    let mut aae_index: HashMap<(String, String), String> = HashMap::new();
    let mut json_by_full_name: HashMap<(String, String), String> = HashMap::new();

    for f in files.iter() {
        let parent = Path::new(&f.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let lower_name = f.file_name.to_lowercase();
        let stem = Path::new(&f.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        if f.extension == "mov" && f.size <= 15 * 1024 * 1024 {
            mov_index.insert((parent, stem), f.path.clone());
        } else if f.extension == "aae" {
            aae_index.insert((parent, stem), f.path.clone());
        } else if f.extension == "json" {
            // Google Takeout patterns: "IMG_1234.jpg.json" or "IMG_1234.jpg.supplemental-metadata.json"
            if let Some(base) = lower_name
                .strip_suffix(".supplemental-metadata.json")
                .or_else(|| lower_name.strip_suffix(".json"))
            {
                json_by_full_name.insert((parent, base.to_string()), f.path.clone());
            }
        }
    }

    let mut linked_metadata_sidecars: HashSet<String> = HashSet::new();

    for f in files.iter_mut() {
        if f.category == MediaCategory::Other {
            continue;
        }
        let parent = Path::new(&f.path)
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let lower_name = f.file_name.to_lowercase();
        let stem = Path::new(&f.file_name)
            .file_stem()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        // 1. Apple Live Photo .MOV pair
        if f.category == MediaCategory::Image
            && matches!(f.extension.as_str(), "heic" | "heif" | "jpg" | "jpeg")
        {
            if let Some(mov_path) = mov_index.get(&(parent.clone(), stem.clone())) {
                f.live_photo_pair_path = Some(mov_path.clone());
                f.sidecar_paths.push(mov_path.clone());
            }
        }

        // 2. Apple .AAE edit sidecar
        if let Some(aae_path) = aae_index.get(&(parent.clone(), stem.clone())) {
            f.sidecar_paths.push(aae_path.clone());
            linked_metadata_sidecars.insert(aae_path.clone());
        }

        // 3. Google Takeout .json sidecar (matches full filename or stem)
        if let Some(json_path) = json_by_full_name
            .get(&(parent.clone(), lower_name))
            .or_else(|| json_by_full_name.get(&(parent, stem)))
        {
            f.sidecar_paths.push(json_path.clone());
            linked_metadata_sidecars.insert(json_path.clone());
        }
    }

    // Remove linked .AAE & Takeout .json files from standalone file list so they follow their parent media
    if !linked_metadata_sidecars.is_empty() {
        files.retain(|f| !linked_metadata_sidecars.contains(&f.path));
    }
}
