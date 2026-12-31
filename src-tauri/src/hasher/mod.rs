use std::collections::HashMap;
use std::f64::consts::PI;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use image::imageops::FilterType;
use image::DynamicImage;

use crate::video::{apply_exif_orientation, decode_with_external_tool};

const PARTIAL_CHUNK: usize = 16 * 1024;

/// Fast 48 KB partial BLAKE3 hash (first 16 KB + middle 16 KB + last 16 KB).
pub fn partial_blake3(path: &Path, file_size: u64) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    hasher.update(&file_size.to_le_bytes());

    if file_size <= (PARTIAL_CHUNK as u64) * 3 {
        let mut buf = Vec::with_capacity(file_size as usize);
        file.read_to_end(&mut buf).ok()?;
        hasher.update(&buf);
        return Some(hasher.finalize().to_hex().to_string());
    }

    let mut buf = vec![0u8; PARTIAL_CHUNK];
    // Head
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);
    // Middle
    let mid = file_size / 2 - (PARTIAL_CHUNK as u64 / 2);
    file.seek(SeekFrom::Start(mid)).ok()?;
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);
    // Tail
    let tail = file_size - PARTIAL_CHUNK as u64;
    file.seek(SeekFrom::Start(tail)).ok()?;
    let n = file.read(&mut buf).ok()?;
    hasher.update(&buf[..n]);

    Some(hasher.finalize().to_hex().to_string())
}

/// Full-file streaming BLAKE3 hash (zero false positives).
pub fn full_blake3(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize().to_hex().to_string())
}

/// Load an image with EXIF orientation applied; falls back to ffmpeg/sips for HEIC/RAW.
pub fn load_oriented_image(path: &Path, orientation: u32) -> Option<DynamicImage> {
    if let Ok(img) = image::open(path) {
        return Some(apply_exif_orientation(img, orientation));
    }
    decode_with_external_tool(path, 1024)
}

/// Compute 64-bit Difference Hash (dHash) on a 9×8 grayscale image.
pub fn compute_dhash(img: &DynamicImage) -> u64 {
    let gray = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut hash: u64 = 0;
    let mut bit = 0;
    for y in 0..8 {
        for x in 0..8 {
            let left = gray.get_pixel(x, y)[0];
            let right = gray.get_pixel(x + 1, y)[0];
            if left > right {
                hash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// Compute 64-bit DCT Perceptual Hash (pHash) on a 32×32 grayscale image.
/// Uses the top-left 8×8 low-frequency DCT block (excluding DC term [0,0]).
pub fn compute_phash(img: &DynamicImage) -> u64 {
    const N: usize = 32;
    let gray = img
        .resize_exact(N as u32, N as u32, FilterType::Lanczos3)
        .to_luma8();

    let mut pixels = [[0.0f64; N]; N];
    for y in 0..N {
        for x in 0..N {
            pixels[y][x] = gray.get_pixel(x as u32, y as u32)[0] as f64;
        }
    }

    // Precompute cosine table for 1D DCT
    let mut cos_tbl = [[0.0f64; N]; 8];
    for u in 0..8 {
        for x in 0..N {
            cos_tbl[u][x] = (((2 * x + 1) as f64) * (u as f64) * PI / (2.0 * N as f64)).cos();
        }
    }

    // Separable 2D DCT: first transform rows into 8 low-frequency cols
    let mut tmp = [[0.0f64; 8]; N];
    for y in 0..N {
        for u in 0..8 {
            let mut sum = 0.0;
            for x in 0..N {
                sum += pixels[y][x] * cos_tbl[u][x];
            }
            tmp[y][u] = sum;
        }
    }

    // Then transform columns into 8×8 low-frequency block
    let mut dct = [0.0f64; 64];
    for v in 0..8 {
        for u in 0..8 {
            let mut sum = 0.0;
            for y in 0..N {
                sum += tmp[y][u] * cos_tbl[v][y];
            }
            dct[v * 8 + u] = sum;
        }
    }

    // Compute median of the 63 AC coefficients (skipping DC at index 0)
    let mut ac: Vec<f64> = dct[1..].to_vec();
    ac.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ac[ac.len() / 2];

    let mut hash: u64 = 0;
    for (idx, &val) in dct.iter().enumerate() {
        if idx == 0 {
            continue;
        }
        if val > median {
            hash |= 1u64 << idx;
        }
    }
    hash
}

#[inline]
pub fn hamming_distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Pure-Rust Variance of Laplacian sharpness metric computed on a normalized
/// grayscale image (max 512px longest edge) so burst shots of identical resolution
/// can be objectively ranked by focus crispness (~2 ms/image).
pub fn compute_sharpness(img: &DynamicImage) -> f64 {
    let w0 = img.width();
    let h0 = img.height();
    if w0 < 4 || h0 < 4 {
        return 0.0;
    }
    let scale = (512.0 / w0.max(h0) as f64).min(1.0);
    let w = ((w0 as f64 * scale).round() as u32).max(4);
    let h = ((h0 as f64 * scale).round() as u32).max(4);

    let gray = img.resize_exact(w, h, FilterType::Triangle).to_luma8();
    let raw = gray.as_raw();
    let stride = w as usize;

    let mut count = 0usize;
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;

    for y in 1..(h as usize - 1) {
        let row_up = (y - 1) * stride;
        let row_mid = y * stride;
        let row_dn = (y + 1) * stride;
        for x in 1..(stride - 1) {
            let center = raw[row_mid + x] as f64;
            let lap = raw[row_up + x] as f64
                + raw[row_dn + x] as f64
                + raw[row_mid + x - 1] as f64
                + raw[row_mid + x + 1] as f64
                - 4.0 * center;
            sum += lap;
            sum_sq += lap * lap;
            count += 1;
        }
    }

    if count == 0 {
        return 0.0;
    }
    let mean = sum / count as f64;
    let variance = (sum_sq / count as f64) - (mean * mean);
    (variance.max(0.0) * 10.0).round() / 10.0
}

/// BK-Tree for sub-linear Hamming distance queries on 64-bit perceptual hashes.
pub struct BkTree {
    root: Option<BkNode>,
}

struct BkNode {
    hash: u64,
    ids: Vec<usize>,
    children: HashMap<u32, BkNode>,
}

impl BkTree {
    pub fn new() -> Self {
        Self { root: None }
    }

    pub fn insert(&mut self, hash: u64, id: usize) {
        match &mut self.root {
            None => {
                self.root = Some(BkNode {
                    hash,
                    ids: vec![id],
                    children: HashMap::new(),
                });
            }
            Some(node) => Self::insert_node(node, hash, id),
        }
    }

    fn insert_node(node: &mut BkNode, hash: u64, id: usize) {
        let d = hamming_distance(node.hash, hash);
        if d == 0 {
            node.ids.push(id);
            return;
        }
        if let Some(child) = node.children.get_mut(&d) {
            Self::insert_node(child, hash, id);
        } else {
            node.children.insert(
                d,
                BkNode {
                    hash,
                    ids: vec![id],
                    children: HashMap::new(),
                },
            );
        }
    }

    pub fn query(&self, hash: u64, max_dist: u32) -> Vec<(usize, u32)> {
        let mut results = Vec::new();
        if let Some(root) = &self.root {
            Self::query_node(root, hash, max_dist, &mut results);
        }
        results
    }

    fn query_node(node: &BkNode, hash: u64, max_dist: u32, out: &mut Vec<(usize, u32)>) {
        let d = hamming_distance(node.hash, hash);
        if d <= max_dist {
            for &id in &node.ids {
                out.push((id, d));
            }
        }
        let low = d.saturating_sub(max_dist);
        let high = d.saturating_add(max_dist);
        for (&edge_d, child) in &node.children {
            if edge_d >= low && edge_d <= high {
                Self::query_node(child, hash, max_dist, out);
            }
        }
    }
}
