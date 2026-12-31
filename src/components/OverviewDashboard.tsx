import {
  Copy,
  Minimize2,
  Images,
  Film,
  FileText,
  FolderOpen,
  ArrowRight,
  Sparkles,
  CheckCircle2,
  CloudOff,
  Folders,
  Flame,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import { useAppStore } from "../store/useAppStore";

export function OverviewDashboard() {
  const { result, setActiveBucket, setMediaFilter, setFolderFilter } = useAppStore();
  if (!result) return null;

  const { stats, topWastedFolders } = result;
  const totalReclaim = Math.max(1, stats.totalReclaimableBytes);
  const exactPct = (stats.exactReclaimableBytes / totalReclaim) * 100;
  const compPct = (stats.compressedReclaimableBytes / totalReclaim) * 100;
  const simPct = (stats.similarReclaimableBytes / totalReclaim) * 100;

  if (result.groups.length === 0) {
    return (
      <div className="flex-1 flex items-center justify-center p-8">
        <div
          className="max-w-md text-center p-8 rounded-2xl border"
          style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
        >
          <CheckCircle2 className="w-12 h-12 mx-auto mb-3" style={{ color: "var(--keep-fg)" }} />
          <h2 className="text-xl font-semibold mb-1">Your library is spotless!</h2>
          <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
            Scanned {stats.totalFilesScanned.toLocaleString()} files across{" "}
            {stats.totalFoldersScanned.toLocaleString()} folders and found no duplicates or
            compressed copies.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-6 pb-24">
      <div className="max-w-5xl mx-auto space-y-6">
        {stats.skippedCloudPlaceholders > 0 && (
          <div
            className="rounded-xl px-4 py-2.5 border flex items-center gap-2.5 text-xs"
            style={{
              background: "var(--keep-bg)",
              borderColor: "var(--keep-border)",
              color: "var(--keep-fg)",
            }}
          >
            <CloudOff className="w-4 h-4 shrink-0" />
            <span>
              <strong>Cloud Stub Guard:</strong> Skipped{" "}
              {stats.skippedCloudPlaceholders.toLocaleString()} cloud-only iCloud/OneDrive
              placeholder files — zero unwanted downloads triggered.
            </span>
          </div>
        )}

        {/* Hero Storage Card */}
        <div
          className="rounded-2xl border p-6"
          style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
        >
          <div className="flex flex-wrap items-end justify-between gap-4 mb-5">
            <div>
              <div className="text-xs font-semibold uppercase tracking-wider mb-1" style={{ color: "var(--text-muted)" }}>
                Reclaimable Storage Summary
              </div>
              <div className="text-4xl font-bold tracking-tight tabular-nums" style={{ color: "var(--keep-fg)" }}>
                {formatBytes(stats.totalReclaimableBytes)}
              </div>
              <div className="text-xs mt-1.5 tabular-nums" style={{ color: "var(--text-secondary)" }}>
                Scanned {stats.totalFilesScanned.toLocaleString()} files (
                {formatBytes(stats.totalBytesScanned)}) across{" "}
                {stats.totalFoldersScanned.toLocaleString()} folders in{" "}
                {(stats.durationMs / 1000).toFixed(1)}s
              </div>
            </div>

            <div className="flex items-center gap-2">
              {stats.compressedGroups > 0 && (
                <button
                  type="button"
                  onClick={() => {
                    setFolderFilter(null);
                    setActiveBucket("compressed");
                  }}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl text-xs font-semibold border cursor-pointer transition-opacity hover:opacity-90"
                  style={{
                    background: "var(--compressed-bg)",
                    borderColor: "var(--compressed-border)",
                    color: "var(--compressed-fg)",
                  }}
                >
                  <Minimize2 className="w-3.5 h-3.5" />
                  Review {stats.compressedGroups} Compressed Groups
                </button>
              )}
              {stats.exactGroups > 0 && (
                <button
                  type="button"
                  onClick={() => {
                    setFolderFilter(null);
                    setActiveBucket("exact");
                  }}
                  className="inline-flex items-center gap-2 px-4 py-2 rounded-xl text-xs font-semibold text-white cursor-pointer transition-opacity hover:opacity-90"
                  style={{ background: "var(--accent)" }}
                >
                  Review {stats.exactGroups} Exact Groups
                  <ArrowRight className="w-3.5 h-3.5" />
                </button>
              )}
            </div>
          </div>

          {/* Segmented Bar */}
          <div
            className="h-3 w-full rounded-full overflow-hidden flex gap-0.5 mb-5"
            style={{ background: "var(--bg-elevated)" }}
          >
            {exactPct > 0 && (
              <div
                style={{ width: `${exactPct}%`, background: "var(--exact-fg)" }}
                title={`Exact: ${formatBytes(stats.exactReclaimableBytes)}`}
              />
            )}
            {compPct > 0 && (
              <div
                style={{ width: `${compPct}%`, background: "var(--compressed-fg)" }}
                title={`Compressed: ${formatBytes(stats.compressedReclaimableBytes)}`}
              />
            )}
            {simPct > 0 && (
              <div
                style={{ width: `${simPct}%`, background: "var(--similar-fg)" }}
                title={`Similar: ${formatBytes(stats.similarReclaimableBytes)}`}
              />
            )}
          </div>

          {/* 3 Smart Bucket Cards */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <button
              type="button"
              onClick={() => {
                setFolderFilter(null);
                setActiveBucket("exact");
              }}
              className="text-left p-4 rounded-xl border cursor-pointer transition-all hover:opacity-95"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--exact-border)" }}
            >
              <div className="flex items-center justify-between mb-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs font-semibold px-2 py-0.5 rounded-md"
                  style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
                >
                  <Copy className="w-3.5 h-3.5" />
                  Exact Duplicates
                </span>
                <ArrowRight className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
              </div>
              <div className="text-2xl font-bold tabular-nums">
                {formatBytes(stats.exactReclaimableBytes)}
              </div>
              <div className="text-xs mt-0.5" style={{ color: "var(--text-secondary)" }}>
                {stats.exactGroups} groups · 100% byte-identical · Pre-marked safely
              </div>
            </button>

            <button
              type="button"
              onClick={() => {
                setFolderFilter(null);
                setActiveBucket("compressed");
              }}
              className="text-left p-4 rounded-xl border cursor-pointer transition-all hover:opacity-95"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--compressed-border)" }}
            >
              <div className="flex items-center justify-between mb-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs font-semibold px-2 py-0.5 rounded-md"
                  style={{ background: "var(--compressed-bg)", color: "var(--compressed-fg)" }}
                >
                  <Minimize2 className="w-3.5 h-3.5" />
                  Compressed Copies
                </span>
                <ArrowRight className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
              </div>
              <div className="text-2xl font-bold tabular-nums">
                {formatBytes(stats.compressedReclaimableBytes)}
              </div>
              <div className="text-xs mt-0.5" style={{ color: "var(--text-secondary)" }}>
                {stats.compressedGroups} groups · SSIM-verified downscaled/re-encoded
              </div>
            </button>

            <button
              type="button"
              onClick={() => {
                setFolderFilter(null);
                setActiveBucket("similar");
              }}
              className="text-left p-4 rounded-xl border cursor-pointer transition-all hover:opacity-95"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--similar-border)" }}
            >
              <div className="flex items-center justify-between mb-2">
                <span
                  className="inline-flex items-center gap-1.5 text-xs font-semibold px-2 py-0.5 rounded-md"
                  style={{ background: "var(--similar-bg)", color: "var(--similar-fg)" }}
                >
                  <Sparkles className="w-3.5 h-3.5" />
                  Similar & Bursts
                </span>
                <ArrowRight className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
              </div>
              <div className="text-2xl font-bold tabular-nums">
                {formatBytes(stats.similarReclaimableBytes)}
              </div>
              <div className="text-xs mt-0.5" style={{ color: "var(--text-secondary)" }}>
                {stats.similarGroups} groups · Ranked by optical sharpness
              </div>
            </button>
          </div>

          {(stats.duplicateFolderGroups > 0 || stats.clutterItemsCount > 0) && (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3 mt-3">
              {stats.duplicateFolderGroups > 0 && (
                <button
                  type="button"
                  onClick={() => setActiveBucket("folders")}
                  className="text-left px-4 py-3 rounded-xl border flex items-center justify-between gap-3 cursor-pointer hover:opacity-95"
                  style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                >
                  <span className="inline-flex items-center gap-2.5 text-xs font-semibold">
                    <Folders className="w-4 h-4" style={{ color: "var(--exact-fg)" }} />
                    {stats.duplicateFolderGroups} Identical Duplicate Folder
                    {stats.duplicateFolderGroups > 1 ? "s" : ""} Found
                  </span>
                  <ArrowRight className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
                </button>
              )}
              {stats.clutterItemsCount > 0 && (
                <button
                  type="button"
                  onClick={() => setActiveBucket("clutter")}
                  className="text-left px-4 py-3 rounded-xl border flex items-center justify-between gap-3 cursor-pointer hover:opacity-95"
                  style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                >
                  <span className="inline-flex items-center gap-2.5 text-xs font-semibold">
                    <Flame className="w-4 h-4" style={{ color: "var(--brand-orbit)" }} />
                    {stats.clutterItemsCount} Smart Clutter Items (Screenshots, Blurry, Space Hogs)
                  </span>
                  <ArrowRight className="w-3.5 h-3.5" style={{ color: "var(--text-muted)" }} />
                </button>
              )}
            </div>
          )}
        </div>

        {/* Bottom 2-Column Breakdown */}
        <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
          {/* Category Breakdown */}
          <div
            className="rounded-2xl border p-5 space-y-3"
            style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
          >
            <h3 className="text-sm font-semibold">Reclaimable by Media Type</h3>
            <div className="space-y-2.5">
              {[
                {
                  key: "image" as const,
                  label: "Photos & Images",
                  bytes: stats.imageReclaimableBytes,
                  icon: Images,
                  color: "var(--compressed-fg)",
                },
                {
                  key: "video" as const,
                  label: "Videos & Clips",
                  bytes: stats.videoReclaimableBytes,
                  icon: Film,
                  color: "var(--exact-fg)",
                },
                {
                  key: "other" as const,
                  label: "Documents & Other Files",
                  bytes: stats.otherReclaimableBytes,
                  icon: FileText,
                  color: "var(--similar-fg)",
                },
              ].map((row) => {
                const pct = Math.min(100, (row.bytes / totalReclaim) * 100);
                return (
                  <button
                    key={row.key}
                    type="button"
                    onClick={() => {
                      setMediaFilter(row.key);
                      setActiveBucket(
                        stats.compressedGroups > 0 && row.key !== "other" ? "compressed" : "exact"
                      );
                    }}
                    className="w-full text-left p-3 rounded-xl border cursor-pointer transition-colors hover:opacity-90"
                    style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                  >
                    <div className="flex items-center justify-between text-xs mb-1.5">
                      <span className="inline-flex items-center gap-2 font-medium">
                        <row.icon className="w-4 h-4" style={{ color: row.color }} />
                        {row.label}
                      </span>
                      <span className="font-semibold tabular-nums">{formatBytes(row.bytes)}</span>
                    </div>
                    <div
                      className="h-1.5 rounded-full overflow-hidden"
                      style={{ background: "var(--bg-elevated)" }}
                    >
                      <div
                        className="h-full rounded-full"
                        style={{ width: `${pct}%`, background: row.color }}
                      />
                    </div>
                  </button>
                );
              })}
            </div>
          </div>

          {/* Top Space-Wasting Folders */}
          <div
            className="rounded-2xl border p-5 space-y-3"
            style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
          >
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold">Top Space-Wasting Folders</h3>
              <span className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                Click to filter
              </span>
            </div>

            {topWastedFolders.length === 0 ? (
              <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
                No folder waste data available.
              </p>
            ) : (
              <div className="space-y-1.5 max-h-60 overflow-y-auto pr-1">
                {topWastedFolders.slice(0, 8).map((fw) => (
                  <button
                    key={fw.folderPath}
                    type="button"
                    onClick={() => {
                      setFolderFilter(fw.folderPath);
                      setActiveBucket(stats.exactGroups > 0 ? "exact" : "compressed");
                    }}
                    className="w-full flex items-center justify-between gap-3 px-3 py-2 rounded-lg text-xs cursor-pointer transition-colors"
                    style={{ background: "var(--bg-subtle)" }}
                  >
                    <span className="inline-flex items-center gap-2 min-w-0">
                      <FolderOpen className="w-3.5 h-3.5 shrink-0" style={{ color: "var(--compressed-fg)" }} />
                      <span className="truncate font-medium" title={fw.folderPath}>
                        {fw.folderPath}
                      </span>
                    </span>
                    <span className="shrink-0 tabular-nums flex items-center gap-2">
                      <span style={{ color: "var(--text-muted)" }}>{fw.duplicateCount} files</span>
                      <span className="font-semibold" style={{ color: "var(--delete-fg)" }}>
                        {formatBytes(fw.reclaimableBytes)}
                      </span>
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
