import type { DuplicateItem } from "../types";

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  const exp = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1);
  const val = bytes / Math.pow(1024, exp);
  const decimals = exp === 0 ? 0 : val >= 100 ? 0 : val >= 10 ? 1 : 2;
  return `${val.toFixed(decimals)} ${units[exp]}`;
}

export function formatDuration(seconds: number | null): string {
  if (seconds == null || !Number.isFinite(seconds)) return "";
  const total = Math.max(0, Math.round(seconds));
  const hrs = Math.floor(total / 3600);
  const mins = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hrs > 0) {
    return `${hrs}:${String(mins).padStart(2, "0")}:${String(secs).padStart(2, "0")}`;
  }
  return `${mins}:${String(secs).padStart(2, "0")}`;
}

export function formatEta(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds)) return "Estimating…";
  if (seconds <= 1) return "< 1s left";
  if (seconds < 60) return `~${Math.round(seconds)}s left`;
  const mins = Math.floor(seconds / 60);
  const remSecs = Math.round(seconds % 60);
  if (mins < 60) return `~${mins}m ${remSecs}s left`;
  const hrs = Math.floor(mins / 60);
  const remMins = mins % 60;
  return `~${hrs}h ${remMins}m left`;
}

export function formatBitrate(bps: number | null): string {
  if (!bps || bps <= 0) return "—";
  const mbps = bps / 1_000_000;
  if (mbps >= 1) return `${mbps.toFixed(1)} Mbps`;
  return `${Math.round(bps / 1000)} kbps`;
}

export function formatResolution(w: number | null, h: number | null): string {
  if (!w || !h) return "—";
  return `${w}×${h}`;
}

export function formatDate(ms: number): string {
  if (!ms) return "—";
  try {
    return new Intl.DateTimeFormat(undefined, {
      year: "numeric",
      month: "short",
      day: "numeric",
    }).format(new Date(ms));
  } catch {
    return "—";
  }
}

export function formatRelativeIso(iso: string): string {
  try {
    return new Intl.DateTimeFormat(undefined, {
      month: "short",
      day: "numeric",
      hour: "numeric",
      minute: "2-digit",
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

export function splitFileName(fileName: string): { stem: string; ext: string } {
  const dot = fileName.lastIndexOf(".");
  if (dot <= 0 || dot === fileName.length - 1) {
    return { stem: fileName, ext: "" };
  }
  return {
    stem: fileName.slice(0, dot),
    ext: fileName.slice(dot),
  };
}

export function shortFolderName(path: string): string {
  const normalized = path.replace(/\\/g, "/").replace(/\/+$/, "");
  const parts = normalized.split("/");
  return parts[parts.length - 1] || normalized;
}

function mediaProtocolOrigin(): string {
  // Tauri v2 maps custom URI schemes to `http://<scheme>.localhost` on Windows (WebView2)
  // and Android, while macOS & Linux (WebKit) use `<scheme>://localhost`.
  const isWindows =
    typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  return isWindows ? "http://vcmedia.localhost" : "vcmedia://localhost";
}

/** Custom Tauri vcmedia:// protocol URL for cached JPEG thumbnails */
export function buildThumbUrl(item: DuplicateItem): string {
  const parts = [
    `path=${encodeURIComponent(item.path)}`,
    `video=${item.category === "video" ? "1" : "0"}`,
    `orient=${encodeURIComponent(String(item.meta.orientation || 1))}`,
  ];
  if (item.meta.durationSec != null) {
    parts.push(`dur=${encodeURIComponent(String(item.meta.durationSec))}`);
  }
  return `${mediaProtocolOrigin()}/thumb?${parts.join("&")}`;
}

/** Custom Tauri vcmedia:// protocol URL for full-res images & HTTP-Range videos */
export function buildMediaUrl(path: string): string {
  return `${mediaProtocolOrigin()}/file?path=${encodeURIComponent(path)}`;
}
