import { useState } from "react";
import {
  FolderPlus,
  Sparkles,
  Layers,
  ScanSearch,
  ShieldCheck,
  Shield,
  Clock,
  X,
  Play,
  Film,
  CheckCircle2,
  AlertTriangle,
  ArchiveRestore,
  SlidersHorizontal,
  CloudOff,
  Flame,
  Coffee,
  Timer,
} from "lucide-react";
import { pickFolders } from "../lib/api";
import { formatBytes, formatEta, formatRelativeIso, shortFolderName } from "../lib/format";
import { useAppStore } from "../store/useAppStore";
import { BrandLogo } from "./BrandLogo";

export function HomeDropzone() {
  const {
    env,
    config,
    scanning,
    progress,
    error,
    savedSessions,
    quarantineBatches,
    addRoots,
    removeRoot,
    toggleProtectedRoot,
    updateConfig,
    runScan,
    cancelScan,
    openSavedSession,
    removeSavedSession,
    setActiveBucket,
  } = useAppStore();

  const [prefInput, setPrefInput] = useState(config.preferredFolders.join(", "));
  const [excludeInput, setExcludeInput] = useState(config.excludePatterns.join(", "));
  const [showAdvanced, setShowAdvanced] = useState(false);

  const activeQuarantineCount = quarantineBatches.reduce((sum, b) => sum + b.activeItems, 0);

  const handlePickFolders = async () => {
    const picked = await pickFolders();
    if (picked.length > 0) {
      addRoots(picked);
    }
  };

  const handlePrefChange = (val: string) => {
    setPrefInput(val);
    updateConfig({
      preferredFolders: val
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
    });
  };

  const handleExcludeChange = (val: string) => {
    setExcludeInput(val);
    updateConfig({
      excludePatterns: val
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
    });
  };

  if (scanning && progress) {
    return (
      <div className="flex flex-1 items-center justify-center p-8 overflow-y-auto">
        <div
          className="w-full max-w-2xl rounded-2xl p-8 border shadow-xl"
          style={{
            background: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <div className="flex items-center justify-between mb-6">
            <div className="flex items-center gap-3">
              <div
                className="w-10 h-10 rounded-xl flex items-center justify-center animate-pulse"
                style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
              >
                <ScanSearch className="w-5 h-5" />
              </div>
              <div>
                <h2 className="text-lg font-semibold">Scanning your library</h2>
                <p className="text-sm" style={{ color: "var(--text-secondary)" }}>
                  {progress.message}
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={cancelScan}
              className="px-3.5 py-1.5 rounded-lg text-sm font-medium border cursor-pointer transition-colors hover:opacity-90"
              style={{
                borderColor: "var(--border-strong)",
                color: "var(--text-secondary)",
              }}
            >
              Cancel
            </button>
          </div>

          {/* Progress Header with Live Percentage, ETA & Speed */}
          <div className="flex items-center justify-between text-xs mb-2 tabular-nums">
            <span className="font-semibold">
              {Math.round(progress.percent)}%
              {progress.phaseTotal > 0
                ? ` · ${progress.phaseCompleted.toLocaleString()} / ${progress.phaseTotal.toLocaleString()}`
                : ""}
            </span>
            <span className="inline-flex items-center gap-3" style={{ color: "var(--text-secondary)" }}>
              {progress.itemsPerSec != null && progress.itemsPerSec > 0 && (
                <span>{progress.itemsPerSec.toFixed(1)} files/s</span>
              )}
              <span
                className="inline-flex items-center gap-1 font-semibold"
                style={{ color: "var(--brand-orbit)" }}
              >
                <Timer className="w-3.5 h-3.5" />
                {formatEta(progress.etaSeconds)}
              </span>
            </span>
          </div>

          <div
            className="h-2.5 w-full rounded-full overflow-hidden mb-3"
            style={{ background: "var(--bg-elevated)" }}
          >
            <div
              className="h-full rounded-full transition-all duration-200"
              style={{
                width: `${Math.max(4, Math.min(100, progress.percent))}%`,
                background: "linear-gradient(90deg, var(--accent), var(--compressed-fg))",
              }}
            />
          </div>

          {progress.currentItem && (
            <div
              className="text-[11px] font-mono truncate mb-5"
              style={{ color: "var(--text-muted)" }}
              title={progress.currentItem}
            >
              Analyzing: {progress.currentItem}
            </div>
          )}

          <div className="grid grid-cols-4 gap-3 tabular-nums">
            <div
              className="rounded-xl p-3.5 border"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
            >
              <div className="text-xs mb-1" style={{ color: "var(--text-secondary)" }}>
                Files Found
              </div>
              <div className="text-xl font-semibold">
                {progress.filesDiscovered.toLocaleString()}
              </div>
            </div>
            <div
              className="rounded-xl p-3.5 border"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
            >
              <div className="text-xs mb-1" style={{ color: "var(--text-secondary)" }}>
                Folders
              </div>
              <div className="text-xl font-semibold">
                {progress.foldersScanned.toLocaleString()}
              </div>
            </div>
            <div
              className="rounded-xl p-3.5 border"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
            >
              <div className="text-xs mb-1" style={{ color: "var(--text-secondary)" }}>
                Groups Found
              </div>
              <div className="text-xl font-semibold" style={{ color: "var(--exact-fg)" }}>
                {progress.groupsFound.toLocaleString()}
              </div>
            </div>
            <div
              className="rounded-xl p-3.5 border"
              style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
            >
              <div className="text-xs mb-1" style={{ color: "var(--text-secondary)" }}>
                Reclaimable
              </div>
              <div className="text-xl font-semibold" style={{ color: "var(--keep-fg)" }}>
                {formatBytes(progress.reclaimableBytes)}
              </div>
            </div>
          </div>

          <div className="mt-5 flex flex-wrap items-center justify-between gap-2 text-xs">
            <span className="flex items-center gap-2" style={{ color: "var(--text-muted)" }}>
              <ShieldCheck className="w-4 h-4 shrink-0" style={{ color: "var(--keep-fg)" }} />
              Read-only scan — no files modified until you confirm.
            </span>
            {progress.awakeLockActive && (
              <span
                className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-full text-[11px] font-medium border"
                style={{
                  background: "var(--keep-bg)",
                  borderColor: "var(--keep-border)",
                  color: "var(--keep-fg)",
                }}
              >
                <Coffee className="w-3.5 h-3.5" />
                System sleep paused while scanning
              </span>
            )}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-y-auto p-8">
      <div className="max-w-4xl mx-auto space-y-6">
        {/* Hero Header */}
        <div className="text-center space-y-2.5 pt-2">
          <div className="flex justify-center mb-1">
            <BrandLogo size="lg" showWordmark={false} />
          </div>
          <div
            className="inline-flex items-center gap-2 px-3 py-1 rounded-full text-xs font-medium border"
            style={{
              background: "var(--exact-bg)",
              borderColor: "var(--exact-border)",
              color: "var(--brand-orbit)",
            }}
          >
            <Sparkles className="w-3.5 h-3.5" />
            Exact · Compressed (SSIM Verified) · Similar & Mobile Clutter Cleaner
          </div>
          <h1 className="text-3xl font-bold tracking-tight">
            Clean up duplicate photos, videos & files safely
          </h1>
          <p className="text-sm max-w-xl mx-auto" style={{ color: "var(--text-secondary)" }}>
            Select any phone backup, DCIM folder, SD card, or WhatsApp export. Lock master folders
            as Protected so your archive stays untouched while cleaning duplicates.
          </p>
        </div>

        {/* Main Folder Selection Card */}
        <div
          className="rounded-2xl border p-6 shadow-sm space-y-5"
          style={{
            background: "var(--bg-surface)",
            borderColor: "var(--border-subtle)",
          }}
        >
          <div
            className="rounded-xl border-2 border-dashed p-6 text-center transition-colors"
            style={{
              borderColor:
                config.roots.length > 0 ? "var(--exact-border)" : "var(--border-strong)",
              background: "var(--bg-subtle)",
            }}
          >
            <div
              className="w-11 h-11 rounded-2xl mx-auto mb-3 flex items-center justify-center"
              style={{ background: "var(--exact-bg)", color: "var(--exact-fg)" }}
            >
              <FolderPlus className="w-5 h-5" />
            </div>
            <h2 className="text-base font-semibold mb-1">
              {config.roots.length === 0
                ? "Choose folders to scan"
                : `${config.roots.length} folder${config.roots.length > 1 ? "s" : ""} selected`}
            </h2>
            <p className="text-xs mb-4" style={{ color: "var(--text-secondary)" }}>
              Click the shield icon on any folder to lock it as a{" "}
              <strong>Protected Master</strong> (never modified or deleted).
            </p>
            <button
              type="button"
              onClick={handlePickFolders}
              className="inline-flex items-center gap-2 px-4 py-2 rounded-xl text-sm font-medium text-white cursor-pointer transition-opacity hover:opacity-90"
              style={{ background: "var(--accent)" }}
            >
              <FolderPlus className="w-4 h-4" />
              {config.roots.length === 0 ? "Browse Folders…" : "Add Another Folder…"}
            </button>

            {config.roots.length > 0 && (
              <div className="mt-5 space-y-2 max-w-2xl mx-auto text-left">
                {config.roots.map((root) => {
                  const isProtected = config.protectedRoots.includes(root);
                  return (
                    <div
                      key={root}
                      className="flex items-center justify-between gap-2 px-3 py-2 rounded-xl text-xs border"
                      style={{
                        background: isProtected ? "var(--keep-bg)" : "var(--bg-surface)",
                        borderColor: isProtected ? "var(--keep-border)" : "var(--border-strong)",
                      }}
                    >
                      <div className="min-w-0 flex items-center gap-2">
                        <button
                          type="button"
                          onClick={() => toggleProtectedRoot(root)}
                          className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-semibold border cursor-pointer shrink-0 transition-colors"
                          style={
                            isProtected
                              ? {
                                  background: "var(--keep-fg)",
                                  borderColor: "transparent",
                                  color: "#fff",
                                }
                              : {
                                  background: "var(--bg-subtle)",
                                  borderColor: "var(--border-strong)",
                                  color: "var(--text-secondary)",
                                }
                          }
                          title={
                            isProtected
                              ? "Protected Master: files here can never be deleted (click to unlock)"
                              : "Click to mark as Protected Master folder"
                          }
                        >
                          {isProtected ? (
                            <>
                              <ShieldCheck className="w-3 h-3" />
                              Protected
                            </>
                          ) : (
                            <>
                              <Shield className="w-3 h-3" />
                              Cleanable
                            </>
                          )}
                        </button>
                        <span className="font-semibold truncate">{shortFolderName(root)}</span>
                        <span
                          className="truncate hidden sm:inline"
                          style={{ color: "var(--text-muted)" }}
                          title={root}
                        >
                          {root}
                        </span>
                      </div>
                      <button
                        type="button"
                        onClick={() => removeRoot(root)}
                        aria-label={`Remove ${root}`}
                        className="p-1 rounded hover:opacity-75 cursor-pointer shrink-0"
                        style={{ color: "var(--text-secondary)" }}
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  );
                })}

                {config.roots.length > 1 && (
                  <label className="flex items-center gap-2 pt-1.5 px-1 text-xs cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.compareAcrossRootsOnly}
                      onChange={(e) =>
                        updateConfig({ compareAcrossRootsOnly: e.target.checked })
                      }
                    />
                    <span>
                      <strong>Compare across folders only</strong> (Find Externally — hide internal
                      duplicates inside a single folder)
                    </span>
                  </label>
                )}
              </div>
            )}
          </div>

          {/* Scan Mode Options */}
          <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
            <label
              className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
              style={{
                background: config.includeCompressed ? "var(--compressed-bg)" : "var(--bg-subtle)",
                borderColor: config.includeCompressed
                  ? "var(--compressed-border)"
                  : "var(--border-subtle)",
              }}
            >
              <input
                type="checkbox"
                checked={config.includeCompressed}
                onChange={(e) => updateConfig({ includeCompressed: e.target.checked })}
                className="mt-0.5 accent-amber-500"
              />
              <div>
                <div className="text-xs font-semibold">Detect & Tag Compressed</div>
                <div className="text-[11px] mt-0.5" style={{ color: "var(--text-secondary)" }}>
                  SSIM-verified WhatsApp/re-encoded photos & trimmed/compressed videos.
                </div>
              </div>
            </label>

            <label
              className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
              style={{
                background: config.includeSimilar ? "var(--similar-bg)" : "var(--bg-subtle)",
                borderColor: config.includeSimilar
                  ? "var(--similar-border)"
                  : "var(--border-subtle)",
              }}
            >
              <input
                type="checkbox"
                checked={config.includeSimilar}
                onChange={(e) => updateConfig({ includeSimilar: e.target.checked })}
                className="mt-0.5 accent-sky-500"
              />
              <div>
                <div className="text-xs font-semibold">Similar, Bursts & Sharpness</div>
                <div className="text-[11px] mt-0.5" style={{ color: "var(--text-secondary)" }}>
                  Groups burst shots and scores optical focus sharpness automatically.
                </div>
              </div>
            </label>

            <label
              className="flex items-start gap-3 p-3.5 rounded-xl border cursor-pointer"
              style={{
                background: config.scanClutter ? "var(--exact-bg)" : "var(--bg-subtle)",
                borderColor: config.scanClutter ? "var(--exact-border)" : "var(--border-subtle)",
              }}
            >
              <input
                type="checkbox"
                checked={config.scanClutter}
                onChange={(e) => updateConfig({ scanClutter: e.target.checked })}
                className="mt-0.5 accent-violet-600"
              />
              <div>
                <div className="text-xs font-semibold flex items-center gap-1">
                  <Flame className="w-3.5 h-3.5" style={{ color: "var(--brand-orbit)" }} />
                  Smart Mobile Clutter
                </div>
                <div className="text-[11px] mt-0.5" style={{ color: "var(--text-secondary)" }}>
                  Surfaces old screenshots, blurry photos & top 50 largest space hogs.
                </div>
              </div>
            </label>
          </div>

          {/* Advanced Exclusions & Cloud Guard Toggle */}
          <div>
            <button
              type="button"
              onClick={() => setShowAdvanced((v) => !v)}
              className="inline-flex items-center gap-1.5 text-xs font-medium cursor-pointer hover:underline"
              style={{ color: "var(--text-secondary)" }}
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              {showAdvanced ? "Hide" : "Show"} Advanced Rules, Exclusions & Cloud Guard
            </button>

            {showAdvanced && (
              <div
                className="mt-3 p-4 rounded-xl border grid grid-cols-1 md:grid-cols-2 gap-4 text-xs"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
              >
                <div>
                  <label htmlFor="pref-folders" className="block font-semibold mb-1">
                    Prefer Originals In (comma-separated)
                  </label>
                  <input
                    id="pref-folders"
                    type="text"
                    value={prefInput}
                    onChange={(e) => handlePrefChange(e.target.value)}
                    placeholder="DCIM, Camera, Originals"
                    className="w-full px-2.5 py-1.5 rounded-lg border bg-transparent outline-none"
                    style={{ borderColor: "var(--border-strong)" }}
                  />
                </div>
                <div>
                  <label htmlFor="exclude-pats" className="block font-semibold mb-1">
                    Exclude Patterns / Folders (e.g. *.psd, RAW_Backup)
                  </label>
                  <input
                    id="exclude-pats"
                    type="text"
                    value={excludeInput}
                    onChange={(e) => handleExcludeChange(e.target.value)}
                    placeholder="*.psd, *.ai, RAW_Originals"
                    className="w-full px-2.5 py-1.5 rounded-lg border bg-transparent outline-none"
                    style={{ borderColor: "var(--border-strong)" }}
                  />
                </div>
                <div>
                  <label htmlFor="min-size" className="block font-semibold mb-1">
                    Minimum File Size
                  </label>
                  <select
                    id="min-size"
                    value={config.minFileSizeBytes}
                    onChange={(e) =>
                      updateConfig({ minFileSizeBytes: Number(e.target.value) })
                    }
                    className="w-full px-2.5 py-1.5 rounded-lg border bg-transparent"
                    style={{ borderColor: "var(--border-strong)", background: "var(--bg-surface)" }}
                  >
                    <option value={1}>All non-empty files (&gt; 0 B)</option>
                    <option value={10240}>10 KB or larger</option>
                    <option value={102400}>100 KB or larger</option>
                    <option value={1048576}>1 MB or larger</option>
                    <option value={10485760}>10 MB or larger</option>
                  </select>
                </div>
                <div className="flex items-center">
                  <label className="flex items-start gap-2.5 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={config.skipCloudPlaceholders}
                      onChange={(e) =>
                        updateConfig({ skipCloudPlaceholders: e.target.checked })
                      }
                      className="mt-0.5"
                    />
                    <span>
                      <span className="font-semibold inline-flex items-center gap-1">
                        <CloudOff className="w-3.5 h-3.5" style={{ color: "var(--keep-fg)" }} />
                        Skip iCloud / OneDrive placeholders
                      </span>
                      <span className="block text-[11px]" style={{ color: "var(--text-secondary)" }}>
                        Prevents triggering unwanted cloud downloads during scans.
                      </span>
                    </span>
                  </label>
                </div>
              </div>
            )}
          </div>

          {error && (
            <div
              className="rounded-xl p-3 text-xs flex items-center gap-2 border"
              style={{
                background: "var(--delete-bg)",
                borderColor: "var(--delete-border)",
                color: "var(--delete-fg)",
              }}
            >
              <AlertTriangle className="w-4 h-4 shrink-0" />
              {error}
            </div>
          )}

          {/* Footer Action Row */}
          <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
            <div className="flex items-center gap-4 text-xs" style={{ color: "var(--text-secondary)" }}>
              <span className="inline-flex items-center gap-1.5">
                {env?.ffmpegAvailable ? (
                  <>
                    <CheckCircle2 className="w-3.5 h-3.5" style={{ color: "var(--keep-fg)" }} />
                    FFmpeg ready (HEIC, compressed & trimmed videos enabled)
                  </>
                ) : (
                  <>
                    <Film className="w-3.5 h-3.5" style={{ color: "var(--compressed-fg)" }} />
                    FFmpeg not found (Exact video matches still supported)
                  </>
                )}
              </span>
              {activeQuarantineCount > 0 && (
                <button
                  type="button"
                  onClick={() => setActiveBucket("quarantine")}
                  className="inline-flex items-center gap-1.5 font-medium underline cursor-pointer"
                  style={{ color: "var(--exact-fg)" }}
                >
                  <ArchiveRestore className="w-3.5 h-3.5" />
                  Quarantine ({activeQuarantineCount} recoverable)
                </button>
              )}
            </div>

            <button
              type="button"
              disabled={config.roots.length === 0}
              onClick={runScan}
              className="inline-flex items-center gap-2 px-6 py-2.5 rounded-xl text-sm font-semibold text-white cursor-pointer disabled:opacity-40 disabled:cursor-not-allowed transition-opacity hover:opacity-95 shadow-sm"
              style={{ background: "var(--accent)" }}
            >
              <Play className="w-4 h-4 fill-current" />
              Start Deep Scan
            </button>
          </div>
        </div>

        {/* Saved Sessions */}
        {savedSessions.length > 0 && (
          <div className="space-y-2.5">
            <div className="flex items-center gap-2 text-xs font-semibold uppercase tracking-wider" style={{ color: "var(--text-muted)" }}>
              <Clock className="w-3.5 h-3.5" />
              Recent Sessions (Instant Resume)
            </div>
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {savedSessions.map((sess) => {
                const label = sess.roots.map(shortFolderName).join(" + ");
                return (
                  <div
                    key={sess.scanId}
                    className="group rounded-xl border transition-colors flex items-stretch overflow-hidden"
                    style={{
                      background: "var(--bg-surface)",
                      borderColor: "var(--border-subtle)",
                    }}
                  >
                    <button
                      type="button"
                      onClick={() => openSavedSession(sess.scanId)}
                      className="flex-1 min-w-0 text-left p-4 cursor-pointer flex items-center justify-between gap-3 hover:opacity-90"
                    >
                      <div className="min-w-0">
                        <div className="text-sm font-medium truncate" title={sess.roots.join("\n")}>
                          {label}
                        </div>
                        <div className="text-xs mt-0.5 flex items-center gap-2" style={{ color: "var(--text-secondary)" }}>
                          <span>{formatRelativeIso(sess.createdAt)}</span>
                          <span>·</span>
                          <span className="tabular-nums">{sess.totalGroups} groups</span>
                        </div>
                      </div>
                      <div className="text-right shrink-0">
                        <div className="text-sm font-semibold tabular-nums" style={{ color: "var(--keep-fg)" }}>
                          {formatBytes(sess.reclaimableBytes)}
                        </div>
                        <div className="text-[11px]" style={{ color: "var(--text-muted)" }}>
                          reclaimable
                        </div>
                      </div>
                    </button>
                    <button
                      type="button"
                      onClick={() => removeSavedSession(sess.scanId)}
                      aria-label={`Remove saved session ${label}`}
                      title="Remove from recent sessions"
                      className="px-3 border-l flex items-center justify-center cursor-pointer transition-colors hover:opacity-100 opacity-65"
                      style={{
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      <X className="w-4 h-4" />
                    </button>
                  </div>
                );
              })}
            </div>
          </div>
        )}

        {/* Trust strip */}
        <div className="grid grid-cols-3 gap-3 pt-1">
          {[
            {
              icon: Layers,
              title: "3-Tier Precision + Sharpness",
              desc: "Exact BLAKE3, SSIM-verified Compressed/Trimmed copies, and optical sharpness ranking.",
            },
            {
              icon: ShieldCheck,
              title: "Protected Master Locks",
              desc: "Tag archive folders as Protected so duplicates are only ever cleaned from drop folders.",
            },
            {
              icon: CloudOff,
              title: "Cloud-Safe & Sidecar Aware",
              desc: "Skips iCloud/OneDrive stubs, cleans Takeout .json & .AAE sidecars, and preserves dates.",
            },
          ].map((f) => (
            <div
              key={f.title}
              className="rounded-xl p-4 border"
              style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
            >
              <f.icon className="w-4 h-4 mb-2" style={{ color: "var(--brand-orbit)" }} />
              <div className="text-xs font-semibold mb-1">{f.title}</div>
              <div className="text-[11px] leading-relaxed" style={{ color: "var(--text-secondary)" }}>
                {f.desc}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
