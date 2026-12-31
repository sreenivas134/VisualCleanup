import {
  LayoutDashboard,
  Copy,
  Minimize2,
  Sparkles,
  Images,
  Film,
  FileText,
  Layers,
  FolderOpen,
  Folders,
  Flame,
  ArchiveRestore,
} from "lucide-react";
import { formatBytes } from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import type { ActiveBucket, MediaFilter } from "../types";

export function Sidebar() {
  const {
    result,
    quarantineBatches,
    activeBucket,
    mediaFilter,
    folderFilter,
    setActiveBucket,
    setMediaFilter,
    setFolderFilter,
  } = useAppStore();

  const stats = result?.stats;
  const activeQuarantineCount = quarantineBatches.reduce((sum, b) => sum + b.activeItems, 0);

  const buckets: {
    id: ActiveBucket;
    label: string;
    icon: typeof Copy;
    count?: number;
    bytes?: number;
    accent?: string;
  }[] = [
    {
      id: "overview",
      label: "Overview",
      icon: LayoutDashboard,
      bytes: stats?.totalReclaimableBytes,
      accent: "var(--keep-fg)",
    },
    {
      id: "exact",
      label: "Exact Duplicates",
      icon: Copy,
      count: stats?.exactGroups ?? 0,
      bytes: stats?.exactReclaimableBytes ?? 0,
      accent: "var(--exact-fg)",
    },
    {
      id: "compressed",
      label: "Compressed Copies",
      icon: Minimize2,
      count: stats?.compressedGroups ?? 0,
      bytes: stats?.compressedReclaimableBytes ?? 0,
      accent: "var(--compressed-fg)",
    },
    {
      id: "similar",
      label: "Similar & Bursts",
      icon: Sparkles,
      count: stats?.similarGroups ?? 0,
      bytes: stats?.similarReclaimableBytes ?? 0,
      accent: "var(--similar-fg)",
    },
    {
      id: "folders",
      label: "Duplicate Folders",
      icon: Folders,
      count: stats?.duplicateFolderGroups ?? 0,
      accent: "var(--exact-fg)",
    },
    {
      id: "clutter",
      label: "Smart Clutter",
      icon: Flame,
      count: stats?.clutterItemsCount ?? 0,
      accent: "var(--brand-orbit)",
    },
  ];

  const mediaPills: { id: MediaFilter; label: string; icon: typeof Layers }[] = [
    { id: "all", label: "All", icon: Layers },
    { id: "image", label: "Photos", icon: Images },
    { id: "video", label: "Videos", icon: Film },
    { id: "other", label: "Files", icon: FileText },
  ];

  return (
    <aside
      className="w-60 border-r flex flex-col min-h-0 shrink-0 select-none"
      style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
    >
      <div className="flex-1 overflow-y-auto p-3 pb-24 space-y-5">
        {/* Smart Buckets */}
        <div className="space-y-1">
          <div
            className="px-2.5 text-[10px] font-semibold uppercase tracking-wider mb-1.5"
            style={{ color: "var(--text-muted)" }}
          >
            Smart Buckets
          </div>
          {buckets.map((b) => {
            const active = activeBucket === b.id;
            return (
              <button
                key={b.id}
                type="button"
                onClick={() => setActiveBucket(b.id)}
                className="w-full flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-xs font-medium cursor-pointer transition-colors"
                style={{
                  background: active ? "var(--bg-elevated)" : "transparent",
                  color: active ? "var(--text-primary)" : "var(--text-secondary)",
                }}
              >
                <span className="inline-flex items-center gap-2 min-w-0">
                  <b.icon className="w-4 h-4 shrink-0" style={{ color: b.accent }} />
                  <span className="truncate">{b.label}</span>
                </span>
                <span className="text-[11px] tabular-nums shrink-0 font-semibold" style={{ color: active ? b.accent : "var(--text-muted)" }}>
                  {b.id === "overview"
                    ? formatBytes(b.bytes ?? 0)
                    : `${b.count ?? 0}`}
                </span>
              </button>
            );
          })}
        </div>

        {/* Media Type Filter */}
        {result && (
          <div className="space-y-1.5">
            <div
              className="px-2.5 text-[10px] font-semibold uppercase tracking-wider"
              style={{ color: "var(--text-muted)" }}
            >
              Media Type
            </div>
            <div className="grid grid-cols-2 gap-1.5 px-1">
              {mediaPills.map((m) => {
                const active = mediaFilter === m.id;
                return (
                  <button
                    key={m.id}
                    type="button"
                    onClick={() => {
                      setMediaFilter(m.id);
                      if (activeBucket === "overview" || activeBucket === "quarantine") {
                        setActiveBucket(
                          (stats?.compressedGroups ?? 0) > 0 && m.id !== "other"
                            ? "compressed"
                            : "exact"
                        );
                      }
                    }}
                    className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg text-xs font-medium border cursor-pointer transition-colors"
                    style={{
                      background: active ? "var(--exact-bg)" : "var(--bg-subtle)",
                      borderColor: active ? "var(--exact-border)" : "var(--border-subtle)",
                      color: active ? "var(--exact-fg)" : "var(--text-secondary)",
                    }}
                  >
                    <m.icon className="w-3.5 h-3.5 shrink-0" />
                    {m.label}
                  </button>
                );
              })}
            </div>
          </div>
        )}

        {/* Top Wasted Folders */}
        {result && result.topWastedFolders.length > 0 && (
          <div className="space-y-1">
            <div
              className="px-2.5 text-[10px] font-semibold uppercase tracking-wider mb-1"
              style={{ color: "var(--text-muted)" }}
            >
              Top Wasted Folders
            </div>
            {result.topWastedFolders.slice(0, 7).map((fw) => {
              const active = folderFilter === fw.folderPath;
              return (
                <button
                  key={fw.folderPath}
                  type="button"
                  onClick={() => {
                    setFolderFilter(active ? null : fw.folderPath);
                    if (activeBucket === "overview" || activeBucket === "quarantine") {
                      setActiveBucket((stats?.exactGroups ?? 0) > 0 ? "exact" : "compressed");
                    }
                  }}
                  className="w-full flex items-center justify-between gap-2 px-2.5 py-1.5 rounded-lg text-[11px] cursor-pointer transition-colors"
                  style={{
                    background: active ? "var(--compressed-bg)" : "transparent",
                    color: active ? "var(--compressed-fg)" : "var(--text-secondary)",
                  }}
                  title={fw.folderPath}
                >
                  <span className="inline-flex items-center gap-1.5 min-w-0">
                    <FolderOpen className="w-3.5 h-3.5 shrink-0" />
                    <span className="truncate">{fw.folderPath}</span>
                  </span>
                  <span className="tabular-nums shrink-0 font-medium">
                    {formatBytes(fw.reclaimableBytes)}
                  </span>
                </button>
              );
            })}
          </div>
        )}
      </div>

      {/* Bottom Quarantine Section */}
      <div className="p-3 border-t" style={{ borderColor: "var(--border-subtle)" }}>
        <button
          type="button"
          onClick={() => setActiveBucket("quarantine")}
          className="w-full flex items-center justify-between px-2.5 py-2 rounded-xl text-xs font-medium cursor-pointer transition-colors"
          style={{
            background: activeBucket === "quarantine" ? "var(--bg-elevated)" : "transparent",
            color:
              activeBucket === "quarantine" ? "var(--text-primary)" : "var(--text-secondary)",
          }}
        >
          <span className="inline-flex items-center gap-2">
            <ArchiveRestore className="w-4 h-4" style={{ color: "var(--keep-fg)" }} />
            Quarantine
          </span>
          <span
            className="px-1.5 py-0.5 rounded-md text-[10px] font-semibold tabular-nums"
            style={{
              background: activeQuarantineCount > 0 ? "var(--keep-bg)" : "var(--bg-elevated)",
              color: activeQuarantineCount > 0 ? "var(--keep-fg)" : "var(--text-muted)",
            }}
          >
            {activeQuarantineCount}
          </span>
        </button>
      </div>
    </aside>
  );
}
