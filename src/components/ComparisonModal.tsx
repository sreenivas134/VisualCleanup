import { useEffect, useRef, useState } from "react";
import {
  X,
  ZoomIn,
  ZoomOut,
  RotateCcw,
  Columns2,
  SlidersHorizontal,
  LayoutGrid,
  Lock,
  ShieldCheck,
  Trash2,
  Play,
  Pause,
  Volume2,
  VolumeX,
  ChevronLeft,
  ChevronRight,
  Pin,
  Sparkles,
} from "lucide-react";
import {
  buildMediaUrl,
  buildThumbUrl,
  formatBitrate,
  formatBytes,
  formatDuration,
  formatResolution,
} from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import { FilenameText } from "./FilenameText";

export function ComparisonModal() {
  const {
    result,
    compareGroupId,
    compareOriginalIdx,
    compareCandidateIdx,
    markedIds,
    closeCompare,
    setCompareOriginalIdx,
    setCompareCandidateIdx,
    toggleItemMarked,
  } = useAppStore();

  const dialogRef = useRef<HTMLDialogElement>(null);
  const leftVidRef = useRef<HTMLVideoElement>(null);
  const rightVidRef = useRef<HTMLVideoElement>(null);

  const [viewMode, setViewMode] = useState<"sideBySide" | "curtain" | "survey">("sideBySide");
  const [curtainPct, setCurtainPct] = useState(50);
  const [zoom, setZoom] = useState(1);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [dragging, setDragging] = useState(false);
  const dragOriginRef = useRef({ x: 0, y: 0, panX: 0, panY: 0 });

  const [playing, setPlaying] = useState(false);
  const [muted, setMuted] = useState(true);
  const [videoTime, setVideoTime] = useState(0);
  const [videoDuration, setVideoDuration] = useState(0);

  const group = result?.groups.find((g) => g.id === compareGroupId) ?? null;

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (group && !dialog.open) {
      setZoom(1);
      setPan({ x: 0, y: 0 });
      setViewMode("sideBySide");
      setCurtainPct(50);
      setPlaying(false);
      setVideoTime(0);
      dialog.showModal();
    } else if (!group && dialog.open) {
      dialog.close();
    }
  }, [group]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    const handleClose = () => {
      dialog.returnValue = "";
      closeCompare();
    };
    dialog.addEventListener("close", handleClose);
    return () => dialog.removeEventListener("close", handleClose);
  }, [closeCompare]);

  const itemCount = group?.items.length ?? 0;
  const safeOrigIdx = itemCount > 0 ? Math.min(compareOriginalIdx, itemCount - 1) : 0;
  const safeCandIdx =
    itemCount > 1
      ? compareCandidateIdx === safeOrigIdx
        ? (safeOrigIdx + 1) % itemCount
        : Math.min(compareCandidateIdx, itemCount - 1)
      : 0;

  const cycleCandidate = (dir: 1 | -1) => {
    if (!group || group.items.length < 2) return;
    let next = (safeCandIdx + dir + group.items.length) % group.items.length;
    if (next === safeOrigIdx) {
      next = (next + dir + group.items.length) % group.items.length;
    }
    setCompareCandidateIdx(next);
  };

  useEffect(() => {
    if (!group) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        cycleCandidate(1);
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        cycleCandidate(-1);
      } else if (e.key.toLowerCase() === "w" && group.category === "image") {
        e.preventDefault();
        setViewMode((m) => (m === "curtain" ? "sideBySide" : "curtain"));
      } else if (e.key.toLowerCase() === "g" && group.items.length >= 3) {
        e.preventDefault();
        setViewMode((m) => (m === "survey" ? "sideBySide" : "survey"));
      } else if (e.key.toLowerCase() === "d") {
        const cand = group.items[safeCandIdx];
        if (cand && !cand.isProtected) toggleItemMarked(cand.id);
      } else if (e.key === "+" || e.key === "=") {
        setZoom((z) => Math.min(8, z * 2));
      } else if (e.key === "-") {
        setZoom((z) => {
          const next = Math.max(1, z / 2);
          if (next === 1) setPan({ x: 0, y: 0 });
          return next;
        });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [group, safeOrigIdx, safeCandIdx, toggleItemMarked]);

  const original = group?.items[safeOrigIdx] ?? null;
  const candidate = group?.items[safeCandIdx] ?? original;
  const isVideo = group?.category === "video";

  const handlePointerDown = (e: React.PointerEvent) => {
    if (zoom <= 1) return;
    setDragging(true);
    dragOriginRef.current = { x: e.clientX, y: e.clientY, panX: pan.x, panY: pan.y };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  };

  const handlePointerMove = (e: React.PointerEvent) => {
    if (!dragging || zoom <= 1) return;
    const dx = e.clientX - dragOriginRef.current.x;
    const dy = e.clientY - dragOriginRef.current.y;
    setPan({ x: dragOriginRef.current.panX + dx, y: dragOriginRef.current.panY + dy });
  };

  const handlePointerUp = () => setDragging(false);

  const toggleSyncPlay = () => {
    const lv = leftVidRef.current;
    const rv = rightVidRef.current;
    if (!lv || !rv) return;
    if (playing) {
      lv.pause();
      rv.pause();
      setPlaying(false);
    } else {
      rv.currentTime = lv.currentTime;
      void lv.play();
      void rv.play();
      setPlaying(true);
    }
  };

  const handleScrub = (t: number) => {
    setVideoTime(t);
    if (leftVidRef.current) leftVidRef.current.currentTime = t;
    if (rightVidRef.current) rightVidRef.current.currentTime = t;
  };

  const pinAsOriginal = (idx: number) => {
    if (!group || idx === safeOrigIdx) return;
    const oldOrig = safeOrigIdx;
    setCompareOriginalIdx(idx);
    if (safeCandIdx === idx) {
      setCompareCandidateIdx(oldOrig);
    }
  };

  const candidateMarked = candidate ? !!markedIds[candidate.id] : false;
  const originalMarked = original ? !!markedIds[original.id] : false;

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="compare-dialog-title"
      {...({ closedby: "any" } as Record<string, string>)}
      className="w-[96vw] h-[94vh] m-auto rounded-2xl overflow-hidden shadow-2xl"
    >
      {group && original && candidate && (
        <div
          className="w-full h-full flex flex-col border rounded-2xl overflow-hidden"
          style={{ background: "var(--bg-canvas)", borderColor: "var(--border-strong)" }}
        >
          {/* Top Bar */}
          <div
            className="px-5 py-3 border-b flex items-center justify-between gap-4 shrink-0"
            style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
          >
            <div className="flex items-center gap-3 min-w-0">
              <h1 id="compare-dialog-title" className="text-sm font-semibold">
                Comparison Studio
              </h1>
              <span
                className="text-xs px-2 py-0.5 rounded-md font-medium"
                style={{
                  background:
                    group.matchKind === "compressed"
                      ? "var(--compressed-bg)"
                      : group.matchKind === "exact"
                        ? "var(--exact-bg)"
                        : "var(--similar-bg)",
                  color:
                    group.matchKind === "compressed"
                      ? "var(--compressed-fg)"
                      : group.matchKind === "exact"
                        ? "var(--exact-fg)"
                        : "var(--similar-fg)",
                }}
              >
                {group.matchKind === "compressed"
                  ? candidate.compression?.summaryLabel ?? "Compressed"
                  : group.matchKind === "exact"
                    ? "Exact Match"
                    : `${candidate.similarityPct.toFixed(1)}% Similar`}
              </span>
              <span className="text-xs tabular-nums" style={{ color: "var(--text-muted)" }}>
                {group.items.length} copies
              </span>
            </div>

            {/* Mode Switcher & Zoom Controls */}
            <div className="flex items-center gap-2">
              <div
                className="inline-flex rounded-lg p-0.5 border"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                <button
                  type="button"
                  onClick={() => setViewMode("sideBySide")}
                  className="px-2.5 py-1 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer"
                  style={
                    viewMode === "sideBySide"
                      ? { background: "var(--bg-surface)", color: "var(--text-primary)" }
                      : { color: "var(--text-secondary)" }
                  }
                >
                  <Columns2 className="w-3.5 h-3.5" />
                  Side by Side
                </button>
                {!isVideo && (
                  <button
                    type="button"
                    onClick={() => setViewMode("curtain")}
                    className="px-2.5 py-1 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer"
                    style={
                      viewMode === "curtain"
                        ? { background: "var(--bg-surface)", color: "var(--text-primary)" }
                        : { color: "var(--text-secondary)" }
                    }
                    title="Toggle Split Curtain Wipe (W)"
                  >
                    <SlidersHorizontal className="w-3.5 h-3.5" />
                    Curtain (W)
                  </button>
                )}
                {group.items.length >= 3 && (
                  <button
                    type="button"
                    onClick={() => setViewMode("survey")}
                    className="px-2.5 py-1 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer"
                    style={
                      viewMode === "survey"
                        ? { background: "var(--bg-surface)", color: "var(--text-primary)" }
                        : { color: "var(--text-secondary)" }
                    }
                    title="View all copies simultaneously (G)"
                  >
                    <LayoutGrid className="w-3.5 h-3.5" />
                    Survey Grid (G)
                  </button>
                )}
              </div>

              {!isVideo && viewMode === "sideBySide" && (
                <div className="inline-flex items-center gap-1">
                  <button
                    type="button"
                    onClick={() => {
                      const next = Math.max(1, zoom / 2);
                      setZoom(next);
                      if (next === 1) setPan({ x: 0, y: 0 });
                    }}
                    className="p-1.5 rounded-lg border cursor-pointer"
                    style={{ borderColor: "var(--border-subtle)" }}
                    aria-label="Zoom out"
                  >
                    <ZoomOut className="w-3.5 h-3.5" />
                  </button>
                  <span className="text-xs font-semibold tabular-nums w-9 text-center">
                    {zoom}×
                  </span>
                  <button
                    type="button"
                    onClick={() => setZoom((z) => Math.min(8, z * 2))}
                    className="p-1.5 rounded-lg border cursor-pointer"
                    style={{ borderColor: "var(--border-subtle)" }}
                    aria-label="Zoom in"
                  >
                    <ZoomIn className="w-3.5 h-3.5" />
                  </button>
                  {zoom > 1 && (
                    <button
                      type="button"
                      onClick={() => {
                        setZoom(1);
                        setPan({ x: 0, y: 0 });
                      }}
                      className="p-1.5 rounded-lg border cursor-pointer"
                      style={{ borderColor: "var(--border-subtle)" }}
                      aria-label="Reset zoom"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                    </button>
                  )}
                </div>
              )}
            </div>

            <button
              type="button"
              onClick={() => dialogRef.current?.close()}
              aria-label="Close comparison"
              className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
              style={{ borderColor: "var(--border-strong)" }}
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          {/* Main Comparison Stage */}
          <div className="flex-1 min-h-0 flex flex-col p-4 gap-3">
            {viewMode === "survey" ? (
              /* Lightroom-inspired Multi-Copy Survey Grid */
              <div className="flex-1 min-h-0 overflow-y-auto grid grid-cols-2 lg:grid-cols-3 gap-3 pr-1">
                {group.items.map((item, idx) => {
                  const marked = !!markedIds[item.id];
                  const isPinned = idx === safeOrigIdx;
                  return (
                    <div
                      key={item.id}
                      className="rounded-xl border overflow-hidden flex flex-col"
                      style={{
                        background: "var(--bg-surface)",
                        borderColor: marked
                          ? "var(--delete-border)"
                          : isPinned
                            ? "var(--keep-border)"
                            : "var(--border-subtle)",
                      }}
                    >
                      <div className="relative h-52 bg-black flex items-center justify-center overflow-hidden">
                        {isVideo ? (
                          <video
                            src={buildMediaUrl(item.path)}
                            poster={buildThumbUrl(item)}
                            controls
                            preload="metadata"
                            className="max-w-full max-h-full object-contain"
                          />
                        ) : (
                          <img
                            src={buildThumbUrl(item)}
                            alt={item.fileName}
                            className={`max-w-full max-h-full object-contain transition-opacity ${marked ? "opacity-50 grayscale-[35%]" : ""}`}
                          />
                        )}
                        <div className="absolute top-2 left-2 flex items-center gap-1">
                          {isPinned && (
                            <span
                              className="px-2 py-0.5 rounded text-[10px] font-semibold"
                              style={{ background: "var(--keep-fg)", color: "#fff" }}
                            >
                              Reference
                            </span>
                          )}
                          {item.isSharpest && (
                            <span className="px-2 py-0.5 rounded text-[10px] font-semibold bg-black/75 text-emerald-300 inline-flex items-center gap-1">
                              <Sparkles className="w-2.5 h-2.5" />
                              Sharpest
                            </span>
                          )}
                        </div>
                        <button
                          type="button"
                          disabled={item.isProtected}
                          onClick={() => toggleItemMarked(item.id)}
                          className="absolute top-2 right-2 px-2 py-1 rounded-md text-[11px] font-semibold cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed"
                          style={
                            item.isProtected
                              ? { background: "var(--keep-fg)", color: "#fff" }
                              : marked
                                ? { background: "var(--delete-fg)", color: "#fff" }
                                : { background: "rgba(15,23,42,0.75)", color: "#fff" }
                          }
                        >
                          {item.isProtected ? "Protected" : marked ? "DEL" : "KEEP"}
                        </button>
                      </div>
                      <div className="p-3 space-y-1 text-xs">
                        <div className="font-medium">
                          <FilenameText name={item.fileName} />
                        </div>
                        <div className="flex items-center justify-between text-[11px] tabular-nums" style={{ color: "var(--text-secondary)" }}>
                          <span>
                            {formatResolution(item.meta.width, item.meta.height)} ·{" "}
                            <strong>{formatBytes(item.size)}</strong>
                          </span>
                          {item.meta.sharpnessScore != null && (
                            <span>Sharp: {item.meta.sharpnessScore.toFixed(0)}</span>
                          )}
                        </div>
                        <div className="flex items-center justify-between pt-1">
                          <span className="text-[11px] truncate max-w-[160px]" style={{ color: "var(--text-muted)" }}>
                            {item.parentRel || "(Root)"}
                          </span>
                          <div className="flex items-center gap-1.5">
                            {!isPinned && (
                              <button
                                type="button"
                                onClick={() => {
                                  pinAsOriginal(idx);
                                  setViewMode("sideBySide");
                                }}
                                className="text-[11px] font-medium hover:underline cursor-pointer inline-flex items-center gap-1"
                                style={{ color: "var(--exact-fg)" }}
                              >
                                <Pin className="w-3 h-3" />
                                Pin Left
                              </button>
                            )}
                          </div>
                        </div>
                      </div>
                    </div>
                  );
                })}
              </div>
            ) : isVideo ? (
              <>
                <div className="flex-1 min-h-0 grid grid-cols-2 gap-4">
                  {[
                    {
                      item: original,
                      refObj: leftVidRef,
                      label: safeOrigIdx === 0 ? "Original" : `Pinned #${safeOrigIdx + 1}`,
                      marked: originalMarked,
                      isOrig: true,
                    },
                    {
                      item: candidate,
                      refObj: rightVidRef,
                      label: candidate.compression ? (candidate.compression.trimmed ? "Trimmed" : "Compressed") : `Copy #${safeCandIdx + 1}`,
                      marked: candidateMarked,
                      isOrig: false,
                    },
                  ].map(({ item, refObj, label, marked, isOrig }, idx) => (
                    <div
                      key={item.id}
                      className="rounded-xl border overflow-hidden flex flex-col min-h-0"
                      style={{
                        background: "#05070a",
                        borderColor: marked ? "var(--delete-border)" : "var(--border-subtle)",
                      }}
                    >
                      <div
                        className="px-3 py-2 flex items-center justify-between gap-2 text-xs border-b"
                        style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
                      >
                        <div className="flex items-center gap-2 min-w-0">
                          <span
                            className="px-2 py-0.5 rounded font-semibold shrink-0"
                            style={
                              isOrig
                                ? { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                                : { background: "var(--compressed-bg)", color: "var(--compressed-fg)" }
                            }
                          >
                            {label}
                          </span>
                          <FilenameText name={item.fileName} className="font-medium" />
                        </div>
                        <div className="flex items-center gap-1.5 shrink-0">
                          {!isOrig && (
                            <button
                              type="button"
                              onClick={() => pinAsOriginal(safeCandIdx)}
                              className="px-2 py-1 rounded-md text-[11px] border cursor-pointer inline-flex items-center gap-1"
                              style={{ borderColor: "var(--border-strong)", color: "var(--text-secondary)" }}
                              title="Pin this copy as Left Reference"
                            >
                              <Pin className="w-3 h-3" />
                              Pin Left
                            </button>
                          )}
                          <button
                            type="button"
                            disabled={item.isProtected}
                            onClick={() => toggleItemMarked(item.id)}
                            className="px-2.5 py-1 rounded-md text-[11px] font-semibold cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed"
                            style={
                              item.isProtected
                                ? { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                                : marked
                                  ? { background: "var(--delete-fg)", color: "#fff" }
                                  : { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                            }
                          >
                            {item.isProtected ? "Protected" : marked ? "Marked Delete" : "Keep"}
                          </button>
                        </div>
                      </div>
                      <div className="flex-1 min-h-0 flex items-center justify-center p-2">
                        <video
                          ref={refObj}
                          key={item.path}
                          src={buildMediaUrl(item.path)}
                          poster={buildThumbUrl(item)}
                          preload="auto"
                          playsInline
                          muted={muted || idx === 1}
                          onLoadedMetadata={(e) => {
                            if (idx === 0) setVideoDuration(e.currentTarget.duration || 0);
                          }}
                          onTimeUpdate={(e) => {
                            if (idx === 0) setVideoTime(e.currentTarget.currentTime);
                          }}
                          onEnded={() => setPlaying(false)}
                          className="max-w-full max-h-full object-contain"
                        />
                      </div>
                      <div
                        className="px-3 py-2 text-[11px] tabular-nums flex items-center justify-between border-t"
                        style={{
                          background: "var(--bg-surface)",
                          borderColor: "var(--border-subtle)",
                          color: "var(--text-secondary)",
                        }}
                      >
                        <span>
                          {formatResolution(item.meta.width, item.meta.height)} ·{" "}
                          {formatBitrate(item.meta.bitrateBps)} ·{" "}
                          {item.meta.videoCodec ?? item.meta.formatLabel}
                        </span>
                        <strong style={{ color: "var(--text-primary)" }}>
                          {formatBytes(item.size)}
                        </strong>
                      </div>
                    </div>
                  ))}
                </div>

                {/* Unified Synchronized Video Controls */}
                <div
                  className="px-4 py-2.5 rounded-xl border flex items-center gap-3 shrink-0"
                  style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
                >
                  <button
                    type="button"
                    onClick={toggleSyncPlay}
                    className="px-3 py-1.5 rounded-lg text-xs font-semibold text-white inline-flex items-center gap-1.5 cursor-pointer"
                    style={{ background: "var(--accent)" }}
                  >
                    {playing ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5" />}
                    {playing ? "Pause Both" : "Play Sync"}
                  </button>
                  <input
                    type="range"
                    min={0}
                    max={videoDuration || 1}
                    step={0.05}
                    value={videoTime}
                    onChange={(e) => handleScrub(Number(e.target.value))}
                    className="flex-1 accent-violet-500"
                    aria-label="Synchronized video timeline"
                  />
                  <span className="text-xs tabular-nums" style={{ color: "var(--text-secondary)" }}>
                    {formatDuration(videoTime)} / {formatDuration(videoDuration)}
                  </span>
                  <button
                    type="button"
                    onClick={() => setMuted((m) => !m)}
                    className="p-1.5 rounded-lg border cursor-pointer"
                    style={{ borderColor: "var(--border-subtle)" }}
                    aria-label={muted ? "Unmute original audio" : "Mute audio"}
                  >
                    {muted ? <VolumeX className="w-4 h-4" /> : <Volume2 className="w-4 h-4" />}
                  </button>
                </div>
              </>
            ) : viewMode === "curtain" ? (
              <div
                className="flex-1 min-h-0 rounded-xl border relative overflow-hidden flex items-center justify-center select-none"
                style={{ background: "#07090d", borderColor: "var(--border-subtle)" }}
              >
                <img
                  src={buildMediaUrl(candidate.path)}
                  alt={`Candidate: ${candidate.fileName}`}
                  className="max-w-full max-h-full object-contain pointer-events-none"
                />
                <div
                  className="absolute inset-0 flex items-center justify-center pointer-events-none"
                  style={{ clipPath: `inset(0 ${100 - curtainPct}% 0 0)` }}
                >
                  <img
                    src={buildMediaUrl(original.path)}
                    alt={`Original: ${original.fileName}`}
                    className="max-w-full max-h-full object-contain"
                  />
                </div>
                <div
                  className="absolute top-0 bottom-0 w-0.5 bg-white/90 shadow-lg pointer-events-none"
                  style={{ left: `${curtainPct}%` }}
                />
                <span className="absolute top-3 left-3 px-2.5 py-1 rounded-md text-xs font-semibold bg-black/75 text-emerald-400">
                  ORIGINAL · {formatResolution(original.meta.width, original.meta.height)} ·{" "}
                  {formatBytes(original.size)}
                </span>
                <span className="absolute top-3 right-3 px-2.5 py-1 rounded-md text-xs font-semibold bg-black/75 text-amber-400">
                  {candidate.compression ? "COMPRESSED" : "COPY"} ·{" "}
                  {formatResolution(candidate.meta.width, candidate.meta.height)} ·{" "}
                  {formatBytes(candidate.size)}
                </span>
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={curtainPct}
                  onChange={(e) => setCurtainPct(Number(e.target.value))}
                  aria-label="Curtain comparison position"
                  className="absolute inset-x-6 bottom-5 accent-white cursor-ew-resize"
                />
              </div>
            ) : (
              /* Side-by-Side Synchronized Pan & Zoom Loupe */
              <div className="flex-1 min-h-0 grid grid-cols-2 gap-4">
                {[
                  {
                    item: original,
                    label: safeOrigIdx === 0 ? "Original" : `Pinned #${safeOrigIdx + 1}`,
                    marked: originalMarked,
                    isOrig: true,
                  },
                  {
                    item: candidate,
                    label: candidate.compression ? "Compressed" : `Copy #${safeCandIdx + 1}`,
                    marked: candidateMarked,
                    isOrig: false,
                  },
                ].map(({ item, label, marked, isOrig }) => (
                  <div
                    key={item.id}
                    className="rounded-xl border overflow-hidden flex flex-col min-h-0"
                    style={{
                      background: "#07090d",
                      borderColor: marked
                        ? "var(--delete-border)"
                        : isOrig
                          ? "var(--keep-border)"
                          : "var(--border-subtle)",
                    }}
                  >
                    <div
                      className="px-3.5 py-2 border-b flex items-center justify-between gap-2 text-xs shrink-0"
                      style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
                    >
                      <div className="flex items-center gap-2 min-w-0">
                        <span
                          className="px-2 py-0.5 rounded font-semibold shrink-0"
                          style={
                            isOrig
                              ? { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                              : item.compression
                                ? { background: "var(--compressed-bg)", color: "var(--compressed-fg)" }
                                : { background: "var(--similar-bg)", color: "var(--similar-fg)" }
                          }
                        >
                          {label}
                        </span>
                        <FilenameText name={item.fileName} className="font-medium" />
                        {item.isSharpest && (
                          <span
                            className="px-1.5 py-0.5 rounded text-[10px] font-semibold shrink-0"
                            style={{ background: "var(--keep-bg)", color: "var(--keep-fg)" }}
                          >
                            Sharpest
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-1.5 shrink-0">
                        {!isOrig && (
                          <button
                            type="button"
                            onClick={() => pinAsOriginal(safeCandIdx)}
                            className="px-2 py-1 rounded-md text-[11px] border cursor-pointer inline-flex items-center gap-1"
                            style={{ borderColor: "var(--border-strong)", color: "var(--text-secondary)" }}
                            title="Pin this copy as Left Reference"
                          >
                            <Pin className="w-3 h-3" />
                            Pin Left
                          </button>
                        )}
                        <button
                          type="button"
                          disabled={item.isProtected}
                          onClick={() => toggleItemMarked(item.id)}
                          className="px-2.5 py-1 rounded-md text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer disabled:opacity-60 disabled:cursor-not-allowed"
                          style={
                            item.isProtected
                              ? { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                              : marked
                                ? { background: "var(--delete-fg)", color: "#fff" }
                                : { background: "var(--keep-bg)", color: "var(--keep-fg)" }
                          }
                        >
                          {item.isProtected ? (
                            <>
                              <ShieldCheck className="w-3 h-3" />
                              Protected
                            </>
                          ) : marked ? (
                            <>
                              <Trash2 className="w-3 h-3" />
                              Delete (D)
                            </>
                          ) : (
                            <>
                              <Lock className="w-3 h-3" />
                              Keep
                            </>
                          )}
                        </button>
                      </div>
                    </div>

                    <div
                      onPointerDown={handlePointerDown}
                      onPointerMove={handlePointerMove}
                      onPointerUp={handlePointerUp}
                      className={`flex-1 min-h-0 overflow-hidden flex items-center justify-center p-2 ${zoom > 1 ? "cursor-grab active:cursor-grabbing" : ""}`}
                    >
                      <img
                        src={buildMediaUrl(item.path)}
                        alt={item.fileName}
                        draggable={false}
                        style={{
                          transform: `translate(${pan.x}px, ${pan.y}px) scale(${zoom})`,
                          transition: dragging ? "none" : "transform 120ms ease-out",
                        }}
                        className="max-w-full max-h-full object-contain select-none"
                      />
                    </div>

                    <div
                      className="px-3.5 py-2 border-t text-[11px] tabular-nums flex items-center justify-between gap-2 shrink-0"
                      style={{
                        background: "var(--bg-surface)",
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      <span>
                        {formatResolution(item.meta.width, item.meta.height)} · {item.meta.formatLabel}
                        {item.meta.sharpnessScore != null
                          ? ` · Sharp ${item.meta.sharpnessScore.toFixed(0)}`
                          : ""}
                        {item.meta.hasExif ? " · EXIF" : " · No EXIF"}
                      </span>
                      <span className="truncate max-w-[200px]" title={item.relPath}>
                        <strong>{formatBytes(item.size)}</strong> · {item.parentRel || "(Root)"}
                      </span>
                    </div>
                  </div>
                ))}
              </div>
            )}

            {/* Visual Thumbnail Filmstrip for Multi-Copy Groups (3+ copies) */}
            {group.items.length > 2 && viewMode !== "survey" && (
              <div
                className="px-3 py-2 rounded-xl border flex items-center justify-between gap-3 shrink-0"
                style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
              >
                <button
                  type="button"
                  onClick={() => cycleCandidate(-1)}
                  className="p-1.5 rounded-lg border cursor-pointer shrink-0"
                  style={{ borderColor: "var(--border-subtle)" }}
                  aria-label="Previous copy"
                >
                  <ChevronLeft className="w-4 h-4" />
                </button>
                <div className="flex items-center gap-2 overflow-x-auto py-0.5">
                  {group.items.map((copy, idx) => {
                    const isOrig = idx === safeOrigIdx;
                    const isActiveCand = idx === safeCandIdx;
                    const marked = !!markedIds[copy.id];
                    return (
                      <button
                        key={copy.id}
                        type="button"
                        onClick={() => {
                          if (!isOrig) setCompareCandidateIdx(idx);
                        }}
                        className="p-1.5 pr-2.5 rounded-xl text-xs border cursor-pointer inline-flex items-center gap-2 shrink-0 transition-all"
                        style={{
                          background: isActiveCand
                            ? "var(--exact-bg)"
                            : isOrig
                              ? "var(--keep-bg)"
                              : "var(--bg-subtle)",
                          borderColor: isActiveCand
                            ? "var(--accent)"
                            : marked
                              ? "var(--delete-border)"
                              : isOrig
                                ? "var(--keep-border)"
                                : "var(--border-subtle)",
                        }}
                      >
                        <img
                          src={buildThumbUrl(copy)}
                          alt={copy.fileName}
                          className={`w-9 h-9 rounded-lg object-cover shrink-0 ${marked ? "opacity-55" : ""}`}
                        />
                        <div className="text-left min-w-0">
                          <div className="font-medium truncate max-w-[115px] text-[11px]">
                            {copy.fileName}
                          </div>
                          <div className="text-[10px] tabular-nums flex items-center gap-1.5" style={{ color: "var(--text-secondary)" }}>
                            <span>{formatBytes(copy.size)}</span>
                            <span
                              className="font-semibold"
                              style={{
                                color: isOrig
                                  ? "var(--keep-fg)"
                                  : marked
                                    ? "var(--delete-fg)"
                                    : "var(--text-muted)",
                              }}
                            >
                              {isOrig ? "ORIG" : marked ? "DEL" : "KEEP"}
                            </span>
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
                <button
                  type="button"
                  onClick={() => cycleCandidate(1)}
                  className="p-1.5 rounded-lg border cursor-pointer shrink-0"
                  style={{ borderColor: "var(--border-subtle)" }}
                  aria-label="Next copy"
                >
                  <ChevronRight className="w-4 h-4" />
                </button>
              </div>
            )}
          </div>
        </div>
      )}
    </dialog>
  );
}
