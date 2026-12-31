use anyhow::Result;
use chrono::Utc;
use rusqlite::{params, Connection};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::models::{
    CacheStats, FolderWaste, ItemRole, MatchKind, MediaCategory, MediaMetadata, QuarantineBatch,
    QuarantineItemRecord, SavedSessionSummary, ScanResult,
};

#[derive(Debug, Clone)]
pub struct CachedFingerprint {
    pub full_hash: Option<String>,
    pub phash: Option<u64>,
    pub dhash: Option<u64>,
    pub video_keyframes: Vec<u64>,
    pub meta: MediaMetadata,
}

pub struct AppCache {
    conn: Mutex<Connection>,
    pub base_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub default_quarantine_dir: PathBuf,
}

impl AppCache {
    pub fn open_default() -> Result<Self> {
        let base_dir = dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("VisualCleanup");
        Self::open_at(base_dir)
    }

    pub fn open_at(base_dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&base_dir)?;
        let thumbs_dir = base_dir.join("thumbnails");
        let default_quarantine_dir = base_dir.join("quarantine");
        std::fs::create_dir_all(&thumbs_dir)?;
        std::fs::create_dir_all(&default_quarantine_dir)?;

        let db_path = base_dir.join("visualcleanup.db");
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;

        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS file_cache (
                path TEXT PRIMARY KEY,
                size INTEGER NOT NULL,
                mtime_ms INTEGER NOT NULL,
                full_hash TEXT,
                phash INTEGER,
                dhash INTEGER,
                video_keyframes TEXT,
                meta_json TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS scan_sessions (
                scan_id TEXT PRIMARY KEY,
                roots_json TEXT NOT NULL,
                created_at TEXT NOT NULL,
                total_groups INTEGER NOT NULL,
                reclaimable_bytes INTEGER NOT NULL,
                result_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS quarantine_batches (
                batch_id TEXT PRIMARY KEY,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS quarantine_items (
                id TEXT PRIMARY KEY,
                batch_id TEXT NOT NULL,
                original_path TEXT NOT NULL,
                quarantined_path TEXT NOT NULL,
                size INTEGER NOT NULL,
                restored INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(batch_id) REFERENCES quarantine_batches(batch_id)
            );
            ",
        )?;

        Ok(Self {
            conn: Mutex::new(conn),
            base_dir,
            thumbs_dir,
            default_quarantine_dir,
        })
    }

    pub fn get_fingerprint(
        &self,
        path: &str,
        size: u64,
        mtime_ms: i64,
    ) -> Option<CachedFingerprint> {
        let conn = self.conn.lock().ok()?;
        let mut stmt = conn
            .prepare_cached(
                "SELECT full_hash, phash, dhash, video_keyframes, meta_json
                 FROM file_cache
                 WHERE path = ?1 AND size = ?2 AND mtime_ms = ?3",
            )
            .ok()?;

        stmt.query_row(params![path, size as i64, mtime_ms], |row| {
            let full_hash: Option<String> = row.get(0)?;
            let phash: Option<i64> = row.get(1)?;
            let dhash: Option<i64> = row.get(2)?;
            let kf_json: Option<String> = row.get(3)?;
            let meta_json: String = row.get(4)?;
            let meta: MediaMetadata = serde_json::from_str(&meta_json).unwrap_or_default();
            let video_keyframes: Vec<u64> = kf_json
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            Ok(CachedFingerprint {
                full_hash,
                phash: phash.map(|v| v as u64),
                dhash: dhash.map(|v| v as u64),
                video_keyframes,
                meta,
            })
        })
        .ok()
    }

    pub fn put_fingerprint(
        &self,
        path: &str,
        size: u64,
        mtime_ms: i64,
        fp: &CachedFingerprint,
    ) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let meta_json = serde_json::to_string(&fp.meta)?;
        let kf_json = serde_json::to_string(&fp.video_keyframes)?;
        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT INTO file_cache (path, size, mtime_ms, full_hash, phash, dhash, video_keyframes, meta_json, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(path) DO UPDATE SET
               size = excluded.size,
               mtime_ms = excluded.mtime_ms,
               full_hash = COALESCE(excluded.full_hash, file_cache.full_hash),
               phash = COALESCE(excluded.phash, file_cache.phash),
               dhash = COALESCE(excluded.dhash, file_cache.dhash),
               video_keyframes = CASE WHEN excluded.video_keyframes != '[]' THEN excluded.video_keyframes ELSE file_cache.video_keyframes END,
               meta_json = excluded.meta_json,
               updated_at = excluded.updated_at",
            params![
                path,
                size as i64,
                mtime_ms,
                fp.full_hash,
                fp.phash.map(|v| v as i64),
                fp.dhash.map(|v| v as i64),
                kf_json,
                meta_json,
                now
            ],
        )?;
        Ok(())
    }

    pub fn save_session(&self, result: &ScanResult) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let roots_json = serde_json::to_string(&result.roots)?;
        let result_json = serde_json::to_string(result)?;
        conn.execute(
            "INSERT OR REPLACE INTO scan_sessions (scan_id, roots_json, created_at, total_groups, reclaimable_bytes, result_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                result.scan_id,
                roots_json,
                result.created_at,
                result.groups.len() as i64,
                result.stats.total_reclaimable_bytes as i64,
                result_json
            ],
        )?;
        // Keep last 12 sessions so SQLite stays lean
        conn.execute(
            "DELETE FROM scan_sessions WHERE scan_id NOT IN (
                SELECT scan_id FROM scan_sessions ORDER BY created_at DESC LIMIT 12
            )",
            [],
        )?;
        Ok(())
    }

    pub fn list_sessions(&self) -> Result<Vec<SavedSessionSummary>> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut stmt = conn.prepare(
            "SELECT scan_id, roots_json, created_at, total_groups, reclaimable_bytes
             FROM scan_sessions ORDER BY created_at DESC LIMIT 12",
        )?;
        let rows = stmt.query_map([], |row| {
            let roots_json: String = row.get(1)?;
            let roots: Vec<String> = serde_json::from_str(&roots_json).unwrap_or_default();
            Ok(SavedSessionSummary {
                scan_id: row.get(0)?,
                roots,
                created_at: row.get(2)?,
                total_groups: row.get::<_, i64>(3)? as usize,
                reclaimable_bytes: row.get::<_, i64>(4)? as u64,
            })
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn load_session(&self, scan_id: &str) -> Result<Option<ScanResult>> {
        let json_opt = {
            let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            let mut stmt =
                conn.prepare("SELECT result_json FROM scan_sessions WHERE scan_id = ?1")?;
            let res = stmt.query_row(params![scan_id], |row| {
                let json: String = row.get(0)?;
                Ok(json)
            });
            match res {
                Ok(json) => Some(json),
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                Err(e) => return Err(e.into()),
            }
        };

        let Some(json) = json_opt else {
            return Ok(None);
        };

        let mut parsed: ScanResult = serde_json::from_str(&json)?;
        // Prune any files that were deleted (by cleanup or externally) and persist updated stats
        if reconcile_session_with_disk(&mut parsed) {
            let _ = self.save_session(&parsed);
        }
        Ok(Some(parsed))
    }

    pub fn update_and_reconcile_session(&self, mut result: ScanResult) -> Result<ScanResult> {
        reconcile_session_with_disk(&mut result);
        self.save_session(&result)?;
        Ok(result)
    }

    pub fn delete_session(&self, scan_id: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        conn.execute(
            "DELETE FROM scan_sessions WHERE scan_id = ?1",
            params![scan_id],
        )?;
        Ok(())
    }

    pub fn clear_all_sessions(&self) -> Result<usize> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let deleted = conn.execute("DELETE FROM scan_sessions", [])?;
        Ok(deleted)
    }

    pub fn prune_sessions_policy(&self, max_count: usize, max_age_days: Option<i64>) -> Result<usize> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut total = 0usize;
        if let Some(days) = max_age_days {
            if days > 0 {
                let cutoff = (Utc::now() - chrono::Duration::days(days)).to_rfc3339();
                total += conn.execute(
                    "DELETE FROM scan_sessions WHERE created_at < ?1",
                    params![cutoff],
                )?;
            }
        }
        if max_count > 0 {
            total += conn.execute(
                "DELETE FROM scan_sessions WHERE scan_id NOT IN (
                    SELECT scan_id FROM scan_sessions ORDER BY created_at DESC LIMIT ?1
                )",
                params![max_count as i64],
            )?;
        }
        Ok(total)
    }

    pub fn get_cache_stats(&self) -> Result<CacheStats> {
        let db_path = self.base_dir.join("visualcleanup.db");
        let db_bytes = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);

        let mut thumbnails_bytes = 0u64;
        let mut thumbnails_count = 0usize;
        if let Ok(entries) = std::fs::read_dir(&self.thumbs_dir) {
            for entry in entries.flatten() {
                if let Ok(md) = entry.metadata() {
                    if md.is_file() {
                        thumbnails_bytes += md.len();
                        thumbnails_count += 1;
                    }
                }
            }
        }

        let mut quarantine_bytes = 0u64;
        for entry in jwalk::WalkDir::new(&self.default_quarantine_dir)
            .into_iter()
            .flatten()
        {
            if entry.file_type.is_file() {
                if let Ok(md) = entry.metadata() {
                    quarantine_bytes += md.len();
                }
            }
        }

        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let sessions_count: usize = conn
            .query_row("SELECT COUNT(*) FROM scan_sessions", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0) as usize;
        let fingerprints_count: usize = conn
            .query_row("SELECT COUNT(*) FROM file_cache", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap_or(0) as usize;

        Ok(CacheStats {
            db_bytes,
            thumbnails_bytes,
            thumbnails_count,
            quarantine_bytes,
            sessions_count,
            fingerprints_count,
        })
    }

    pub fn clear_fingerprint_and_thumb_cache(&self) -> Result<()> {
        {
            let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
            conn.execute("DELETE FROM file_cache", [])?;
            let _ = conn.execute_batch("VACUUM;");
        }
        if let Ok(entries) = std::fs::read_dir(&self.thumbs_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let _ = std::fs::remove_file(p);
                }
            }
        }
        Ok(())
    }

    pub fn record_quarantine_batch(
        &self,
        batch_id: &str,
        items: &[QuarantineItemRecord],
    ) -> Result<()> {
        let mut conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let tx = conn.transaction()?;
        let now = Utc::now().to_rfc3339();
        tx.execute(
            "INSERT OR IGNORE INTO quarantine_batches (batch_id, created_at) VALUES (?1, ?2)",
            params![batch_id, now],
        )?;
        for item in items {
            tx.execute(
                "INSERT INTO quarantine_items (id, batch_id, original_path, quarantined_path, size, restored)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    item.id,
                    item.batch_id,
                    item.original_path,
                    item.quarantined_path,
                    item.size as i64,
                    if item.restored { 1 } else { 0 }
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn list_quarantine_batches(&self) -> Result<Vec<QuarantineBatch>> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut b_stmt = conn.prepare(
            "SELECT batch_id, created_at FROM quarantine_batches ORDER BY created_at DESC",
        )?;
        let batches: Vec<(String, String)> = b_stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .filter_map(|r| r.ok())
            .collect();

        let mut i_stmt = conn.prepare(
            "SELECT id, batch_id, original_path, quarantined_path, size, restored
             FROM quarantine_items WHERE batch_id = ?1",
        )?;

        let mut out = Vec::new();
        for (batch_id, created_at) in batches {
            let items: Vec<QuarantineItemRecord> = i_stmt
                .query_map(params![&batch_id], |r| {
                    Ok(QuarantineItemRecord {
                        id: r.get(0)?,
                        batch_id: r.get(1)?,
                        original_path: r.get(2)?,
                        quarantined_path: r.get(3)?,
                        size: r.get::<_, i64>(4)? as u64,
                        restored: r.get::<_, i64>(5)? != 0,
                    })
                })?
                .filter_map(|r| r.ok())
                .collect();
            if items.is_empty() {
                continue;
            }
            let active_items = items.iter().filter(|i| !i.restored).count();
            let total_bytes = items.iter().filter(|i| !i.restored).map(|i| i.size).sum();
            out.push(QuarantineBatch {
                batch_id,
                created_at,
                total_items: items.len(),
                active_items,
                total_bytes,
                items,
            });
        }
        Ok(out)
    }

    pub fn mark_quarantine_item_restored(&self, item_id: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        conn.execute(
            "UPDATE quarantine_items SET restored = 1 WHERE id = ?1",
            params![item_id],
        )?;
        Ok(())
    }

    pub fn delete_quarantine_item_record(&self, item_id: &str) -> Result<()> {
        let conn = self.conn.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        conn.execute("DELETE FROM quarantine_items WHERE id = ?1", params![item_id])?;
        Ok(())
    }

    pub fn thumb_cache_path(&self, path: &Path, size: u64, mtime_ms: i64) -> PathBuf {
        let mut hasher = blake3::Hasher::new();
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update(&size.to_le_bytes());
        hasher.update(&mtime_ms.to_le_bytes());
        let key = hasher.finalize().to_hex();
        self.thumbs_dir.join(format!("{}.jpg", &key[..24]))
    }
}

/// Removes any files from a saved ScanResult that no longer exist on disk, drops resolved groups
/// (< 2 remaining copies), and recalculates all stats & folder waste totals.
/// Returns `true` if any item, group, folder, or stat changed.
pub fn reconcile_session_with_disk(result: &mut ScanResult) -> bool {
    let orig_groups = result.groups.len();
    let orig_items: usize = result.groups.iter().map(|g| g.items.len()).sum();
    let orig_clutter = result.clutter_items.len();
    let orig_dup_folders = result.duplicate_folders.len();
    let orig_reclaim = result.stats.total_reclaimable_bytes;

    // 1. Prune missing files from duplicate groups
    let mut updated_groups = Vec::with_capacity(result.groups.len());
    for mut g in std::mem::take(&mut result.groups) {
        g.items.retain(|i| Path::new(&i.path).is_file());
        if g.items.len() < 2 {
            continue;
        }
        if let Some(first) = g.items.first_mut() {
            first.role = ItemRole::Original;
            first.is_recommended_keep = true;
            first.compression = None;
        }
        let total_bytes: u64 = g.items.iter().map(|i| i.size).sum();
        let keep_size = g.items.first().map(|i| i.size).unwrap_or(0);
        g.total_bytes = total_bytes;
        g.reclaimable_bytes = total_bytes.saturating_sub(keep_size);
        updated_groups.push(g);
    }
    result.groups = updated_groups;

    // 2. Prune missing files from Smart Clutter
    result
        .clutter_items
        .retain(|c| Path::new(&c.path).is_file());

    // 3. Prune resolved Duplicate Folders
    for fg in &mut result.duplicate_folders {
        fg.folders
            .retain(|f| f.file_paths.iter().all(|p| Path::new(p).is_file()));
        if fg.folders.len() >= 2 {
            fg.reclaimable_bytes = fg.folder_bytes * (fg.folders.len() as u64 - 1);
        }
    }
    result.duplicate_folders.retain(|fg| fg.folders.len() >= 2);

    // 4. Recompute all ScanStats & Top Wasted Folders
    let mut exact_groups = 0usize;
    let mut compressed_groups = 0usize;
    let mut similar_groups = 0usize;
    let mut exact_reclaim = 0u64;
    let mut comp_reclaim = 0u64;
    let mut sim_reclaim = 0u64;
    let mut img_reclaim = 0u64;
    let mut vid_reclaim = 0u64;
    let mut other_reclaim = 0u64;
    let mut folder_waste_map: std::collections::HashMap<String, (usize, u64)> =
        std::collections::HashMap::new();

    for g in &result.groups {
        match g.match_kind {
            MatchKind::Exact => {
                exact_groups += 1;
                exact_reclaim += g.reclaimable_bytes;
            }
            MatchKind::Compressed => {
                compressed_groups += 1;
                comp_reclaim += g.reclaimable_bytes;
            }
            MatchKind::Similar => {
                similar_groups += 1;
                sim_reclaim += g.reclaimable_bytes;
            }
        }
        match g.category {
            MediaCategory::Image => img_reclaim += g.reclaimable_bytes,
            MediaCategory::Video => vid_reclaim += g.reclaimable_bytes,
            MediaCategory::Other => other_reclaim += g.reclaimable_bytes,
        }
        for item in g.items.iter().skip(1) {
            let folder_key = if item.parent_rel.is_empty() {
                "(Root Folder)".to_string()
            } else {
                item.parent_rel.clone()
            };
            let entry = folder_waste_map.entry(folder_key).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += item.size;
        }
    }

    let mut top_wasted_folders: Vec<FolderWaste> = folder_waste_map
        .into_iter()
        .map(|(folder_path, (duplicate_count, reclaimable_bytes))| FolderWaste {
            folder_path,
            duplicate_count,
            reclaimable_bytes,
        })
        .collect();
    top_wasted_folders.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));
    top_wasted_folders.truncate(20);

    result.top_wasted_folders = top_wasted_folders;
    result.stats.exact_groups = exact_groups;
    result.stats.compressed_groups = compressed_groups;
    result.stats.similar_groups = similar_groups;
    result.stats.exact_reclaimable_bytes = exact_reclaim;
    result.stats.compressed_reclaimable_bytes = comp_reclaim;
    result.stats.similar_reclaimable_bytes = sim_reclaim;
    result.stats.total_reclaimable_bytes = exact_reclaim + comp_reclaim + sim_reclaim;
    result.stats.image_reclaimable_bytes = img_reclaim;
    result.stats.video_reclaimable_bytes = vid_reclaim;
    result.stats.other_reclaimable_bytes = other_reclaim;
    result.stats.duplicate_folder_groups = result.duplicate_folders.len();
    result.stats.clutter_items_count = result.clutter_items.len();

    let new_items: usize = result.groups.iter().map(|g| g.items.len()).sum();
    result.groups.len() != orig_groups
        || new_items != orig_items
        || result.clutter_items.len() != orig_clutter
        || result.duplicate_folders.len() != orig_dup_folders
        || result.stats.total_reclaimable_bytes != orig_reclaim
}
