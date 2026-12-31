import { Folders, ShieldCheck, Trash2, FolderSearch, CheckCircle2 } from "lucide-react";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { useAppStore } from "../store/useAppStore";

export function DuplicateFoldersView() {
  const { result, markedIds, markDuplicateFolderPaths } = useAppStore();
  if (!result) return null;

  const groups = result.duplicateFolders ?? [];

  // Map path -> item.id to show how many files in each folder are currently marked
  const pathToId = new Map<string, string>();
  for (const g of result.groups) {
    for (const item of g.items) {
      pathToId.set(item.path, item.id);
    }
  }

  return (
    <div className="flex-1 overflow-y-auto p-6 pb-24">
      <div className="max-w-5xl mx-auto space-y-5">
        <div>
          <h2 className="text-lg font-semibold flex items-center gap-2">
            <Folders className="w-5 h-5" style={{ color: "var(--exact-fg)" }} />
            Identical Duplicate Folders
          </h2>
          <p className="text-xs mt-0.5" style={{ color: "var(--text-secondary)" }}>
            Directories whose exact file contents are 100% identical. Mark a redundant folder in
            one click—enable “Remove empty folders” in Review & Clean to sweep empty shells cleanly.
          </p>
        </div>

        {groups.length === 0 ? (
          <div
            className="rounded-2xl border p-12 text-center"
            style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
          >
            <CheckCircle2 className="w-10 h-10 mx-auto mb-2.5" style={{ color: "var(--keep-fg)" }} />
            <div className="text-sm font-medium">No 100% identical duplicate folders found</div>
            <p className="text-xs mt-1" style={{ color: "var(--text-secondary)" }}>
              Individual file duplicates are still available under Exact, Compressed, and Similar buckets.
            </p>
          </div>
        ) : (
          <div className="space-y-4">
            {groups.map((fg) => (
              <section
                key={fg.id}
                className="rounded-2xl border overflow-hidden"
                style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
              >
                <div
                  className="px-4 py-3 border-b flex items-center justify-between text-xs"
                  style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                >
                  <div className="flex items-center gap-2.5">
                    <span
                      className="px-2 py-0.5 rounded-md font-semibold"
                      style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
                    >
                      {fg.folders.length} identical folders
                    </span>
                    <span className="tabular-nums font-medium">{fg.fileCount} files each</span>
                    <span style={{ color: "var(--text-muted)" }}>·</span>
                    <span className="tabular-nums font-semibold" style={{ color: "var(--keep-fg)" }}>
                      Save {formatBytes(fg.reclaimableBytes)}
                    </span>
                  </div>
                </div>

                <div className="divide-y" style={{ borderColor: "var(--border-subtle)" }}>
                  {fg.folders.map((entry, idx) => {
                    const markedCount = entry.filePaths.filter((p) => {
                      const id = pathToId.get(p);
                      return id ? !!markedIds[id] : false;
                    }).length;
                    const allMarked = markedCount === entry.filePaths.length && markedCount > 0;

                    return (
                      <div
                        key={entry.folderPath}
                        className="px-4 py-3 flex flex-wrap items-center justify-between gap-3 text-xs"
                        style={{ borderColor: "var(--border-subtle)" }}
                      >
                        <div className="min-w-0 flex-1 space-y-0.5">
                          <div className="flex items-center gap-2">
                            {idx === 0 && (
                              <span
                                className="px-2 py-0.5 rounded text-[10px] font-semibold"
                                style={{ background: "var(--keep-bg)", color: "var(--keep-fg)" }}
                              >
                                Master Copy
                              </span>
                            )}
                            {entry.isProtected && (
                              <span
                                className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10px] font-semibold"
                                style={{ background: "var(--keep-fg)", color: "#fff" }}
                              >
                                <ShieldCheck className="w-3 h-3" />
                                Protected
                              </span>
                            )}
                            <span className="font-semibold truncate">{entry.relPath}</span>
                          </div>
                          <div
                            className="text-[11px] font-mono truncate"
                            style={{ color: "var(--text-muted)" }}
                            title={entry.folderPath}
                          >
                            {entry.folderPath}
                          </div>
                        </div>

                        <div className="flex items-center gap-2 shrink-0">
                          <span className="tabular-nums" style={{ color: "var(--text-secondary)" }}>
                            {formatBytes(fg.folderBytes)}
                          </span>
                          <button
                            type="button"
                            onClick={() => api.revealInFileManager(entry.folderPath)}
                            className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
                            style={{ borderColor: "var(--border-subtle)" }}
                            title="Reveal folder in file manager"
                            aria-label="Reveal folder"
                          >
                            <FolderSearch className="w-3.5 h-3.5" />
                          </button>
                          {!entry.isProtected && (
                            <button
                              type="button"
                              onClick={() => markDuplicateFolderPaths(entry.filePaths)}
                              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold cursor-pointer border"
                              style={
                                allMarked
                                  ? {
                                      background: "var(--delete-bg)",
                                      borderColor: "var(--delete-border)",
                                      color: "var(--delete-fg)",
                                    }
                                  : {
                                      background: "var(--bg-subtle)",
                                      borderColor: "var(--border-strong)",
                                    }
                              }
                            >
                              <Trash2 className="w-3.5 h-3.5" />
                              {allMarked
                                ? `All ${markedCount} Marked`
                                : `Mark Folder (${fg.fileCount})`}
                            </button>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              </section>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
