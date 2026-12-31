pub mod cache;
pub mod cleaner;
pub mod compression;
pub mod engine;
pub mod hasher;
pub mod media_protocol;
pub mod models;
pub mod power;
pub mod ranker;
pub mod scanner;
pub mod video;

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use tauri::{Emitter, Manager, State};

use crate::cache::AppCache;
use crate::models::{
    CacheStats, CleanupReport, CleanupRequest, DuplicateGroup, EnvironmentInfo, QuarantineBatch,
    SavedSessionSummary, ScanConfig, ScanResult, SmartRule,
};
use crate::ranker::pick_best_index_for_rule;
use crate::video::{is_ffmpeg_available, is_ffprobe_available};

pub struct AppState {
    pub cache: Arc<AppCache>,
    pub cancel_flag: Arc<AtomicBool>,
}

#[tauri::command]
fn get_environment_info(state: State<'_, AppState>) -> EnvironmentInfo {
    EnvironmentInfo {
        ffmpeg_available: is_ffmpeg_available(),
        ffprobe_available: is_ffprobe_available(),
        platform: std::env::consts::OS.to_string(),
        cache_dir: state.cache.base_dir.to_string_lossy().to_string(),
    }
}

#[tauri::command]
async fn start_scan(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    config: ScanConfig,
) -> Result<ScanResult, String> {
    if config.roots.is_empty() {
        return Err("Select at least one folder to scan".to_string());
    }

    let cancel_flag = state.cancel_flag.clone();
    cancel_flag.store(false, Ordering::Relaxed);
    let cache = state.cache.clone();
    let scan_id = uuid::Uuid::new_v4().to_string();

    let result = tokio::task::spawn_blocking(move || {
        engine::run_full_scan(scan_id, &config, &cache, &cancel_flag, |progress| {
            let _ = app.emit("scan-progress", &progress);
        })
    })
    .await
    .map_err(|e| format!("Scan task failed: {e}"))?;

    Ok(result)
}

#[tauri::command]
fn cancel_scan(state: State<'_, AppState>) {
    state.cancel_flag.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn list_saved_sessions(state: State<'_, AppState>) -> Result<Vec<SavedSessionSummary>, String> {
    state.cache.list_sessions().map_err(|e| e.to_string())
}

#[tauri::command]
fn load_saved_session(
    state: State<'_, AppState>,
    scan_id: String,
) -> Result<Option<ScanResult>, String> {
    state
        .cache
        .load_session(&scan_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_saved_session(
    state: State<'_, AppState>,
    result: ScanResult,
) -> Result<ScanResult, String> {
    state
        .cache
        .update_and_reconcile_session(result)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_saved_session(
    state: State<'_, AppState>,
    scan_id: String,
) -> Result<(), String> {
    state
        .cache
        .delete_session(&scan_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_all_sessions(state: State<'_, AppState>) -> Result<usize, String> {
    state.cache.clear_all_sessions().map_err(|e| e.to_string())
}

#[tauri::command]
fn prune_sessions_policy(
    state: State<'_, AppState>,
    max_count: usize,
    max_age_days: Option<i64>,
) -> Result<usize, String> {
    state
        .cache
        .prune_sessions_policy(max_count, max_age_days)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_cache_stats(state: State<'_, AppState>) -> Result<CacheStats, String> {
    state.cache.get_cache_stats().map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_cache(state: State<'_, AppState>) -> Result<(), String> {
    state
        .cache
        .clear_fingerprint_and_thumb_cache()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn compute_smart_selection(
    groups: Vec<DuplicateGroup>,
    rule: SmartRule,
) -> Vec<(String, String)> {
    groups
        .iter()
        .filter_map(|g| {
            if g.items.is_empty() {
                return None;
            }
            let best_idx = pick_best_index_for_rule(&g.items, rule);
            Some((g.id.clone(), g.items[best_idx].id.clone()))
        })
        .collect()
}

#[tauri::command]
async fn execute_cleanup(
    state: State<'_, AppState>,
    request: CleanupRequest,
) -> Result<CleanupReport, String> {
    let cache = state.cache.clone();
    tokio::task::spawn_blocking(move || {
        let _awake = power::AwakeGuard::acquire("Cleaning duplicate media files");
        cleaner::execute_cleanup(&request, &cache)
    })
    .await
    .map_err(|e| format!("Cleanup task failed: {e}"))
}

#[tauri::command]
fn list_quarantine_batches(state: State<'_, AppState>) -> Result<Vec<QuarantineBatch>, String> {
    state
        .cache
        .list_quarantine_batches()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn restore_quarantine_batch(
    state: State<'_, AppState>,
    batch_id: String,
) -> Result<usize, String> {
    cleaner::restore_quarantine_batch(&batch_id, &state.cache)
}

#[tauri::command]
fn restore_quarantine_item(
    state: State<'_, AppState>,
    batch_id: String,
    item_id: String,
) -> Result<String, String> {
    let batches = state
        .cache
        .list_quarantine_batches()
        .map_err(|e| e.to_string())?;
    let item = batches
        .into_iter()
        .find(|b| b.batch_id == batch_id)
        .and_then(|b| b.items.into_iter().find(|i| i.id == item_id))
        .ok_or_else(|| "Quarantine item not found".to_string())?;
    cleaner::restore_quarantine_item(&item, &state.cache)
}

#[tauri::command]
fn purge_quarantine_batch(
    state: State<'_, AppState>,
    batch_id: String,
) -> Result<usize, String> {
    cleaner::purge_quarantine_batch(&batch_id, &state.cache)
}

#[tauri::command]
fn reveal_in_file_manager(path: String) -> Result<(), String> {
    let p = Path::new(&path);
    if !p.exists() {
        return Err("File does not exist on disk".to_string());
    }

    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .args(["/select,", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "linux")]
    {
        let parent = p
            .parent()
            .map(|d| d.to_string_lossy().to_string())
            .unwrap_or(path);
        Command::new("xdg-open")
            .arg(&parent)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[tauri::command]
fn save_text_file(path: String, contents: String) -> Result<(), String> {
    std::fs::write(&path, contents).map_err(|e| format!("Failed to write file: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let cache = Arc::new(AppCache::open_default().expect("Failed to open VisualCleanup cache"));
    let protocol_cache = cache.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .register_asynchronous_uri_scheme_protocol("vcmedia", move |_ctx, req, responder| {
            let cache_clone = protocol_cache.clone();
            tauri::async_runtime::spawn_blocking(move || {
                let response = media_protocol::handle_vcmedia_request(req, &cache_clone);
                responder.respond(response);
            });
        })
        .setup(move |app| {
            app.manage(AppState {
                cache: cache.clone(),
                cancel_flag: Arc::new(AtomicBool::new(false)),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_environment_info,
            start_scan,
            cancel_scan,
            list_saved_sessions,
            load_saved_session,
            update_saved_session,
            delete_saved_session,
            clear_all_sessions,
            prune_sessions_policy,
            get_cache_stats,
            clear_cache,
            compute_smart_selection,
            execute_cleanup,
            list_quarantine_batches,
            restore_quarantine_batch,
            restore_quarantine_item,
            purge_quarantine_batch,
            reveal_in_file_manager,
            save_text_file,
        ])
        .run(tauri::generate_context!())
        .expect("error while running VisualCleanup");
}
