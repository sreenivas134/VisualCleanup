use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::UNIX_EPOCH;

use percent_encoding::percent_decode_str;
use tauri::http::{header, Method, Request, Response, StatusCode};

use crate::cache::AppCache;
use crate::video::{decode_with_external_tool, generate_thumbnail};

pub fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            // Decode '+' as space before percent-decoding so both URLSearchParams ('+')
            // and encodeURIComponent ('%20', with literal '+' as '%2B') work accurately.
            let k_norm = k.replace('+', " ");
            let v_norm = v.replace('+', " ");
            let key = percent_decode_str(&k_norm).decode_utf8_lossy().to_string();
            let val = percent_decode_str(&v_norm).decode_utf8_lossy().to_string();
            map.insert(key, val);
        }
    }
    map
}

fn mime_for_ext(ext: &str) -> &'static str {
    match ext.to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "3gp" => "video/3gpp",
        _ => "application/octet-stream",
    }
}

fn build_error(status: StatusCode, msg: &str) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(msg.as_bytes().to_vec())
        .unwrap()
}

/// Handles `vcmedia://localhost/thumb?...` and `vcmedia://localhost/file?...`
/// with full HTTP Range (`206 Partial Content`) support for smooth video scrubbing.
pub fn handle_vcmedia_request(
    req: Request<Vec<u8>>,
    cache: &AppCache,
) -> Response<Vec<u8>> {
    if req.method() == Method::OPTIONS {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, HEAD, OPTIONS")
            .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "Range, Content-Type")
            .header(
                header::ACCESS_CONTROL_EXPOSE_HEADERS,
                "Content-Range, Accept-Ranges, Content-Length",
            )
            .body(Vec::new())
            .unwrap();
    }

    let uri = req.uri();
    let route = uri.path();
    let query = parse_query(uri.query().unwrap_or(""));
    let Some(path_str) = query.get("path") else {
        return build_error(StatusCode::BAD_REQUEST, "Missing path parameter");
    };

    let path = Path::new(path_str);
    let Ok(md) = std::fs::metadata(path) else {
        return build_error(StatusCode::NOT_FOUND, "File not found");
    };
    if !md.is_file() {
        return build_error(StatusCode::FORBIDDEN, "Not a regular file");
    }

    let size = md.len();
    let mtime_ms = md
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);

    if route == "/thumb" {
        let is_video = query.get("video").map(|v| v == "1").unwrap_or(false);
        let orient: u32 = query
            .get("orient")
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let duration: Option<f64> = query.get("dur").and_then(|v| v.parse().ok());

        let thumb_path = cache.thumb_cache_path(path, size, mtime_ms);
        if generate_thumbnail(path, &thumb_path, is_video, duration, orient) {
            if let Ok(bytes) = std::fs::read(&thumb_path) {
                return Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/jpeg")
                    .header(header::CACHE_CONTROL, "public, max-age=31536000")
                    .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                    .body(bytes)
                    .unwrap();
            }
        }
        return build_error(StatusCode::NOT_FOUND, "Thumbnail unavailable");
    }

    // Full file preview / streaming (with HEIC/RAW auto-conversion for browser compatibility)
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();

    if matches!(ext.as_str(), "heic" | "heif" | "dng" | "cr2" | "cr3" | "nef" | "arw" | "tif" | "tiff") {
        let preview_path = cache.thumbs_dir.join(format!(
            "full_{}.jpg",
            &blake3::hash(format!("{path_str}:{size}:{mtime_ms}").as_bytes()).to_hex()[..24]
        ));
        if !preview_path.is_file() {
            if let Some(img) = decode_with_external_tool(path, 2048) {
                let _ = img.to_rgb8().save(&preview_path);
            }
        }
        if let Ok(bytes) = std::fs::read(&preview_path) {
            return Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, "image/jpeg")
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .body(bytes)
                .unwrap();
        }
    }

    let mime = mime_for_ext(&ext);

    if req.method() == Method::HEAD {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, size.to_string())
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(
                header::ACCESS_CONTROL_EXPOSE_HEADERS,
                "Content-Range, Accept-Ranges, Content-Length",
            )
            .body(Vec::new())
            .unwrap();
    }

    // Check for HTTP Range header (essential for HTML5 video seeking)
    if let Some(range_hdr) = req.headers().get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some(spec) = range_hdr.strip_prefix("bytes=") {
            let (start_str, end_str) = spec.split_once('-').unwrap_or((spec, ""));
            let start: u64 = start_str.parse().unwrap_or(0);
            // Cap each chunk to 4 MB so seeking large 4K videos stays ultra responsive
            let max_chunk = 4 * 1024 * 1024u64;
            let requested_end: u64 = if end_str.is_empty() {
                (start + max_chunk - 1).min(size.saturating_sub(1))
            } else {
                end_str
                    .parse::<u64>()
                    .unwrap_or_else(|_| size.saturating_sub(1))
                    .min(size.saturating_sub(1))
            };

            if start < size && requested_end >= start {
                let len = (requested_end - start + 1) as usize;
                if let Ok(mut file) = File::open(path) {
                    if file.seek(SeekFrom::Start(start)).is_ok() {
                        let mut buf = vec![0u8; len];
                        if file.read_exact(&mut buf).is_ok() {
                            return Response::builder()
                                .status(StatusCode::PARTIAL_CONTENT)
                                .header(header::CONTENT_TYPE, mime)
                                .header(header::ACCEPT_RANGES, "bytes")
                                .header(header::CONTENT_LENGTH, len.to_string())
                                .header(
                                    header::CONTENT_RANGE,
                                    format!("bytes {start}-{requested_end}/{size}"),
                                )
                                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                                .header(
                                    header::ACCESS_CONTROL_EXPOSE_HEADERS,
                                    "Content-Range, Accept-Ranges, Content-Length",
                                )
                                .body(buf)
                                .unwrap();
                        }
                    }
                }
            }
        }
    }

    // Standard full-file response
    match std::fs::read(path) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::CONTENT_LENGTH, bytes.len().to_string())
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
            .header(
                header::ACCESS_CONTROL_EXPOSE_HEADERS,
                "Content-Range, Accept-Ranges, Content-Length",
            )
            .body(bytes)
            .unwrap(),
        Err(e) => build_error(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()),
    }
}
