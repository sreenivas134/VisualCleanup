use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MediaCategory {
    Image,
    Video,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MatchKind {
    Exact,
    Compressed,
    Similar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemRole {
    Original,
    ExactCopy,
    CompressedCopy,
    SimilarCopy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SmartRule {
    SmartKeep,
    HighestQuality,
    Sharpest,
    Oldest,
    Newest,
    ShortestPath,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DeleteMode {
    Trash,
    Quarantine,
    Hardlink,
    Permanent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClutterKind {
    Screenshot,
    BlurryPhoto,
    SpaceHog,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanConfig {
    pub roots: Vec<String>,
    #[serde(default)]
    pub protected_roots: Vec<String>,
    #[serde(default)]
    pub compare_across_roots_only: bool,
    pub include_compressed: bool,
    pub include_similar: bool,
    /// Similarity threshold 0..100 (default 88; higher = stricter)
    pub similarity_threshold: u8,
    pub ignore_system_junk: bool,
    #[serde(default = "default_true")]
    pub skip_cloud_placeholders: bool,
    #[serde(default = "default_true")]
    pub scan_clutter: bool,
    pub min_file_size_bytes: u64,
    #[serde(default)]
    pub max_file_size_bytes: Option<u64>,
    #[serde(default)]
    pub exclude_patterns: Vec<String>,
    pub preferred_folders: Vec<String>,
}

fn default_true() -> bool {
    true
}

impl Default for ScanConfig {
    fn default() -> Self {
        Self {
            roots: Vec::new(),
            protected_roots: Vec::new(),
            compare_across_roots_only: false,
            include_compressed: true,
            include_similar: true,
            similarity_threshold: 88,
            ignore_system_junk: true,
            skip_cloud_placeholders: true,
            scan_clutter: true,
            min_file_size_bytes: 1,
            max_file_size_bytes: None,
            exclude_patterns: Vec::new(),
            preferred_folders: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaMetadata {
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_sec: Option<f64>,
    pub bitrate_bps: Option<u64>,
    pub video_codec: Option<String>,
    pub fps: Option<f64>,
    pub format_label: String,
    pub has_exif: bool,
    pub date_taken: Option<String>,
    pub camera_model: Option<String>,
    pub has_gps: bool,
    pub orientation: u32,
    #[serde(default)]
    pub sharpness_score: Option<f64>,
}

impl Default for MediaMetadata {
    fn default() -> Self {
        Self {
            width: None,
            height: None,
            duration_sec: None,
            bitrate_bps: None,
            video_codec: None,
            fps: None,
            format_label: "FILE".to_string(),
            has_exif: false,
            date_taken: None,
            camera_model: None,
            has_gps: false,
            orientation: 1,
            sharpness_score: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScannedFile {
    pub id: String,
    pub path: String,
    pub root: String,
    pub rel_path: String,
    pub parent_rel: String,
    pub file_name: String,
    pub extension: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub created_ms: i64,
    pub category: MediaCategory,
    pub meta: MediaMetadata,
    pub full_hash: Option<String>,
    pub phash: Option<u64>,
    pub dhash: Option<u64>,
    pub video_keyframes: Vec<u64>,
    pub live_photo_pair_path: Option<String>,
    #[serde(default)]
    pub sidecar_paths: Vec<String>,
    #[serde(default)]
    pub is_protected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompressionDetails {
    /// 0.0..1.0 SSIM score against the original
    pub ssim: f64,
    /// Percentage reduction in bytes (e.g. 94 means -94% smaller)
    pub size_reduction_pct: i32,
    pub downscaled: bool,
    pub reencoded: bool,
    pub exif_stripped: bool,
    pub lower_bitrate: bool,
    #[serde(default)]
    pub trimmed: bool,
    /// Short pill label, e.g. "Compressed · -94% · 1600×1200"
    pub summary_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateItem {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub root: String,
    pub rel_path: String,
    pub parent_rel: String,
    pub file_name: String,
    pub extension: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub category: MediaCategory,
    pub meta: MediaMetadata,
    pub role: ItemRole,
    pub is_recommended_keep: bool,
    pub keep_reasons: Vec<String>,
    pub quality_score: f64,
    pub similarity_pct: f64,
    pub compression: Option<CompressionDetails>,
    pub live_photo_pair_path: Option<String>,
    #[serde(default)]
    pub sidecar_paths: Vec<String>,
    #[serde(default)]
    pub is_protected: bool,
    #[serde(default)]
    pub is_sharpest: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateGroup {
    pub id: String,
    pub match_kind: MatchKind,
    pub category: MediaCategory,
    pub items: Vec<DuplicateItem>,
    pub reclaimable_bytes: u64,
    pub total_bytes: u64,
    pub avg_similarity_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFolderEntry {
    pub folder_path: String,
    pub rel_path: String,
    pub is_protected: bool,
    pub file_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DuplicateFolderGroup {
    pub id: String,
    pub file_count: usize,
    pub folder_bytes: u64,
    pub reclaimable_bytes: u64,
    pub folders: Vec<DuplicateFolderEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClutterItem {
    pub id: String,
    pub path: String,
    pub rel_path: String,
    pub parent_rel: String,
    pub file_name: String,
    pub extension: String,
    pub size: u64,
    pub mtime_ms: i64,
    pub category: MediaCategory,
    pub meta: MediaMetadata,
    pub clutter_kind: ClutterKind,
    pub reason: String,
    pub is_protected: bool,
    pub sidecar_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderWaste {
    pub folder_path: String,
    pub duplicate_count: usize,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStats {
    pub total_files_scanned: usize,
    pub total_folders_scanned: usize,
    pub total_bytes_scanned: u64,
    pub exact_groups: usize,
    pub compressed_groups: usize,
    pub similar_groups: usize,
    pub exact_reclaimable_bytes: u64,
    pub compressed_reclaimable_bytes: u64,
    pub similar_reclaimable_bytes: u64,
    pub total_reclaimable_bytes: u64,
    pub image_reclaimable_bytes: u64,
    pub video_reclaimable_bytes: u64,
    pub other_reclaimable_bytes: u64,
    pub skipped_unreadable: usize,
    #[serde(default)]
    pub skipped_cloud_placeholders: usize,
    #[serde(default)]
    pub duplicate_folder_groups: usize,
    #[serde(default)]
    pub clutter_items_count: usize,
    pub duration_ms: u64,
    pub ffmpeg_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub scan_id: String,
    pub phase: String,
    pub message: String,
    pub files_discovered: usize,
    pub files_processed: usize,
    pub folders_scanned: usize,
    pub groups_found: usize,
    pub reclaimable_bytes: u64,
    pub percent: f64,
    #[serde(default)]
    pub phase_completed: usize,
    #[serde(default)]
    pub phase_total: usize,
    #[serde(default)]
    pub eta_seconds: Option<u64>,
    #[serde(default)]
    pub items_per_sec: Option<f64>,
    #[serde(default)]
    pub current_item: Option<String>,
    #[serde(default)]
    pub awake_lock_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    pub scan_id: String,
    pub roots: Vec<String>,
    #[serde(default)]
    pub protected_roots: Vec<String>,
    pub created_at: String,
    pub stats: ScanStats,
    pub groups: Vec<DuplicateGroup>,
    #[serde(default)]
    pub duplicate_folders: Vec<DuplicateFolderGroup>,
    #[serde(default)]
    pub clutter_items: Vec<ClutterItem>,
    pub top_wasted_folders: Vec<FolderWaste>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSessionSummary {
    pub scan_id: String,
    pub roots: Vec<String>,
    pub created_at: String,
    pub total_groups: usize,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupFileTarget {
    pub path: String,
    pub expected_size: u64,
    pub expected_mtime_ms: i64,
    pub group_id: String,
    pub live_photo_pair_path: Option<String>,
    #[serde(default)]
    pub sidecar_paths: Vec<String>,
    /// Kept Original path (used for Hardlink replacement & Earliest Timestamp preservation)
    #[serde(default)]
    pub keep_original_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupRequest {
    pub mode: DeleteMode,
    pub targets: Vec<CleanupFileTarget>,
    pub quarantine_root: Option<String>,
    pub include_live_photo_pairs: bool,
    #[serde(default = "default_true")]
    pub include_sidecars: bool,
    #[serde(default)]
    pub preserve_earliest_timestamp: bool,
    #[serde(default)]
    pub remove_empty_dirs: bool,
    #[serde(default)]
    pub scan_roots: Vec<String>,
    #[serde(default)]
    pub protected_roots: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupItemOutcome {
    pub path: String,
    pub success: bool,
    pub bytes_freed: u64,
    pub quarantined_to: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub batch_id: String,
    pub mode: DeleteMode,
    pub succeeded: usize,
    pub failed: usize,
    pub bytes_freed: u64,
    #[serde(default)]
    pub empty_dirs_removed: usize,
    #[serde(default)]
    pub timestamps_preserved: usize,
    pub outcomes: Vec<CleanupItemOutcome>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantineItemRecord {
    pub id: String,
    pub batch_id: String,
    pub original_path: String,
    pub quarantined_path: String,
    pub size: u64,
    pub restored: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuarantineBatch {
    pub batch_id: String,
    pub created_at: String,
    pub total_items: usize,
    pub active_items: usize,
    pub total_bytes: u64,
    pub items: Vec<QuarantineItemRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvironmentInfo {
    pub ffmpeg_available: bool,
    pub ffprobe_available: bool,
    pub platform: String,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheStats {
    pub db_bytes: u64,
    pub thumbnails_bytes: u64,
    pub thumbnails_count: usize,
    pub quarantine_bytes: u64,
    pub sessions_count: usize,
    pub fingerprints_count: usize,
}
