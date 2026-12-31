use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::cache::AppCache;
use crate::models::{
    CleanupItemOutcome, CleanupReport, CleanupRequest, DeleteMode, QuarantineItemRecord,
};

fn move_file_safely(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            // Cross-device move fallback (e.g. external SD card / USB -> local Quarantine)
            fs::copy(src, dst)?;
            fs::remove_file(src)?;
            Ok(())
        }
    }
}

fn verify_unchanged(path: &Path, expected_size: u64, expected_mtime_ms: i64) -> Result<u64, String> {
    let md = fs::metadata(path).map_err(|e| format!("File no longer accessible: {e}"))?;
    if !md.is_file() {
        return Err("Target is not a regular file".to_string());
    }
    let actual_size = md.len();
    if expected_size > 0 && actual_size != expected_size {
        return Err(format!(
            "File size changed since scan (expected {expected_size} B, found {actual_size} B); skipped for safety"
        ));
    }
    if expected_mtime_ms > 0 {
        let actual_mtime_ms = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if (actual_mtime_ms - expected_mtime_ms).abs() > 2500 {
            return Err("File was modified externally since scan; skipped for safety".to_string());
        }
    }
    Ok(actual_size)
}

pub fn execute_cleanup(req: &CleanupRequest, cache: &AppCache) -> CleanupReport {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let quarantine_base = req
        .quarantine_root
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| cache.default_quarantine_dir.clone())
        .join(&batch_id);

    let mut outcomes = Vec::new();
    let mut quarantine_records = Vec::new();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut bytes_freed = 0u64;

    // Expand targets to include paired Apple Live Photo MOV sidecars if opted in
    let mut expanded: Vec<(String, u64, i64)> = Vec::new();
    for t in &req.targets {
        expanded.push((t.path.clone(), t.expected_size, t.expected_mtime_ms));
        if req.include_live_photo_pairs {
            if let Some(ref pair_path) = t.live_photo_pair_path {
                if Path::new(pair_path).is_file() {
                    let pair_size = fs::metadata(pair_path).map(|m| m.len()).unwrap_or(0);
                    expanded.push((pair_path.clone(), pair_size, 0));
                }
            }
        }
    }

    for (path_str, expected_size, expected_mtime_ms) in expanded {
        let path = Path::new(&path_str);
        let actual_size = match verify_unchanged(path, expected_size, expected_mtime_ms) {
            Ok(sz) => sz,
            Err(err) => {
                failed += 1;
                outcomes.push(CleanupItemOutcome {
                    path: path_str,
                    success: false,
                    bytes_freed: 0,
                    quarantined_to: None,
                    error: Some(err),
                });
                continue;
            }
        };

        let result: Result<Option<String>, String> = match req.mode {
            DeleteMode::Trash => trash::delete(path)
                .map(|_| None)
                .map_err(|e| format!("Failed to move to OS Trash: {e}")),
            DeleteMode::Quarantine => {
                let item_id = uuid::Uuid::new_v4().to_string();
                let fname = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string());
                let dst = quarantine_base.join(format!("{}_{}", &item_id[..8], fname));
                move_file_safely(path, &dst)
                    .map(|_| {
                        let dst_str = dst.to_string_lossy().to_string();
                        quarantine_records.push(QuarantineItemRecord {
                            id: item_id,
                            batch_id: batch_id.clone(),
                            original_path: path_str.clone(),
                            quarantined_path: dst_str.clone(),
                            size: actual_size,
                            restored: false,
                        });
                        Some(dst_str)
                    })
                    .map_err(|e| format!("Failed to move to Quarantine: {e}"))
            }
            DeleteMode::Permanent => fs::remove_file(path)
                .map(|_| None)
                .map_err(|e| format!("Failed to delete permanently: {e}")),
        };

        match result {
            Ok(q_to) => {
                succeeded += 1;
                bytes_freed += actual_size;
                outcomes.push(CleanupItemOutcome {
                    path: path_str,
                    success: true,
                    bytes_freed: actual_size,
                    quarantined_to: q_to,
                    error: None,
                });
            }
            Err(err) => {
                failed += 1;
                outcomes.push(CleanupItemOutcome {
                    path: path_str,
                    success: false,
                    bytes_freed: 0,
                    quarantined_to: None,
                    error: Some(err),
                });
            }
        }
    }

    if !quarantine_records.is_empty() {
        let _ = cache.record_quarantine_batch(&batch_id, &quarantine_records);
        let manifest_path = quarantine_base.join("manifest.json");
        if let Ok(json) = serde_json::to_string_pretty(&quarantine_records) {
            let _ = fs::write(manifest_path, json);
        }
    }

    CleanupReport {
        batch_id,
        mode: req.mode,
        succeeded,
        failed,
        bytes_freed,
        outcomes,
    }
}

pub fn restore_quarantine_item(item: &QuarantineItemRecord, cache: &AppCache) -> Result<String, String> {
    let src = Path::new(&item.quarantined_path);
    if !src.is_file() {
        return Err("Quarantined file is missing on disk".to_string());
    }
    let mut dst = PathBuf::from(&item.original_path);
    if dst.exists() {
        // Avoid silently overwriting an existing file at the destination
        let stem = dst
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "restored".to_string());
        let ext = dst
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        let parent = dst.parent().unwrap_or_else(|| Path::new("."));
        dst = parent.join(format!("{stem}_restored_{}{ext}", &item.id[..6]));
    }
    move_file_safely(src, &dst).map_err(|e| format!("Restore failed: {e}"))?;
    let _ = cache.mark_quarantine_item_restored(&item.id);
    Ok(dst.to_string_lossy().to_string())
}

pub fn restore_quarantine_batch(batch_id: &str, cache: &AppCache) -> Result<usize, String> {
    let batches = cache
        .list_quarantine_batches()
        .map_err(|e| e.to_string())?;
    let batch = batches
        .into_iter()
        .find(|b| b.batch_id == batch_id)
        .ok_or_else(|| "Quarantine batch not found".to_string())?;

    let mut restored_count = 0usize;
    for item in batch.items {
        if item.restored {
            continue;
        }
        if restore_quarantine_item(&item, cache).is_ok() {
            restored_count += 1;
        }
    }
    Ok(restored_count)
}

pub fn purge_quarantine_batch(batch_id: &str, cache: &AppCache) -> Result<usize, String> {
    let batches = cache
        .list_quarantine_batches()
        .map_err(|e| e.to_string())?;
    let batch = batches
        .into_iter()
        .find(|b| b.batch_id == batch_id)
        .ok_or_else(|| "Quarantine batch not found".to_string())?;

    let mut purged = 0usize;
    for item in batch.items {
        if !item.restored {
            let p = Path::new(&item.quarantined_path);
            if p.is_file() {
                let _ = fs::remove_file(p);
            }
            purged += 1;
        }
        let _ = cache.delete_quarantine_item_record(&item.id);
    }
    let batch_dir = cache.default_quarantine_dir.join(batch_id);
    if batch_dir.is_dir() {
        let _ = fs::remove_dir_all(batch_dir);
    }
    Ok(purged)
}
