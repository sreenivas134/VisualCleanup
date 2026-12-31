use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::cache::AppCache;
use crate::models::{
    CleanupItemOutcome, CleanupReport, CleanupRequest, DeleteMode, QuarantineItemRecord,
};
use crate::scanner::path_is_under_protected;

fn move_file_safely(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            fs::remove_file(src)?;
            Ok(())
        }
    }
}

fn verify_unchanged(
    path: &Path,
    expected_size: u64,
    expected_mtime_ms: i64,
) -> Result<u64, String> {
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

/// Replace `target` atomically with a hardlink pointing to `original` on the same filesystem.
fn replace_with_hardlink(target: &Path, original: &Path) -> Result<(), String> {
    if !original.is_file() {
        return Err("Original file not found for hardlinking".to_string());
    }
    let canon_t = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let canon_o = fs::canonicalize(original).unwrap_or_else(|_| original.to_path_buf());
    if canon_t == canon_o {
        return Err("Target and original are the same path".to_string());
    }
    let parent = target
        .parent()
        .ok_or_else(|| "Invalid target parent directory".to_string())?;
    let tmp_link = parent.join(format!(".vc_hl_{}", uuid::Uuid::new_v4()));
    fs::hard_link(original, &tmp_link)
        .map_err(|e| format!("Hardlink failed (files may be on different drives/volumes): {e}"))?;
    if let Err(e) = fs::rename(&tmp_link, target) {
        let _ = fs::remove_file(&tmp_link);
        return Err(format!("Failed to swap hardlink atomically: {e}"));
    }
    Ok(())
}

/// Copy an earlier modified timestamp from `duplicate` onto `original` if duplicate is older.
fn preserve_earlier_mtime(duplicate: &Path, original: &Path) -> bool {
    let Ok(dup_md) = fs::metadata(duplicate) else {
        return false;
    };
    let Ok(orig_md) = fs::metadata(original) else {
        return false;
    };
    let (Ok(dup_t), Ok(orig_t)) = (dup_md.modified(), orig_md.modified()) else {
        return false;
    };
    if dup_t < orig_t {
        if let Ok(file) = fs::OpenOptions::new().write(true).open(original) {
            return file.set_modified(dup_t).is_ok();
        }
    }
    false
}

/// Prune now-empty directories inside `scan_roots` (never removes a root itself).
fn prune_empty_directories(touched_parents: HashSet<PathBuf>, scan_roots: &[String]) -> usize {
    let root_canons: Vec<PathBuf> = scan_roots
        .iter()
        .map(|r| {
            let p = PathBuf::from(r);
            fs::canonicalize(&p).unwrap_or(p)
        })
        .collect();

    let mut removed = 0usize;
    for start_dir in touched_parents {
        let mut current = Some(start_dir);
        while let Some(dir) = current {
            let canon = fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
            // Never delete a scan root or anything outside scan_roots
            if root_canons.iter().any(|r| r == &canon) {
                break;
            }
            if !root_canons.is_empty() && !root_canons.iter().any(|r| canon.starts_with(r)) {
                break;
            }

            let Ok(entries) = fs::read_dir(&dir) else {
                break;
            };
            let mut only_junk = true;
            let mut junk_paths = Vec::new();
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if name == ".ds_store" || name == "thumbs.db" {
                    junk_paths.push(entry.path());
                } else {
                    only_junk = false;
                    break;
                }
            }
            if !only_junk {
                break;
            }
            for jp in junk_paths {
                let _ = fs::remove_file(jp);
            }
            if fs::remove_dir(&dir).is_ok() {
                removed += 1;
                current = dir.parent().map(|p| p.to_path_buf());
            } else {
                break;
            }
        }
    }
    removed
}

pub fn execute_cleanup(req: &CleanupRequest, cache: &AppCache) -> CleanupReport {
    let batch_id = uuid::Uuid::new_v4().to_string();
    let quarantine_base = req
        .quarantine_root
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(|| cache.default_quarantine_dir.clone())
        .join(&batch_id);

    let protected_canon: Vec<PathBuf> = req
        .protected_roots
        .iter()
        .map(|r| {
            let p = PathBuf::from(r);
            fs::canonicalize(&p).unwrap_or(p)
        })
        .collect();

    let mut outcomes = Vec::new();
    let mut quarantine_records = Vec::new();
    let mut succeeded = 0usize;
    let mut failed = 0usize;
    let mut bytes_freed = 0u64;
    let mut timestamps_preserved = 0usize;
    let mut touched_parents: HashSet<PathBuf> = HashSet::new();

    // Expand targets with linked sidecars (Live Photo .MOV, Apple .AAE, Google Takeout .json)
    let mut seen_paths: HashSet<String> = HashSet::new();
    let mut expanded: Vec<(String, u64, i64, Option<String>)> = Vec::new();

    for t in &req.targets {
        if seen_paths.insert(t.path.clone()) {
            expanded.push((
                t.path.clone(),
                t.expected_size,
                t.expected_mtime_ms,
                t.keep_original_path.clone(),
            ));
        }

        if req.include_live_photo_pairs {
            if let Some(ref pair_path) = t.live_photo_pair_path {
                if Path::new(pair_path).is_file() && seen_paths.insert(pair_path.clone()) {
                    let pair_size = fs::metadata(pair_path).map(|m| m.len()).unwrap_or(0);
                    expanded.push((pair_path.clone(), pair_size, 0, None));
                }
            }
        }

        if req.include_sidecars {
            for sc in &t.sidecar_paths {
                // Skip .mov here if live photo pairs were explicitly disabled
                let is_mov = sc.to_lowercase().ends_with(".mov");
                if is_mov && !req.include_live_photo_pairs {
                    continue;
                }
                if Path::new(sc).is_file() && seen_paths.insert(sc.clone()) {
                    let sc_size = fs::metadata(sc).map(|m| m.len()).unwrap_or(0);
                    expanded.push((sc.clone(), sc_size, 0, None));
                }
            }
        }
    }

    for (path_str, expected_size, expected_mtime_ms, keep_original_path) in expanded {
        let path = Path::new(&path_str);

        // Enforce Protected Master folder lock on the Rust backend
        if path_is_under_protected(path, &protected_canon) {
            failed += 1;
            outcomes.push(CleanupItemOutcome {
                path: path_str,
                success: false,
                bytes_freed: 0,
                quarantined_to: None,
                error: Some("Blocked: file resides inside a Protected Master folder".to_string()),
            });
            continue;
        }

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

        // Preserve earliest capture/modified timestamp onto the kept Original before removing copy
        if req.preserve_earliest_timestamp {
            if let Some(ref orig_str) = keep_original_path {
                if preserve_earlier_mtime(path, Path::new(orig_str)) {
                    timestamps_preserved += 1;
                }
            }
        }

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
            DeleteMode::Hardlink => match keep_original_path {
                Some(ref orig_str) => replace_with_hardlink(path, Path::new(orig_str)).map(|_| None),
                None => Err("Hardlink mode requires an Original copy to link against".to_string()),
            },
            DeleteMode::Permanent => fs::remove_file(path)
                .map(|_| None)
                .map_err(|e| format!("Failed to delete permanently: {e}")),
        };

        match result {
            Ok(q_to) => {
                succeeded += 1;
                bytes_freed += actual_size;
                if let Some(parent) = path.parent() {
                    touched_parents.insert(parent.to_path_buf());
                }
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

    let empty_dirs_removed = if req.remove_empty_dirs && req.mode != DeleteMode::Hardlink {
        prune_empty_directories(touched_parents, &req.scan_roots)
    } else {
        0
    };

    CleanupReport {
        batch_id,
        mode: req.mode,
        succeeded,
        failed,
        bytes_freed,
        empty_dirs_removed,
        timestamps_preserved,
        outcomes,
    }
}

pub fn restore_quarantine_item(
    item: &QuarantineItemRecord,
    cache: &AppCache,
) -> Result<String, String> {
    let src = Path::new(&item.quarantined_path);
    if !src.is_file() {
        return Err("Quarantined file is missing on disk".to_string());
    }
    let mut dst = PathBuf::from(&item.original_path);
    if dst.exists() {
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
