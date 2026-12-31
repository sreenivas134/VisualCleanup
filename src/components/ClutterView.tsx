import { useMemo, useState } from "react";
import {
  Flame,
  Smartphone,
  EyeOff,
  HardDrive,
  Trash2,
  ShieldCheck,
  FolderSearch,
  Film,
  FileText,
  CheckCircle2,
} from "lucide-react";
import { api } from "../lib/api";
import {
  buildThumbUrl,
  formatBytes,
  formatDuration,
  formatResolution,
} from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import type { ClutterItem, ClutterKind } from "../types";
import { FilenameText } from "./FilenameText";

function ClutterCard({
  item,
  marked,
  onToggle,
}: {
  item: ClutterItem;
  marked: boolean;
  onToggle: () => void;
}) {
  const [thumbFailed, setThumbFailed] = useState(false);
  const isMedia = item.category === "image" || item.category === "video";
  const thumb = isMedia
    ? buildThumbUrl({
        ...item,
        root: "",
        role: "original",
        isRecommendedKeep: false,
        keepReasons: [],
        qualityScore: 0,
        similarityPct: 100,
        compression: null,
        livePhotoPairPath: null,
        isSharpest: false,
      })
    : null;

  return (
    <div
      className="rounded-xl border p-2.5 flex flex-col gap-2 transition-all"
      style={{
        background: "var(--bg-surface)",
        borderColor: marked ? "var(--delete-border)" : "var(--border-subtle)",
      }}
    >
      <div
        className="relative h-36 rounded-lg overflow-hidden flex items-center justify-center"
        style={{ background: "var(--bg-elevated)" }}
      >
        {thumb && !thumbFailed ? (
          <img
            src={thumb}
            alt={item.fileName}
            loading="lazy"
            onError={() => setThumbFailed(true)}
            className={`w-full h-full object-cover transition-opacity ${marked ? "opacity-55 grayscale-[30%]" : ""}`}
          />
        ) : item.category === "video" ? (
          <Film className="w-9 h-9" style={{ color: "var(--text-muted)" }} />
        ) : (
          <FileText className="w-9 h-9" style={{ color: "var(--text-muted)" }} />
        )}

        <span
          className="absolute top-2 left-2 px-2 py-0.5 rounded-md text-[10px] font-semibold backdrop-blur-md"
          style={{ background: "rgba(15, 23, 42, 0.78)", color: "#e2e8f0" }}
        >
          {item.reason}
        </span>

        <button
          type="button"
          disabled={item.isProtected}
          onClick={onToggle}
          className="absolute top-2 right-2 px-2 py-1 rounded-md text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer disabled:cursor-not-allowed"
          style={
            item.isProtected
              ? { background: "var(--keep-fg)", color: "#fff" }
              : marked
                ? { background: "var(--delete-fg)", color: "#fff" }
                : { background: "rgba(15, 23, 42, 0.75)", color: "#fff" }
          }
        >
          {item.isProtected ? (
            <>
              <ShieldCheck className="w-3 h-3" />
              LOCKED
            </>
          ) : marked ? (
            <>
              <Trash2 className="w-3 h-3" />
              DEL
            </>
          ) : (
            "KEEP"
          )}
        </button>

        {item.category === "video" && item.meta.durationSec != null && (
          <span className="absolute bottom-2 right-2 px-1.5 py-0.5 rounded bg-black/75 text-white text-[10px] tabular-nums">
            {formatDuration(item.meta.durationSec)}
          </span>
        )}
      </div>

      <div className="space-y-1 min-w-0 text-xs">
        <div className="font-medium">
          <FilenameText name={item.fileName} />
        </div>
        <div className="flex items-center justify-between text-[11px] tabular-nums" style={{ color: "var(--text-secondary)" }}>
          <span>
            {item.meta.width && item.meta.height
              ? formatResolution(item.meta.width, item.meta.height)
              : item.meta.formatLabel}
            {" · "}
            <strong>{formatBytes(item.size)}</strong>
          </span>
          <button
            type="button"
            onClick={() => api.revealInFileManager(item.path)}
            className="p-1 rounded hover:opacity-75 cursor-pointer"
            title="Reveal in Finder / Explorer"
            aria-label="Reveal in file manager"
          >
            <FolderSearch className="w-3.5 h-3.5" />
          </button>
        </div>
        <div className="text-[10px] truncate" style={{ color: "var(--text-muted)" }} title={item.relPath}>
          {item.parentRel || "(Root)"}
        </div>
      </div>
    </div>
  );
}

export function ClutterView() {
  const {
    result,
    markedClutterIds,
    toggleClutterMarked,
    markClutterBatch,
  } = useAppStore();

  const [tab, setTab] = useState<ClutterKind>("screenshot");
  const [blurMax, setBlurMax] = useState(45);

  const items = result?.clutterItems ?? [];

  const counts = useMemo(
    () => ({
      screenshot: items.filter((i) => i.clutterKind === "screenshot").length,
      blurryPhoto: items.filter((i) => i.clutterKind === "blurryPhoto").length,
      spaceHog: items.filter((i) => i.clutterKind === "spaceHog").length,
    }),
    [items]
  );

  const visible = useMemo(() => {
    return items.filter((i) => {
      if (i.clutterKind !== tab) return false;
      if (tab === "blurryPhoto" && i.meta.sharpnessScore != null) {
        return i.meta.sharpnessScore <= blurMax;
      }
      return true;
    });
  }, [items, tab, blurMax]);

  const totalVisibleBytes = visible.reduce((sum, i) => sum + i.size, 0);

  return (
    <div className="flex-1 flex flex-col min-w-0 min-h-0">
      <div
        className="px-5 py-3 border-b flex flex-wrap items-center justify-between gap-3 shrink-0"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
      >
        <div className="flex items-center gap-2">
          <Flame className="w-4 h-4" style={{ color: "var(--brand-orbit)" }} />
          <h2 className="text-sm font-semibold">Smart Mobile Clutter</h2>
          <div
            className="inline-flex rounded-lg p-0.5 border ml-2"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            {(
              [
                { id: "screenshot" as ClutterKind, label: "Screenshots", icon: Smartphone },
                { id: "blurryPhoto" as ClutterKind, label: "Blurry Photos", icon: EyeOff },
                { id: "spaceHog" as ClutterKind, label: "Space Hogs", icon: HardDrive },
              ] as const
            ).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => setTab(t.id)}
                className="px-2.5 py-1 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer"
                style={
                  tab === t.id
                    ? { background: "var(--bg-surface)", color: "var(--text-primary)" }
                    : { color: "var(--text-secondary)" }
                }
              >
                <t.icon className="w-3.5 h-3.5" />
                {t.label}
                <span className="tabular-nums opacity-70">({counts[t.id]})</span>
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2.5">
          {tab === "blurryPhoto" && (
            <label className="inline-flex items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              <span>Max Sharpness:</span>
              <input
                type="range"
                min={5}
                max={45}
                value={blurMax}
                onChange={(e) => setBlurMax(Number(e.target.value))}
                className="w-24 accent-violet-500"
              />
              <span className="tabular-nums font-semibold w-7">{blurMax}</span>
            </label>
          )}
          <span className="text-xs tabular-nums" style={{ color: "var(--text-muted)" }}>
            {visible.length} items · {formatBytes(totalVisibleBytes)}
          </span>
          {visible.length > 0 && (
            <>
              <button
                type="button"
                onClick={() => markClutterBatch(visible.map((v) => v.id), true)}
                className="px-2.5 py-1 rounded-lg text-xs font-medium border cursor-pointer"
                style={{ borderColor: "var(--border-strong)", background: "var(--bg-subtle)" }}
              >
                Mark All
              </button>
              <button
                type="button"
                onClick={() => markClutterBatch(visible.map((v) => v.id), false)}
                className="px-2.5 py-1 rounded-lg text-xs border cursor-pointer"
                style={{ borderColor: "var(--border-subtle)", color: "var(--text-secondary)" }}
              >
                Unmark
              </button>
            </>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-5 pb-24">
        {visible.length === 0 ? (
          <div className="h-full flex items-center justify-center text-center">
            <div>
              <CheckCircle2 className="w-10 h-10 mx-auto mb-2" style={{ color: "var(--keep-fg)" }} />
              <div className="text-sm font-medium">No clutter detected in this category</div>
              <p className="text-xs mt-1" style={{ color: "var(--text-secondary)" }}>
                Try another tab or adjust the sharpness slider.
              </p>
            </div>
          </div>
        ) : (
          <div className="grid grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5 gap-3">
            {visible.map((item) => (
              <ClutterCard
                key={item.id}
                item={item}
                marked={!!markedClutterIds[item.id]}
                onToggle={() => toggleClutterMarked(item.id)}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
