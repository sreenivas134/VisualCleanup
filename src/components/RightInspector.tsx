import {
  FolderSearch,
  Maximize2,
  CheckCircle2,
  XCircle,
  Lock,
  Trash2,
  Camera,
  MapPin,
  Calendar,
  Film,
} from "lucide-react";
import { api } from "../lib/api";
import {
  buildMediaUrl,
  buildThumbUrl,
  formatBitrate,
  formatBytes,
  formatDate,
  formatDuration,
  formatResolution,
} from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import { FilenameText } from "./FilenameText";

export function RightInspector() {
  const {
    result,
    focusedGroupId,
    focusedItemId,
    markedIds,
    toggleItemMarked,
    openCompare,
  } = useAppStore();

  if (!result || !focusedGroupId) {
    return (
      <aside
        className="w-72 border-l p-5 flex items-center justify-center text-center shrink-0"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
      >
        <p className="text-xs" style={{ color: "var(--text-muted)" }}>
          Select any photo, video, or file card to inspect compression details & metadata.
        </p>
      </aside>
    );
  }

  const group = result.groups.find((g) => g.id === focusedGroupId);
  if (!group) return null;

  const original = group.items[0];
  const item = group.items.find((i) => i.id === focusedItemId) ?? original;
  const isMarked = !!markedIds[item.id];
  const isOriginal = item.id === original.id;
  const itemIdx = group.items.findIndex((i) => i.id === item.id);

  return (
    <aside
      className="w-76 border-l flex flex-col min-h-0 shrink-0"
      style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
    >
      <div
        className="px-4 py-3 border-b flex items-center justify-between"
        style={{ borderColor: "var(--border-subtle)" }}
      >
        <span className="text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
          Inspector
        </span>
        {item.category !== "other" && (
          <button
            type="button"
            onClick={() => openCompare(group.id, itemIdx <= 0 ? 1 : itemIdx)}
            className="inline-flex items-center gap-1 text-xs font-medium cursor-pointer hover:underline"
            style={{ color: "var(--exact-fg)" }}
          >
            <Maximize2 className="w-3 h-3" />
            Compare (Space)
          </button>
        )}
      </div>

      <div className="flex-1 overflow-y-auto p-4 pb-24 space-y-4">
        {/* Preview box */}
        {item.category === "video" ? (
          <video
            key={item.path}
            src={buildMediaUrl(item.path)}
            poster={buildThumbUrl(item)}
            controls
            preload="metadata"
            className="w-full h-44 rounded-xl bg-black object-contain"
          />
        ) : item.category === "image" ? (
          <div
            className="w-full h-44 rounded-xl overflow-hidden flex items-center justify-center border"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            <img
              src={buildThumbUrl(item)}
              alt={item.fileName}
              className="max-w-full max-h-full object-contain"
            />
          </div>
        ) : null}

        {/* Name + Action */}
        <div className="space-y-2">
          <div className="text-sm font-semibold">
            <FilenameText name={item.fileName} />
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => toggleItemMarked(item.id)}
              className="flex-1 py-1.5 px-3 rounded-lg text-xs font-semibold inline-flex items-center justify-center gap-1.5 cursor-pointer border"
              style={
                isMarked
                  ? {
                      background: "var(--delete-bg)",
                      borderColor: "var(--delete-border)",
                      color: "var(--delete-fg)",
                    }
                  : {
                      background: "var(--keep-bg)",
                      borderColor: "var(--keep-border)",
                      color: "var(--keep-fg)",
                    }
              }
            >
              {isMarked ? (
                <>
                  <Trash2 className="w-3.5 h-3.5" />
                  Marked for Delete
                </>
              ) : (
                <>
                  <Lock className="w-3.5 h-3.5" />
                  Keeping This Copy
                </>
              )}
            </button>
            <button
              type="button"
              onClick={() => api.revealInFileManager(item.path)}
              className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
              style={{ borderColor: "var(--border-strong)" }}
              title="Reveal in Finder / File Explorer"
              aria-label="Reveal in file manager"
            >
              <FolderSearch className="w-4 h-4" />
            </button>
          </div>
        </div>

        {/* Compression Diagnostic Banner */}
        {item.compression && (
          <div
            className="rounded-xl p-3 border space-y-1.5 text-xs"
            style={{
              background: "var(--compressed-bg)",
              borderColor: "var(--compressed-border)",
            }}
          >
            <div className="font-semibold" style={{ color: "var(--compressed-fg)" }}>
              {item.compression.summaryLabel}
            </div>
            <div className="grid grid-cols-2 gap-1 text-[11px] tabular-nums">
              <span>SSIM match:</span>
              <span className="font-semibold text-right">
                {(item.compression.ssim * 100).toFixed(1)}%
              </span>
              <span>Size reduction:</span>
              <span className="font-semibold text-right">
                -{item.compression.sizeReductionPct}%
              </span>
              <span>Resolution:</span>
              <span className="font-semibold text-right">
                {item.compression.downscaled ? "Downscaled" : "Same"}
              </span>
              <span>EXIF metadata:</span>
              <span className="font-semibold text-right">
                {item.compression.exifStripped ? "Stripped" : item.meta.hasExif ? "Intact" : "None"}
              </span>
            </div>
          </div>
        )}

        {/* Comparison Diff vs Original */}
        {!isOriginal && (
          <div
            className="rounded-xl p-3 border space-y-2"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
              Original vs. Selected
            </div>
            <div className="space-y-1.5 text-xs tabular-nums">
              <div className="flex justify-between gap-2">
                <span style={{ color: "var(--text-secondary)" }}>Size</span>
                <span>
                  {formatBytes(original.size)} → <strong>{formatBytes(item.size)}</strong>
                </span>
              </div>
              {(original.meta.width || item.meta.width) && (
                <div className="flex justify-between gap-2">
                  <span style={{ color: "var(--text-secondary)" }}>Resolution</span>
                  <span>
                    {formatResolution(original.meta.width, original.meta.height)} →{" "}
                    <strong>{formatResolution(item.meta.width, item.meta.height)}</strong>
                  </span>
                </div>
              )}
              {item.category === "video" && (
                <div className="flex justify-between gap-2">
                  <span style={{ color: "var(--text-secondary)" }}>Bitrate</span>
                  <span>
                    {formatBitrate(original.meta.bitrateBps)} →{" "}
                    <strong>{formatBitrate(item.meta.bitrateBps)}</strong>
                  </span>
                </div>
              )}
              {(original.meta.sharpnessScore != null || item.meta.sharpnessScore != null) && (
                <div className="flex justify-between gap-2">
                  <span style={{ color: "var(--text-secondary)" }}>Sharpness</span>
                  <span>
                    {original.meta.sharpnessScore?.toFixed(0) ?? "—"} →{" "}
                    <strong>{item.meta.sharpnessScore?.toFixed(0) ?? "—"}</strong>
                  </span>
                </div>
              )}
              <div className="flex justify-between gap-2">
                <span style={{ color: "var(--text-secondary)" }}>EXIF</span>
                <span className="inline-flex items-center gap-1.5">
                  {original.meta.hasExif ? (
                    <CheckCircle2 className="w-3.5 h-3.5" style={{ color: "var(--keep-fg)" }} />
                  ) : (
                    <XCircle className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
                  )}
                  →
                  {item.meta.hasExif ? (
                    <CheckCircle2 className="w-3.5 h-3.5" style={{ color: "var(--keep-fg)" }} />
                  ) : (
                    <XCircle className="w-3.5 h-3.5" style={{ color: "var(--delete-fg)" }} />
                  )}
                </span>
              </div>
            </div>
          </div>
        )}

        {/* Full Technical Metadata */}
        <div
          className="rounded-xl p-3 border space-y-2 text-xs"
          style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
        >
          <div className="text-[11px] font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
            File Details
          </div>
          <div className="space-y-1.5 tabular-nums">
            <div className="flex justify-between">
              <span style={{ color: "var(--text-secondary)" }}>Format</span>
              <span className="font-medium">{item.meta.formatLabel}</span>
            </div>
            <div className="flex justify-between">
              <span style={{ color: "var(--text-secondary)" }}>File Size</span>
              <span className="font-medium">{formatBytes(item.size)}</span>
            </div>
            {item.meta.width && item.meta.height && (
              <div className="flex justify-between">
                <span style={{ color: "var(--text-secondary)" }}>Dimensions</span>
                <span className="font-medium">
                  {item.meta.width} × {item.meta.height}
                </span>
              </div>
            )}
            {item.category === "video" && (
              <>
                <div className="flex justify-between">
                  <span style={{ color: "var(--text-secondary)" }}>Duration</span>
                  <span className="font-medium">{formatDuration(item.meta.durationSec)}</span>
                </div>
                <div className="flex justify-between">
                  <span style={{ color: "var(--text-secondary)" }}>Codec / FPS</span>
                  <span className="font-medium inline-flex items-center gap-1">
                    <Film className="w-3 h-3" />
                    {item.meta.videoCodec ?? "—"} {item.meta.fps ? `· ${item.meta.fps} fps` : ""}
                  </span>
                </div>
              </>
            )}
            {item.sidecarPaths && item.sidecarPaths.length > 0 && (
              <div className="flex justify-between">
                <span style={{ color: "var(--text-secondary)" }}>Linked Sidecars</span>
                <span className="font-medium" style={{ color: "var(--brand-orbit)" }}>
                  {item.sidecarPaths.length} (.MOV/.AAE/.json)
                </span>
              </div>
            )}
            <div className="flex justify-between">
              <span style={{ color: "var(--text-secondary)" }}>Modified</span>
              <span className="font-medium">{formatDate(item.mtimeMs)}</span>
            </div>
            {item.meta.dateTaken && (
              <div className="flex justify-between gap-2">
                <span className="inline-flex items-center gap-1" style={{ color: "var(--text-secondary)" }}>
                  <Calendar className="w-3 h-3" />
                  Taken
                </span>
                <span className="font-medium truncate">{item.meta.dateTaken}</span>
              </div>
            )}
            {item.meta.cameraModel && (
              <div className="flex justify-between gap-2">
                <span className="inline-flex items-center gap-1" style={{ color: "var(--text-secondary)" }}>
                  <Camera className="w-3 h-3" />
                  Camera
                </span>
                <span className="font-medium truncate">{item.meta.cameraModel}</span>
              </div>
            )}
            {item.meta.hasGps && (
              <div className="flex justify-between">
                <span className="inline-flex items-center gap-1" style={{ color: "var(--text-secondary)" }}>
                  <MapPin className="w-3 h-3" />
                  GPS Location
                </span>
                <span className="font-medium" style={{ color: "var(--keep-fg)" }}>
                  Embedded
                </span>
              </div>
            )}
          </div>
          <div className="pt-2 border-t" style={{ borderColor: "var(--border-subtle)" }}>
            <div className="text-[10px] uppercase tracking-wider mb-1" style={{ color: "var(--text-muted)" }}>
              Full Path
            </div>
            <div
              className="text-[11px] break-all leading-relaxed font-mono"
              style={{ color: "var(--text-secondary)" }}
            >
              {item.path}
            </div>
          </div>
        </div>
      </div>
    </aside>
  );
}
