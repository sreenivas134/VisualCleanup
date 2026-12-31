import { ArchiveRestore, Undo2, Trash2, CheckCircle2 } from "lucide-react";
import { formatBytes, formatRelativeIso } from "../lib/format";
import { useAppStore } from "../store/useAppStore";

export function QuarantineView() {
  const { quarantineBatches, restoreBatch, restoreItem, purgeBatch } = useAppStore();

  return (
    <div className="flex-1 overflow-y-auto p-6 pb-24">
      <div className="max-w-4xl mx-auto space-y-5">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-semibold flex items-center gap-2">
              <ArchiveRestore className="w-5 h-5" style={{ color: "var(--exact-fg)" }} />
              Reversible Quarantine
            </h2>
            <p className="text-xs mt-0.5" style={{ color: "var(--text-secondary)" }}>
              Files moved to Quarantine stay safely recoverable with One-Click Restore until you purge them.
            </p>
          </div>
        </div>

        {quarantineBatches.length === 0 ? (
          <div
            className="rounded-2xl border p-12 text-center"
            style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
          >
            <CheckCircle2 className="w-10 h-10 mx-auto mb-2.5" style={{ color: "var(--text-muted)" }} />
            <div className="text-sm font-medium">Quarantine is empty</div>
            <p className="text-xs mt-1" style={{ color: "var(--text-secondary)" }}>
              Choose “Quarantine” in the Review & Clean drawer when you want reversible one-click restore.
            </p>
          </div>
        ) : (
          <div className="space-y-4">
            {quarantineBatches.map((batch) => (
              <div
                key={batch.batchId}
                className="rounded-2xl border overflow-hidden"
                style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
              >
                <div
                  className="px-4 py-3 border-b flex flex-wrap items-center justify-between gap-3"
                  style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                >
                  <div>
                    <div className="text-xs font-semibold">
                      Batch {batch.batchId.slice(0, 8)} · {formatRelativeIso(batch.createdAt)}
                    </div>
                    <div className="text-[11px] tabular-nums" style={{ color: "var(--text-secondary)" }}>
                      {batch.activeItems} of {batch.totalItems} files in Quarantine ·{" "}
                      {formatBytes(batch.totalBytes)}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    {batch.activeItems > 0 && (
                      <button
                        type="button"
                        onClick={() => restoreBatch(batch.batchId)}
                        className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold border cursor-pointer"
                        style={{
                          background: "var(--keep-bg)",
                          borderColor: "var(--keep-border)",
                          color: "var(--keep-fg)",
                        }}
                      >
                        <Undo2 className="w-3.5 h-3.5" />
                        Restore All
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => purgeBatch(batch.batchId)}
                      className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg text-xs font-semibold border cursor-pointer"
                      style={{
                        background: "var(--delete-bg)",
                        borderColor: "var(--delete-border)",
                        color: "var(--delete-fg)",
                      }}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                      Purge Batch
                    </button>
                  </div>
                </div>

                <div className="divide-y max-h-64 overflow-y-auto" style={{ borderColor: "var(--border-subtle)" }}>
                  {batch.items.map((item) => (
                    <div
                      key={item.id}
                      className="px-4 py-2 text-xs flex items-center justify-between gap-3"
                      style={{ borderColor: "var(--border-subtle)" }}
                    >
                      <span
                        className={`truncate font-mono text-[11px] ${item.restored ? "line-through opacity-50" : ""}`}
                        title={item.originalPath}
                      >
                        {item.originalPath}
                      </span>
                      <div className="flex items-center gap-3 shrink-0">
                        <span className="tabular-nums" style={{ color: "var(--text-secondary)" }}>
                          {formatBytes(item.size)}
                        </span>
                        {item.restored ? (
                          <span className="text-[11px] font-medium" style={{ color: "var(--keep-fg)" }}>
                            Restored
                          </span>
                        ) : (
                          <button
                            type="button"
                            onClick={() => restoreItem(batch.batchId, item.id)}
                            className="text-[11px] font-semibold hover:underline cursor-pointer"
                            style={{ color: "var(--exact-fg)" }}
                          >
                            Restore
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
