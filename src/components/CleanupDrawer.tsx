import { useEffect, useMemo, useRef, useState } from "react";
import {
  X,
  Trash2,
  ArchiveRestore,
  Link2,
  AlertOctagon,
  ShieldAlert,
  CheckCircle2,
  Download,
  Undo2,
  Sparkles,
} from "lucide-react";
import { api, pickAuditExportPath } from "../lib/api";
import { formatBytes } from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import type { DeleteMode } from "../types";

export function CleanupDrawer() {
  const {
    result,
    markedIds,
    markedClutterIds,
    ignoredGroupIds,
    cleanupDrawerOpen,
    deleteMode,
    includeLivePhotoPairs,
    includeSidecars,
    preserveEarliestTimestamp,
    removeEmptyDirs,
    cleaning,
    lastCleanupReport,
    setDeleteMode,
    setIncludeLivePhotoPairs,
    setIncludeSidecars,
    setPreserveEarliestTimestamp,
    setRemoveEmptyDirs,
    toggleItemMarked,
    executeCleanup,
    dismissCleanupReport,
    restoreBatch,
  } = useAppStore();

  const dialogRef = useRef<HTMLDialogElement>(null);
  const [overrideLastCopyGuard, setOverrideLastCopyGuard] = useState(false);
  const [confirmPermanent, setConfirmPermanent] = useState(false);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (cleanupDrawerOpen && !dialog.open) {
      setOverrideLastCopyGuard(false);
      setConfirmPermanent(false);
      dialog.showModal();
    } else if (!cleanupDrawerOpen && dialog.open) {
      dialog.close();
    }
  }, [cleanupDrawerOpen]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    const handleClose = () => {
      dialog.returnValue = "";
      dismissCleanupReport();
    };
    dialog.addEventListener("close", handleClose);
    return () => dialog.removeEventListener("close", handleClose);
  }, [dismissCleanupReport]);

  const summary = useMemo(() => {
    if (!result) {
      return {
        totalCount: 0,
        totalBytes: 0,
        exactCount: 0,
        compressedCount: 0,
        similarCount: 0,
        clutterCount: 0,
        livePhotoCount: 0,
        sidecarCount: 0,
        hasNonExactForHardlink: false,
        allMarkedGroups: [] as { groupId: string; firstItemId: string; name: string }[],
        byFolder: [] as [string, { count: number; bytes: number }][],
      };
    }

    let totalCount = 0;
    let totalBytes = 0;
    let exactCount = 0;
    let compressedCount = 0;
    let similarCount = 0;
    let clutterCount = 0;
    let livePhotoCount = 0;
    let sidecarCount = 0;
    const seenPaths = new Set<string>();
    const allMarkedGroups: { groupId: string; firstItemId: string; name: string }[] = [];
    const folderMap = new Map<string, { count: number; bytes: number }>();

    for (const g of result.groups) {
      if (ignoredGroupIds[g.id]) continue;
      const markedInGroup = g.items.filter((i) => !!markedIds[i.id] && !i.isProtected);
      if (markedInGroup.length === 0) continue;

      if (markedInGroup.length === g.items.length) {
        allMarkedGroups.push({
          groupId: g.id,
          firstItemId: g.items[0].id,
          name: g.items[0].fileName,
        });
      }

      for (const item of markedInGroup) {
        if (!seenPaths.add(item.path)) continue;
        totalCount += 1;
        totalBytes += item.size;
        if (g.matchKind === "exact") exactCount += 1;
        else if (g.matchKind === "compressed") compressedCount += 1;
        else similarCount += 1;
        if (item.livePhotoPairPath) livePhotoCount += 1;
        sidecarCount += (item.sidecarPaths ?? []).filter(
          (p) => !p.toLowerCase().endsWith(".mov")
        ).length;

        const folder = item.parentRel || "(Root Folder)";
        const prev = folderMap.get(folder) ?? { count: 0, bytes: 0 };
        prev.count += 1;
        prev.bytes += item.size;
        folderMap.set(folder, prev);
      }
    }

    for (const c of result.clutterItems ?? []) {
      if (!markedClutterIds[c.id] || c.isProtected || !seenPaths.add(c.path)) continue;
      totalCount += 1;
      clutterCount += 1;
      totalBytes += c.size;
      sidecarCount += (c.sidecarPaths ?? []).length;

      const folder = c.parentRel || "(Root Folder)";
      const prev = folderMap.get(folder) ?? { count: 0, bytes: 0 };
      prev.count += 1;
      prev.bytes += c.size;
      folderMap.set(folder, prev);
    }

    const byFolder = Array.from(folderMap.entries()).sort((a, b) => b[1].bytes - a[1].bytes);

    return {
      totalCount,
      totalBytes,
      exactCount,
      compressedCount,
      similarCount,
      clutterCount,
      livePhotoCount,
      sidecarCount,
      hasNonExactForHardlink: compressedCount > 0 || similarCount > 0 || clutterCount > 0,
      allMarkedGroups,
      byFolder,
    };
  }, [result, markedIds, markedClutterIds, ignoredGroupIds]);

  const handleProtectAllOriginals = () => {
    for (const g of summary.allMarkedGroups) {
      toggleItemMarked(g.firstItemId);
    }
  };

  const handleExportAudit = async () => {
    if (!lastCleanupReport) return;
    const outPath = await pickAuditExportPath(
      `visualcleanup-audit-${lastCleanupReport.batchId.slice(0, 8)}.csv`
    );
    if (!outPath) return;

    if (outPath.endsWith(".json")) {
      await api.saveTextFile(outPath, JSON.stringify(lastCleanupReport, null, 2));
    } else {
      const header = "path,status,bytes_freed,quarantined_to,error\n";
      const rows = lastCleanupReport.outcomes
        .map(
          (o) =>
            `"${o.path.replace(/"/g, '""')}",${o.success ? "OK" : "FAILED"},${o.bytesFreed},"${(o.quarantinedTo ?? "").replace(/"/g, '""')}","${(o.error ?? "").replace(/"/g, '""')}"`
        )
        .join("\n");
      await api.saveTextFile(outPath, header + rows);
    }
  };

  const blockedByLastCopy = summary.allMarkedGroups.length > 0 && !overrideLastCopyGuard;
  const blockedByPermanent = deleteMode === "permanent" && !confirmPermanent;
  const canExecute = summary.totalCount > 0 && !cleaning && !blockedByLastCopy && !blockedByPermanent;

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="cleanup-drawer-title"
      className="w-full max-w-2xl m-auto rounded-2xl overflow-hidden shadow-2xl"
    >
      <div
        className="border rounded-2xl flex flex-col max-h-[88vh] overflow-hidden"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-strong)" }}
      >
        <div
          className="px-6 py-4 border-b flex items-center justify-between"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <h1 id="cleanup-drawer-title" className="text-base font-semibold">
            {lastCleanupReport ? "Cleanup Complete" : "Review & Clean Duplicates"}
          </h1>
          <button
            type="button"
            onClick={() => dialogRef.current?.close()}
            aria-label="Close cleanup dialog"
            className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {lastCleanupReport ? (
          <div className="p-6 overflow-y-auto space-y-5">
            <div
              className="rounded-2xl p-6 text-center border space-y-2"
              style={{ background: "var(--keep-bg)", borderColor: "var(--keep-border)" }}
            >
              <CheckCircle2 className="w-11 h-11 mx-auto" style={{ color: "var(--keep-fg)" }} />
              <div className="text-3xl font-bold tabular-nums" style={{ color: "var(--keep-fg)" }}>
                {formatBytes(lastCleanupReport.bytesFreed)} freed
              </div>
              <p className="text-xs" style={{ color: "var(--text-secondary)" }}>
                {lastCleanupReport.succeeded} files{" "}
                {lastCleanupReport.mode === "trash"
                  ? "moved to OS Trash"
                  : lastCleanupReport.mode === "quarantine"
                    ? "moved to Reversible Quarantine"
                    : lastCleanupReport.mode === "hardlink"
                      ? "deduplicated via Hardlinks (both paths kept)"
                      : "deleted permanently"}
                {lastCleanupReport.emptyDirsRemoved > 0
                  ? ` · ${lastCleanupReport.emptyDirsRemoved} empty folder(s) pruned`
                  : ""}
                {lastCleanupReport.timestampsPreserved > 0
                  ? ` · ${lastCleanupReport.timestampsPreserved} earliest timestamp(s) preserved`
                  : ""}
                {lastCleanupReport.failed > 0 ? ` · ${lastCleanupReport.failed} skipped for safety` : ""}
              </p>
            </div>

            {lastCleanupReport.failed > 0 && (
              <div
                className="rounded-xl p-3.5 border space-y-1.5 text-xs"
                style={{ background: "var(--delete-bg)", borderColor: "var(--delete-border)" }}
              >
                <div className="font-semibold" style={{ color: "var(--delete-fg)" }}>
                  Skipped Files (Safety Guards)
                </div>
                <div className="max-h-32 overflow-y-auto space-y-1">
                  {lastCleanupReport.outcomes
                    .filter((o) => !o.success)
                    .map((o) => (
                      <div key={o.path} className="truncate">
                        <strong>{o.path}:</strong> {o.error}
                      </div>
                    ))}
                </div>
              </div>
            )}

            <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleExportAudit}
                  className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl text-xs font-medium border cursor-pointer"
                  style={{ borderColor: "var(--border-strong)" }}
                >
                  <Download className="w-3.5 h-3.5" />
                  Export Audit Log
                </button>
                {lastCleanupReport.mode === "quarantine" && lastCleanupReport.succeeded > 0 && (
                  <button
                    type="button"
                    onClick={async () => {
                      await restoreBatch(lastCleanupReport.batchId);
                      dismissCleanupReport();
                    }}
                    className="inline-flex items-center gap-1.5 px-3.5 py-2 rounded-xl text-xs font-semibold border cursor-pointer"
                    style={{
                      background: "var(--exact-bg)",
                      borderColor: "var(--exact-border)",
                      color: "var(--exact-fg)",
                    }}
                  >
                    <Undo2 className="w-3.5 h-3.5" />
                    Undo & Restore All
                  </button>
                )}
              </div>

              <button
                type="button"
                autoFocus
                onClick={() => dialogRef.current?.close()}
                className="px-5 py-2 rounded-xl text-xs font-semibold text-white cursor-pointer"
                style={{ background: "var(--accent)" }}
              >
                Done
              </button>
            </div>
          </div>
        ) : (
          <div className="p-6 overflow-y-auto space-y-5">
            {/* Summary Metrics */}
            <div className="grid grid-cols-5 gap-2.5 tabular-nums">
              <div
                className="p-3.5 rounded-xl border col-span-2"
                style={{ background: "var(--keep-bg)", borderColor: "var(--keep-border)" }}
              >
                <div className="text-[11px] font-medium" style={{ color: "var(--keep-fg)" }}>
                  Space to Reclaim
                </div>
                <div className="text-2xl font-bold" style={{ color: "var(--keep-fg)" }}>
                  {formatBytes(summary.totalBytes)}
                </div>
                <div className="text-[11px]" style={{ color: "var(--text-secondary)" }}>
                  {summary.totalCount} items selected
                </div>
              </div>
              <div
                className="p-3 rounded-xl border"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Exact
                </div>
                <div className="text-lg font-bold" style={{ color: "var(--exact-fg)" }}>
                  {summary.exactCount}
                </div>
              </div>
              <div
                className="p-3 rounded-xl border"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Compressed
                </div>
                <div className="text-lg font-bold" style={{ color: "var(--compressed-fg)" }}>
                  {summary.compressedCount}
                </div>
              </div>
              <div
                className="p-3 rounded-xl border"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                  Clutter
                </div>
                <div className="text-lg font-bold" style={{ color: "var(--brand-orbit)" }}>
                  {summary.clutterCount + summary.similarCount}
                </div>
              </div>
            </div>

            {/* Last-Copy Protection Warning */}
            {summary.allMarkedGroups.length > 0 && (
              <div
                className="rounded-xl p-4 border space-y-2.5"
                style={{ background: "var(--delete-bg)", borderColor: "var(--delete-border)" }}
              >
                <div className="flex items-start gap-2.5">
                  <ShieldAlert className="w-5 h-5 shrink-0 mt-0.5" style={{ color: "var(--delete-fg)" }} />
                  <div className="text-xs space-y-1">
                    <div className="font-semibold" style={{ color: "var(--delete-fg)" }}>
                      Last-Copy Protection Triggered ({summary.allMarkedGroups.length} group
                      {summary.allMarkedGroups.length > 1 ? "s" : ""})
                    </div>
                    <p style={{ color: "var(--text-secondary)" }}>
                      Every copy in {summary.allMarkedGroups.length} group(s) is marked for
                      deletion (e.g. <strong>{summary.allMarkedGroups[0].name}</strong>).
                    </p>
                  </div>
                </div>
                <div className="flex items-center justify-between gap-3 pt-1">
                  <button
                    type="button"
                    onClick={handleProtectAllOriginals}
                    className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold text-white cursor-pointer"
                    style={{ background: "var(--keep-fg)" }}
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    Keep 1 Original in Each Group
                  </button>
                  <label className="inline-flex items-center gap-1.5 text-[11px] cursor-pointer">
                    <input
                      type="checkbox"
                      checked={overrideLastCopyGuard}
                      onChange={(e) => setOverrideLastCopyGuard(e.target.checked)}
                    />
                    Override guard
                  </label>
                </div>
              </div>
            )}

            {/* 4 Deletion Modes */}
            <div className="space-y-2">
              <div className="text-xs font-semibold">Cleanup Method</div>
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-2">
                {(
                  [
                    {
                      mode: "trash" as DeleteMode,
                      title: "OS Trash",
                      desc: "Native Trash / Recycle Bin",
                      icon: Trash2,
                    },
                    {
                      mode: "quarantine" as DeleteMode,
                      title: "Quarantine",
                      desc: "One-Click Restore staging",
                      icon: ArchiveRestore,
                    },
                    {
                      mode: "hardlink" as DeleteMode,
                      title: "Hardlink",
                      desc: "Free space, keep all paths",
                      icon: Link2,
                    },
                    {
                      mode: "permanent" as DeleteMode,
                      title: "Permanent",
                      desc: "Erase immediately",
                      icon: AlertOctagon,
                    },
                  ] as const
                ).map((opt) => {
                  const selected = deleteMode === opt.mode;
                  return (
                    <button
                      key={opt.mode}
                      type="button"
                      onClick={() => {
                        setDeleteMode(opt.mode);
                        setConfirmPermanent(false);
                      }}
                      className="text-left p-2.5 rounded-xl border cursor-pointer transition-all"
                      style={{
                        background: selected
                          ? opt.mode === "permanent"
                            ? "var(--delete-bg)"
                            : "var(--exact-bg)"
                          : "var(--bg-subtle)",
                        borderColor: selected
                          ? opt.mode === "permanent"
                            ? "var(--delete-border)"
                            : "var(--exact-border)"
                          : "var(--border-subtle)",
                      }}
                    >
                      <opt.icon
                        className="w-4 h-4 mb-1"
                        style={{
                          color:
                            opt.mode === "permanent" ? "var(--delete-fg)" : "var(--exact-fg)",
                        }}
                      />
                      <div className="text-xs font-semibold">{opt.title}</div>
                      <div className="text-[10px] mt-0.5 leading-snug" style={{ color: "var(--text-secondary)" }}>
                        {opt.desc}
                      </div>
                    </button>
                  );
                })}
              </div>

              {deleteMode === "hardlink" && summary.hasNonExactForHardlink && (
                <p className="text-[11px]" style={{ color: "var(--compressed-fg)" }}>
                  Note: Hardlinks replace duplicate files with links to their group&apos;s Original on the same volume (standalone Clutter items without an Original are safely skipped).
                </p>
              )}
            </div>

            {/* Smart Post-Processing Checkboxes */}
            <div
              className="rounded-xl p-3.5 border space-y-2 text-xs"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
            >
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={preserveEarliestTimestamp}
                  onChange={(e) => setPreserveEarliestTimestamp(e.target.checked)}
                />
                <span>
                  <strong>Preserve earliest timestamp</strong> (copy older modified date to kept
                  Original before deleting)
                </span>
              </label>
              <label className="flex items-center gap-2 cursor-pointer">
                <input
                  type="checkbox"
                  checked={removeEmptyDirs}
                  onChange={(e) => setRemoveEmptyDirs(e.target.checked)}
                />
                <span>
                  <strong>Remove empty folders</strong> left behind inside scanned directories
                </span>
              </label>
              {summary.sidecarCount > 0 && (
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={includeSidecars}
                    onChange={(e) => setIncludeSidecars(e.target.checked)}
                  />
                  <span>
                    Clean paired Google Takeout <code>.json</code> & Apple <code>.AAE</code>{" "}
                    sidecars ({summary.sidecarCount} linked)
                  </span>
                </label>
              )}
              {summary.livePhotoCount > 0 && (
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={includeLivePhotoPairs}
                    onChange={(e) => setIncludeLivePhotoPairs(e.target.checked)}
                  />
                  <span>
                    Clean paired Apple Live Photo <code>.MOV</code> clips ({summary.livePhotoCount}{" "}
                    linked)
                  </span>
                </label>
              )}
            </div>

            {deleteMode === "permanent" && (
              <label
                className="flex items-center gap-2 p-3 rounded-xl border text-xs cursor-pointer"
                style={{
                  background: "var(--delete-bg)",
                  borderColor: "var(--delete-border)",
                  color: "var(--delete-fg)",
                }}
              >
                <input
                  type="checkbox"
                  checked={confirmPermanent}
                  onChange={(e) => setConfirmPermanent(e.target.checked)}
                />
                I understand these {summary.totalCount} files will be permanently erased and cannot
                be restored.
              </label>
            )}

            {/* Folder Impact Breakdown */}
            <div className="space-y-1.5">
              <div className="text-xs font-semibold">Impact by Folder</div>
              <div
                className="rounded-xl border max-h-32 overflow-y-auto divide-y text-xs"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                {summary.byFolder.map(([folder, info]) => (
                  <div
                    key={folder}
                    className="px-3 py-2 flex items-center justify-between gap-2"
                    style={{ borderColor: "var(--border-subtle)" }}
                  >
                    <span className="truncate font-medium" title={folder}>
                      {folder}
                    </span>
                    <span className="tabular-nums shrink-0" style={{ color: "var(--text-secondary)" }}>
                      {info.count} files · <strong>{formatBytes(info.bytes)}</strong>
                    </span>
                  </div>
                ))}
              </div>
            </div>

            {/* Footer Controls — Cancel has autofocus for destructive safety */}
            <div
              className="flex items-center justify-end gap-2.5 pt-2 border-t"
              style={{ borderColor: "var(--border-subtle)" }}
            >
              <button
                type="button"
                autoFocus
                onClick={() => dialogRef.current?.close()}
                className="px-4 py-2 rounded-xl text-xs font-semibold border cursor-pointer"
                style={{ borderColor: "var(--border-strong)" }}
              >
                Cancel
              </button>
              <button
                type="button"
                disabled={!canExecute}
                onClick={executeCleanup}
                className="px-5 py-2 rounded-xl text-xs font-semibold text-white cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed inline-flex items-center gap-1.5"
                style={{
                  background:
                    deleteMode === "permanent" ? "var(--delete-fg)" : "var(--accent)",
                }}
              >
                {deleteMode === "hardlink" ? (
                  <Link2 className="w-3.5 h-3.5" />
                ) : (
                  <Trash2 className="w-3.5 h-3.5" />
                )}
                {cleaning
                  ? "Cleaning…"
                  : deleteMode === "trash"
                    ? `Move ${summary.totalCount} to Trash`
                    : deleteMode === "quarantine"
                      ? `Move ${summary.totalCount} to Quarantine`
                      : deleteMode === "hardlink"
                        ? `Hardlink ${summary.totalCount} Files`
                        : `Delete ${summary.totalCount} Permanently`}
              </button>
            </div>
          </div>
        )}
      </div>
    </dialog>
  );
}
