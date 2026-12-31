use crate::models::{
    CompressionDetails, DuplicateGroup, DuplicateItem, ItemRole, MatchKind, MediaCategory,
    ScannedFile, SmartRule,
};

/// Compute a transparent quality score so Protected Masters & highest-fidelity Originals always rank first.
pub fn score_file(file: &ScannedFile, preferred_folders: &[String]) -> (f64, Vec<String>) {
    let mut score = 0.0f64;
    let mut reasons = Vec::new();

    // 0. Protected Master folder strictly takes precedence
    if file.is_protected {
        score += 500.0;
        reasons.push("Protected Master".to_string());
    }

    // 1. Visual resolution (megapixels)
    if let (Some(w), Some(h)) = (file.meta.width, file.meta.height) {
        let mp = (w as f64 * h as f64) / 1_000_000.0;
        score += (mp.min(100.0)) * 12.0;
        if mp >= 8.0 {
            reasons.push(format!("{mp:.1} MP"));
        } else if h >= 2160 {
            reasons.push("4K".to_string());
        } else if h >= 1080 {
            reasons.push("1080p".to_string());
        }
    }

    // 1b. Optical sharpness (Variance of Laplacian — decisive tie-breaker for burst shots)
    if let Some(sharp) = file.meta.sharpness_score {
        if sharp > 0.0 {
            score += (sharp + 1.0).log2() * 6.0;
        }
    }

    // 2. Video bitrate & fps
    if file.category == MediaCategory::Video {
        if let Some(bps) = file.meta.bitrate_bps {
            let mbps = bps as f64 / 1_000_000.0;
            score += mbps.min(100.0) * 8.0;
            if mbps >= 8.0 {
                reasons.push(format!("{mbps:.1} Mbps"));
            }
        }
        if let Some(fps) = file.meta.fps {
            score += fps.min(120.0) * 0.5;
        }
    }

    // 3. File size (log-scaled tiebreaker within same resolution)
    if file.size > 0 {
        score += (file.size as f64).log2() * 3.0;
    }

    // 4. EXIF / Metadata preservation (strong original camera signal)
    if file.meta.has_exif {
        score += 45.0;
        reasons.push("Original EXIF".to_string());
    }
    if file.meta.has_gps {
        score += 10.0;
    }

    // 5. Format fidelity
    let ext = file.extension.as_str();
    let fmt_bonus = match ext {
        "dng" | "cr2" | "cr3" | "nef" | "arw" => 40.0,
        "png" | "tiff" | "tif" => 26.0,
        "heic" | "heif" | "mov" => 22.0,
        "webp" | "mp4" => 14.0,
        "jpg" | "jpeg" => 10.0,
        _ => 5.0,
    };
    score += fmt_bonus;

    // 6. Folder & filename heuristics (crucial for mobile backups!)
    let lower_path = file.rel_path.to_lowercase();
    let lower_name = file.file_name.to_lowercase();

    for pref in preferred_folders {
        if !pref.is_empty() && lower_path.contains(&pref.to_lowercase()) {
            score += 90.0;
            reasons.push("Preferred folder".to_string());
            break;
        }
    }

    if lower_path.contains("dcim")
        || lower_path.contains("camera roll")
        || lower_path.contains("/camera/")
    {
        score += 28.0;
        reasons.push("Camera folder".to_string());
    }

    // Penalties for messaging/share/duplicate-named copies
    if lower_path.contains("whatsapp")
        || lower_path.contains("telegram")
        || lower_path.contains("messenger")
    {
        score -= 35.0;
    }
    if lower_path.contains("/sent/") || lower_path.contains("\\sent\\") {
        score -= 25.0;
    }
    if lower_path.contains("download")
        || lower_path.contains("cache")
        || lower_path.contains("temp")
    {
        score -= 15.0;
    }
    if lower_name.contains("-wa")
        || lower_name.contains(" (1)")
        || lower_name.contains(" (2)")
        || lower_name.contains("copy")
    {
        score -= 18.0;
    }

    score -= (file.rel_path.len() as f64) * 0.05;

    if reasons.is_empty() {
        reasons.push("Best copy".to_string());
    }

    (score, reasons)
}

pub fn pick_best_index_for_rule(items: &[DuplicateItem], rule: SmartRule) -> usize {
    if items.is_empty() {
        return 0;
    }
    // Protected Master items are always preserved if present
    if let Some(p_idx) = items.iter().position(|i| i.is_protected) {
        return p_idx;
    }
    match rule {
        SmartRule::SmartKeep => items
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                a.quality_score
                    .partial_cmp(&b.quality_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|(i, _)| i)
            .unwrap_or(0),
        SmartRule::HighestQuality => items
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                let pa = a.meta.width.unwrap_or(0) as u64 * a.meta.height.unwrap_or(0) as u64;
                let pb = b.meta.width.unwrap_or(0) as u64 * b.meta.height.unwrap_or(0) as u64;
                pa.cmp(&pb).then_with(|| a.size.cmp(&b.size))
            })
            .map(|(i, _)| i)
            .unwrap_or(0),
        SmartRule::Sharpest => items
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| {
                let sa = a.meta.sharpness_score.unwrap_or(0.0);
                let sb = b.meta.sharpness_score.unwrap_or(0.0);
                sa.partial_cmp(&sb)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.size.cmp(&b.size))
            })
            .map(|(i, _)| i)
            .unwrap_or(0),
        SmartRule::Oldest => items
            .iter()
            .enumerate()
            .min_by_key(|(_, a)| a.mtime_ms)
            .map(|(i, _)| i)
            .unwrap_or(0),
        SmartRule::Newest => items
            .iter()
            .enumerate()
            .max_by_key(|(_, a)| a.mtime_ms)
            .map(|(i, _)| i)
            .unwrap_or(0),
        SmartRule::ShortestPath => items
            .iter()
            .enumerate()
            .min_by_key(|(_, a)| a.rel_path.len())
            .map(|(i, _)| i)
            .unwrap_or(0),
    }
}

pub struct GroupMemberInput<'a> {
    pub file: &'a ScannedFile,
    pub similarity_pct: f64,
    pub compression: Option<CompressionDetails>,
}

pub fn assemble_group(
    match_kind: MatchKind,
    members: Vec<GroupMemberInput<'_>>,
    preferred_folders: &[String],
) -> DuplicateGroup {
    let category = members
        .first()
        .map(|m| m.file.category)
        .unwrap_or(MediaCategory::Other);

    let mut scored: Vec<(DuplicateItem, f64)> = members
        .into_iter()
        .map(|m| {
            let (qscore, reasons) = score_file(m.file, preferred_folders);
            let item = DuplicateItem {
                id: m.file.id.clone(),
                path: m.file.path.clone(),
                root: m.file.root.clone(),
                rel_path: m.file.rel_path.clone(),
                parent_rel: m.file.parent_rel.clone(),
                file_name: m.file.file_name.clone(),
                extension: m.file.extension.clone(),
                size: m.file.size,
                mtime_ms: m.file.mtime_ms,
                category: m.file.category,
                meta: m.file.meta.clone(),
                role: ItemRole::ExactCopy,
                is_recommended_keep: false,
                keep_reasons: reasons,
                quality_score: qscore,
                similarity_pct: m.similarity_pct,
                compression: m.compression,
                live_photo_pair_path: m.file.live_photo_pair_path.clone(),
                sidecar_paths: m.file.sidecar_paths.clone(),
                is_protected: m.file.is_protected,
                is_sharpest: false,
            };
            (item, qscore)
        })
        .collect();

    scored.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.0.size.cmp(&a.0.size))
            .then_with(|| a.0.rel_path.cmp(&b.0.rel_path))
    });

    let mut items: Vec<DuplicateItem> = scored.into_iter().map(|(item, _)| item).collect();
    let total_bytes: u64 = items.iter().map(|i| i.size).sum();

    // Flag the sharpest photo inside multi-photo groups when sharpness differs meaningfully (> 5%)
    if category == MediaCategory::Image && items.len() >= 2 {
        let mut max_sharp = 0.0f64;
        let mut min_sharp = f64::MAX;
        let mut sharpest_idx = None;
        for (idx, it) in items.iter().enumerate() {
            if let Some(s) = it.meta.sharpness_score {
                if s > max_sharp {
                    max_sharp = s;
                    sharpest_idx = Some(idx);
                }
                if s < min_sharp {
                    min_sharp = s;
                }
            }
        }
        if let Some(si) = sharpest_idx {
            if max_sharp > 0.0 && (min_sharp == 0.0 || max_sharp > min_sharp * 1.05) {
                items[si].is_sharpest = true;
                if !items[si].keep_reasons.iter().any(|r| r == "Sharpest") {
                    items[si].keep_reasons.push("Sharpest".to_string());
                }
            }
        }
    }

    for (idx, item) in items.iter_mut().enumerate() {
        if idx == 0 {
            item.is_recommended_keep = true;
            item.role = ItemRole::Original;
            item.compression = None;
            item.similarity_pct = 100.0;
        } else {
            item.is_recommended_keep = item.is_protected;
            item.role = match match_kind {
                MatchKind::Exact => ItemRole::ExactCopy,
                MatchKind::Compressed => {
                    if item.compression.is_some() {
                        ItemRole::CompressedCopy
                    } else {
                        ItemRole::SimilarCopy
                    }
                }
                MatchKind::Similar => ItemRole::SimilarCopy,
            };
        }
    }

    let keep_size = items.first().map(|i| i.size).unwrap_or(0);
    let reclaimable_bytes = total_bytes.saturating_sub(keep_size);
    let avg_similarity_pct = if items.len() > 1 {
        let sum: f64 = items.iter().skip(1).map(|i| i.similarity_pct).sum();
        ((sum / (items.len() - 1) as f64) * 10.0).round() / 10.0
    } else {
        100.0
    };

    DuplicateGroup {
        id: uuid::Uuid::new_v4().to_string(),
        match_kind,
        category,
        items,
        reclaimable_bytes,
        total_bytes,
        avg_similarity_pct,
    }
}
