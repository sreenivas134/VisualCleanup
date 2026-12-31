import { useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import {
  Lock,
  ShieldCheck,
  Trash2,
  Maximize2,
  EyeOff,
  Film,
  FileText,
  Sparkles,
  Minimize2,
  Copy,
  FolderOpen,
  X,
  Wand2,
  RotateCcw,
} from "lucide-react";
import {
  buildThumbUrl,
  formatBytes,
  formatDate,
  formatDuration,
  formatResolution,
} from "../lib/format";
import { api } from "../lib/api";
import { useAppStore } from "../store/useAppStore";
import type { DuplicateGroup, DuplicateItem, SmartRule, SortOption } from "../types";
import { FilenameText } from "./FilenameText";

function RoleBadge({ item }: { item: DuplicateItem }) {
  if (item.role === "original") {
    return (
      <span
        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold"
        style={{ background: "var(--keep-bg)", color: "var(--keep-fg)" }}
      >
        <Lock className="w-3 h-3" />
        Original
      </span>
    );
  }
  if (item.role === "compressedCopy" && item.compression) {
    return (
      <span
        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold max-w-full truncate"
        style={{ background: "var(--compressed-bg)", color: "var(--compressed-fg)" }}
        title={item.compression.summaryLabel}
      >
        <Minimize2 className="w-3 h-3 shrink-0" />
        <span className="truncate">{item.compression.summaryLabel}</span>
      </span>
    );
  }
  if (item.role === "exactCopy") {
    return (
      <span
        className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold"
        style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
      >
        <Copy className="w-3 h-3" />
        Exact Copy
      </span>
    );
  }
  return (
    <span
      className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold"
      style={{ background: "var(--similar-bg)", color: "var(--similar-fg)" }}
    >
      <Sparkles className="w-3 h-3" />
      {item.similarityPct.toFixed(0)}% Similar
    </span>
  );
}

function MediaCard({
  group,
  item,
  index,
  marked,
  focused,
  onToggle,
  onFocus,
  onCompare,
}: {
  group: DuplicateGroup;
  item: DuplicateItem;
  index: number;
  marked: boolean;
  focused: boolean;
  onToggle: () => void;
  onFocus: () => void;
  onCompare: () => void;
}) {
  const isMedia = item.category === "image" || item.category === "video";
  const thumb = isMedia ? buildThumbUrl(item) : null;
  const [thumbFailed, setThumbFailed] = useState(false);

  return (
    <div
      onClick={onFocus}
      onDoubleClick={onCompare}
      className="w-60 shrink-0 rounded-xl border p-2.5 flex flex-col gap-2 transition-all cursor-pointer select-none"
      style={{
        background: "var(--bg-subtle)",
        borderColor: marked
          ? "var(--delete-border)"
          : focused
            ? "var(--accent)"
            : item.role === "original"
              ? "var(--keep-border)"
              : "var(--border-subtle)",
        boxShadow: focused ? "0 0 0 1px var(--accent)" : undefined,
      }}
    >
      {/* Thumbnail Preview Box */}
      <div
        className="relative w-full h-36 rounded-lg overflow-hidden flex items-center justify-center"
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
          <Film className="w-10 h-10" style={{ color: "var(--text-muted)" }} />
        ) : (
          <FileText className="w-10 h-10" style={{ color: "var(--text-muted)" }} />
        )}

        {/* Top-left Role Pill */}
        <div className="absolute top-2 left-2 max-w-[150px] backdrop-blur-md rounded-md overflow-hidden">
          <RoleBadge item={item} />
        </div>

        {/* Top-right Keep / Delete / Protected Toggle Button */}
        <button
          type="button"
          disabled={item.isProtected}
          onClick={(e) => {
            e.stopPropagation();
            onToggle();
          }}
          aria-pressed={marked}
          className="absolute top-2 right-2 px-2 py-1 rounded-md text-[11px] font-semibold inline-flex items-center gap-1 cursor-pointer backdrop-blur-md border transition-transform active:scale-95 disabled:cursor-not-allowed"
          style={
            item.isProtected
              ? {
                  background: "var(--keep-fg)",
                  borderColor: "transparent",
                  color: "#fff",
                }
              : marked
                ? {
                    background: "var(--delete-fg)",
                    borderColor: "transparent",
                    color: "#fff",
                  }
                : {
                    background: "rgba(15, 23, 42, 0.72)",
                    borderColor: "rgba(255,255,255,0.22)",
                    color: "#f8fafc",
                  }
          }
          title={
            item.isProtected
              ? "Locked inside Protected Master folder"
              : marked
                ? "Unmark (Keep this copy)"
                : "Mark for deletion"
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
            <>KEEP</>
          )}
        </button>

        {/* Video Duration, Live Photo, Sharpest or Sidecar indicators */}
        {item.category === "video" && item.meta.durationSec != null && (
          <span className="absolute bottom-2 right-2 px-1.5 py-0.5 rounded bg-black/75 text-white text-[10px] font-medium tabular-nums inline-flex items-center gap-1">
            <Film className="w-3 h-3" />
            {formatDuration(item.meta.durationSec)}
          </span>
        )}
        <div className="absolute bottom-2 left-2 flex items-center gap-1">
          {item.livePhotoPairPath && (
            <span className="px-1.5 py-0.5 rounded bg-black/75 text-amber-300 text-[10px] font-semibold">
              LIVE
            </span>
          )}
          {item.isSharpest && (
            <span className="px-1.5 py-0.5 rounded bg-black/75 text-emerald-300 text-[10px] font-semibold">
              SHARPEST
            </span>
          )}
        </div>
      </div>

      {/* Metadata lines */}
      <div className="space-y-1 min-w-0">
        <div className="text-xs font-medium leading-tight">
          <FilenameText name={item.fileName} />
        </div>
        <div
          className="text-[11px] tabular-nums flex items-center justify-between gap-2"
          style={{ color: "var(--text-secondary)" }}
        >
          <span>
            {item.meta.width && item.meta.height
              ? formatResolution(item.meta.width, item.meta.height)
              : item.meta.formatLabel}
            {" · "}
            <strong>{formatBytes(item.size)}</strong>
          </span>
          <span className="uppercase text-[10px] font-semibold" style={{ color: "var(--text-muted)" }}>
            {item.meta.formatLabel}
          </span>
        </div>
        <div
          className="text-[11px] truncate flex items-center gap-1"
          style={{ color: "var(--text-muted)" }}
          title={item.relPath}
        >
          <FolderOpen className="w-3 h-3 shrink-0" />
          <span className="truncate">{item.parentRel || "(Root)"}</span>
        </div>
        {item.role === "original" && item.keepReasons.length > 0 && (
          <div className="text-[10px] truncate font-medium" style={{ color: "var(--keep-fg)" }}>
            {item.keepReasons.slice(0, 2).join(" · ")}
          </div>
        )}
        {group.matchKind === "compressed" && item.role !== "original" && item.compression && (
          <div className="text-[10px] truncate" style={{ color: "var(--compressed-fg)" }}>
            SSIM {(item.compression.ssim * 100).toFixed(1)}%
            {item.compression.exifStripped ? " · EXIF stripped" : ""}
          </div>
        )}
      </div>

      {/* Subtle footer shortcut hint */}
      <div className="flex items-center justify-between pt-0.5 text-[10px]" style={{ color: "var(--text-muted)" }}>
        <span>#{index + 1}</span>
        {isMedia && (
          <button
            type="button"
            onClick={(e) => {
              e.stopPropagation();
              onCompare();
            }}
            className="inline-flex items-center gap-1 hover:underline cursor-pointer"
            style={{ color: "var(--text-secondary)" }}
          >
            <Maximize2 className="w-2.5 h-2.5" />
            Inspect
          </button>
        )}
      </div>
    </div>
  );
}

export function WorkspaceFeed() {
  const {
    result,
    activeBucket,
    mediaFilter,
    folderFilter,
    searchQuery,
    sortBy,
    similarityMin,
    markedIds,
    ignoredGroupIds,
    focusedGroupId,
    focusedItemId,
    activeSmartRule,
    setFolderFilter,
    setSortBy,
    setSimilarityMin,
    toggleItemMarked,
    applySmartRuleAll,
    toggleIgnoreGroup,
    setFocus,
    openCompare,
  } = useAppStore();

  const parentRef = useRef<HTMLDivElement>(null);

  const filteredGroups = useMemo(() => {
    if (!result) return [];
    const q = searchQuery.trim().toLowerCase();

    const list = result.groups.filter((g) => {
      if (activeBucket === "exact" && g.matchKind !== "exact") return false;
      if (activeBucket === "compressed" && g.matchKind !== "compressed") return false;
      if (activeBucket === "similar" && g.matchKind !== "similar") return false;

      if (mediaFilter !== "all" && g.category !== mediaFilter) return false;
      if (activeBucket === "similar" && g.avgSimilarityPct < similarityMin) return false;

      if (folderFilter) {
        const matchesFolder = g.items.some((i) =>
          (i.parentRel || "(Root Folder)").includes(folderFilter)
        );
        if (!matchesFolder) return false;
      }

      if (q) {
        const matchesQ = g.items.some(
          (i) =>
            i.fileName.toLowerCase().includes(q) ||
            i.relPath.toLowerCase().includes(q) ||
            i.meta.formatLabel.toLowerCase().includes(q)
        );
        if (!matchesQ) return false;
      }

      return true;
    });

    const sorted = [...list];
    sorted.sort((a, b) => {
      switch (sortBy) {
        case "count":
          return b.items.length - a.items.length || b.reclaimableBytes - a.reclaimableBytes;
        case "largest":
          return (b.items[0]?.size ?? 0) - (a.items[0]?.size ?? 0);
        case "similarity":
          return b.avgSimilarityPct - a.avgSimilarityPct;
        case "reclaimable":
        default:
          return b.reclaimableBytes - a.reclaimableBytes;
      }
    });
    return sorted;
  }, [result, activeBucket, mediaFilter, folderFilter, searchQuery, sortBy, similarityMin]);

  const rowVirtualizer = useVirtualizer({
    count: filteredGroups.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => (mediaFilter === "other" ? 210 : 340),
    overscan: 5,
  });

  const bucketTitle =
    activeBucket === "exact"
      ? "Exact Duplicates"
      : activeBucket === "compressed"
        ? "Compressed Copies"
        : "Similar & Burst Shots";

  const totalBucketBytes = filteredGroups.reduce((acc, g) => acc + g.reclaimableBytes, 0);

  return (
    <div className="flex-1 flex flex-col min-w-0 min-h-0">
      {/* Sub-header Toolbar */}
      <div
        className="px-5 py-3 border-b flex flex-wrap items-center justify-between gap-3 shrink-0"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
      >
        <div className="flex items-center gap-3 min-w-0">
          <h2 className="text-sm font-semibold">{bucketTitle}</h2>
          <span
            className="text-xs px-2 py-0.5 rounded-full tabular-nums"
            style={{ background: "var(--bg-elevated)", color: "var(--text-secondary)" }}
          >
            {filteredGroups.length} groups · {formatBytes(totalBucketBytes)}
          </span>
          {folderFilter && (
            <span
              className="inline-flex items-center gap-1.5 text-xs px-2.5 py-0.5 rounded-full border"
              style={{
                background: "var(--compressed-bg)",
                borderColor: "var(--compressed-border)",
                color: "var(--compressed-fg)",
              }}
            >
              <FolderOpen className="w-3 h-3" />
              <span className="max-w-[180px] truncate">{folderFilter}</span>
              <button
                type="button"
                onClick={() => setFolderFilter(null)}
                aria-label="Clear folder filter"
                className="cursor-pointer"
              >
                <X className="w-3 h-3" />
              </button>
            </span>
          )}
        </div>

        <div className="flex items-center gap-2.5 flex-wrap">
          {/* Interactive similarity slider on Similar tab */}
          {activeBucket === "similar" && (
            <label className="inline-flex items-center gap-2 text-xs" style={{ color: "var(--text-secondary)" }}>
              <span>Min Similarity:</span>
              <input
                type="range"
                min={70}
                max={98}
                value={similarityMin}
                onChange={(e) => setSimilarityMin(Number(e.target.value))}
                className="w-24 accent-sky-500"
              />
              <span className="tabular-nums font-semibold w-8">{similarityMin}%</span>
            </label>
          )}

          {/* Smart Select Rule Dropdown */}
          <div className="inline-flex items-center gap-1.5 text-xs">
            <Wand2 className="w-3.5 h-3.5" style={{ color: "var(--exact-fg)" }} />
            <select
              aria-label="Smart selection rule"
              value={activeSmartRule}
              onChange={(e) => applySmartRuleAll(e.target.value as SmartRule)}
              className="px-2.5 py-1 rounded-lg border text-xs bg-transparent cursor-pointer"
              style={{ borderColor: "var(--border-strong)", background: "var(--bg-subtle)" }}
            >
              <option value="smartKeep">Smart Keep (Originals)</option>
              <option value="highestQuality">Keep Highest Quality</option>
              <option value="sharpest">Keep Sharpest (Bursts)</option>
              <option value="oldest">Keep Oldest</option>
              <option value="newest">Keep Newest</option>
              <option value="shortestPath">Keep Shortest Path</option>
            </select>
          </div>

          {/* Sort Dropdown */}
          <select
            aria-label="Sort groups"
            value={sortBy}
            onChange={(e) => setSortBy(e.target.value as SortOption)}
            className="px-2.5 py-1 rounded-lg border text-xs bg-transparent cursor-pointer"
            style={{ borderColor: "var(--border-strong)", background: "var(--bg-subtle)" }}
          >
            <option value="reclaimable">Sort: Most Space Saved</option>
            <option value="count">Sort: Most Copies</option>
            <option value="largest">Sort: Largest File</option>
            <option value="similarity">Sort: Highest Similarity</option>
          </select>
        </div>
      </div>

      {/* Virtualized Group List */}
      {filteredGroups.length === 0 ? (
        <div className="flex-1 flex items-center justify-center p-8 text-center">
          <div>
            <p className="text-sm font-medium mb-1">No matching groups in this view</p>
            <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
              Try switching buckets in the sidebar or clearing active search/folder filters.
            </p>
          </div>
        </div>
      ) : (
        <div ref={parentRef} className="flex-1 overflow-y-auto px-5 py-4 pb-24">
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              width: "100%",
              position: "relative",
            }}
          >
            {rowVirtualizer.getVirtualItems().map((vRow) => {
              const group = filteredGroups[vRow.index];
              const isIgnored = !!ignoredGroupIds[group.id];
              const allMarkedDanger =
                !isIgnored && group.items.every((item) => !!markedIds[item.id]);
              const isTableMode = group.category === "other";

              return (
                <div
                  key={group.id}
                  data-index={vRow.index}
                  ref={rowVirtualizer.measureElement}
                  style={{
                    position: "absolute",
                    top: 0,
                    left: 0,
                    width: "100%",
                    transform: `translateY(${vRow.start}px)`,
                    paddingBottom: "14px",
                  }}
                >
                  <section
                    className={`rounded-2xl border transition-opacity ${isIgnored ? "opacity-50" : ""}`}
                    style={{
                      background: "var(--bg-surface)",
                      borderColor: allMarkedDanger
                        ? "var(--delete-border)"
                        : focusedGroupId === group.id
                          ? "var(--border-strong)"
                          : "var(--border-subtle)",
                    }}
                  >
                    {/* Group Header */}
                    <div
                      className="px-4 py-2.5 border-b flex items-center justify-between gap-3 flex-wrap"
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      <div className="flex items-center gap-2.5 text-xs">
                        {group.matchKind === "exact" && (
                          <span
                            className="px-2 py-0.5 rounded-md font-semibold"
                            style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
                          >
                            Exact Match
                          </span>
                        )}
                        {group.matchKind === "compressed" && (
                          <span
                            className="px-2 py-0.5 rounded-md font-semibold"
                            style={{
                              background: "var(--compressed-bg)",
                              color: "var(--compressed-fg)",
                            }}
                          >
                            Compressed Variants
                          </span>
                        )}
                        {group.matchKind === "similar" && (
                          <span
                            className="px-2 py-0.5 rounded-md font-semibold"
                            style={{ background: "var(--similar-bg)", color: "var(--similar-fg)" }}
                          >
                            Similar · {group.avgSimilarityPct.toFixed(0)}%
                          </span>
                        )}
                        <span className="tabular-nums font-medium">
                          {group.items.length} copies
                        </span>
                        <span style={{ color: "var(--text-muted)" }}>·</span>
                        <span className="tabular-nums font-semibold" style={{ color: "var(--keep-fg)" }}>
                          Save {formatBytes(group.reclaimableBytes)}
                        </span>
                        {allMarkedDanger && (
                          <span
                            className="px-2 py-0.5 rounded-md font-semibold"
                            style={{ background: "var(--delete-bg)", color: "var(--delete-fg)" }}
                          >
                            Warning: All copies marked!
                          </span>
                        )}
                      </div>

                      <div className="flex items-center gap-1.5">
                        {group.category !== "other" && (
                          <button
                            type="button"
                            onClick={() => openCompare(group.id, 1)}
                            className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-xs font-medium border cursor-pointer hover:opacity-85"
                            style={{
                              borderColor: "var(--border-strong)",
                              background: "var(--bg-subtle)",
                            }}
                          >
                            <Maximize2 className="w-3 h-3" />
                            Compare
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => toggleIgnoreGroup(group.id)}
                          className="inline-flex items-center gap-1 px-2.5 py-1 rounded-lg text-xs border cursor-pointer hover:opacity-85"
                          style={{
                            borderColor: "var(--border-subtle)",
                            color: "var(--text-secondary)",
                          }}
                          title={isIgnored ? "Resume group" : "Keep all & ignore group"}
                        >
                          {isIgnored ? (
                            <>
                              <RotateCcw className="w-3 h-3" />
                              Resume
                            </>
                          ) : (
                            <>
                              <EyeOff className="w-3 h-3" />
                              Keep All
                            </>
                          )}
                        </button>
                      </div>
                    </div>

                    {/* Adaptive Body: Compact Table for Documents/Other Files, Horizontal Media Cards for Photos/Videos */}
                    {isTableMode ? (
                      <div className="vc-table-wrapper p-2">
                        <table>
                          <caption className="sr-only">Duplicate files in group</caption>
                          <thead>
                            <tr
                              className="text-[11px] text-left uppercase tracking-wider"
                              style={{ color: "var(--text-muted)" }}
                            >
                              <th className="py-2 px-3 w-28">Action</th>
                              <th className="py-2 px-3">File Name</th>
                              <th className="py-2 px-3">Folder</th>
                              <th className="py-2 px-3 w-24 text-right">Size</th>
                              <th className="py-2 px-3 w-28 text-right">Modified</th>
                            </tr>
                          </thead>
                          <tbody>
                            {group.items.map((item) => {
                              const marked = !!markedIds[item.id];
                              return (
                                <tr
                                  key={item.id}
                                  onClick={() => setFocus(group.id, item.id)}
                                  className="text-xs border-t cursor-pointer transition-colors"
                                  style={{ borderColor: "var(--border-subtle)" }}
                                >
                                  <td className="py-2 px-3">
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        toggleItemMarked(item.id);
                                      }}
                                      className="px-2.5 py-1 rounded-md text-[11px] font-semibold cursor-pointer"
                                      style={
                                        marked
                                          ? {
                                              background: "var(--delete-bg)",
                                              color: "var(--delete-fg)",
                                            }
                                          : {
                                              background: "var(--keep-bg)",
                                              color: "var(--keep-fg)",
                                            }
                                      }
                                    >
                                      {marked ? "Delete" : "Keep"}
                                    </button>
                                  </td>
                                  <th className="py-2 px-3 font-medium text-left">
                                    <FilenameText name={item.fileName} />
                                  </th>
                                  <td
                                    className="py-2 px-3 truncate"
                                    style={{ color: "var(--text-secondary)" }}
                                    title={item.relPath}
                                  >
                                    <button
                                      type="button"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        api.revealInFileManager(item.path);
                                      }}
                                      className="hover:underline cursor-pointer truncate max-w-full block text-left"
                                    >
                                      {item.parentRel || "(Root)"}
                                    </button>
                                  </td>
                                  <td className="py-2 px-3 text-right tabular-nums">
                                    {formatBytes(item.size)}
                                  </td>
                                  <td
                                    className="py-2 px-3 text-right tabular-nums"
                                    style={{ color: "var(--text-secondary)" }}
                                  >
                                    {formatDate(item.mtimeMs)}
                                  </td>
                                </tr>
                              );
                            })}
                          </tbody>
                        </table>
                      </div>
                    ) : (
                      <div className="p-3.5 flex gap-3 overflow-x-auto">
                        {group.items.map((item, idx) => (
                          <MediaCard
                            key={item.id}
                            group={group}
                            item={item}
                            index={idx}
                            marked={!!markedIds[item.id]}
                            focused={focusedItemId === item.id}
                            onToggle={() => toggleItemMarked(item.id)}
                            onFocus={() => setFocus(group.id, item.id)}
                            onCompare={() => openCompare(group.id, idx === 0 ? 1 : idx)}
                          />
                        ))}
                      </div>
                    )}
                  </section>
                </div>
              );
            })}
          </div>
        </div>
      )}
    </div>
  );
}
