import { useEffect, useRef, useState } from "react";
import { X, Database, Trash2, Clock, Sun, Moon, Monitor, CheckCircle2, Film } from "lucide-react";
import { formatBytes } from "../lib/format";
import { applyColorScheme, readStoredScheme, type ColorSchemePref } from "../lib/theme";
import { useAppStore } from "../store/useAppStore";

export function SettingsModal({
  onThemeChange,
}: {
  onThemeChange: () => void;
}) {
  const {
    env,
    cacheStats,
    settingsOpen,
    setSettingsOpen,
    refreshCacheStats,
    clearCache,
    clearAllSessions,
    applySessionPolicy,
  } = useAppStore();

  const dialogRef = useRef<HTMLDialogElement>(null);
  const [schemePref, setSchemePref] = useState<ColorSchemePref>(() => readStoredScheme());
  const [maxSessions, setMaxSessions] = useState(12);
  const [maxAgeDays, setMaxAgeDays] = useState<string>("none");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (settingsOpen && !dialog.open) {
      setSchemePref(readStoredScheme());
      setStatusMsg(null);
      void refreshCacheStats();
      dialog.showModal();
    } else if (!settingsOpen && dialog.open) {
      dialog.close();
    }
  }, [settingsOpen, refreshCacheStats]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    const onClose = () => {
      dialog.returnValue = "";
      setSettingsOpen(false);
    };
    dialog.addEventListener("close", onClose);
    return () => dialog.removeEventListener("close", onClose);
  }, [setSettingsOpen]);

  const handleTheme = (pref: ColorSchemePref) => {
    setSchemePref(pref);
    applyColorScheme(pref);
    onThemeChange();
  };

  const handleClearCache = async () => {
    await clearCache();
    setStatusMsg("Cleared fingerprint & thumbnail cache (Quarantine untouched).");
  };

  const handleApplyRetention = async () => {
    const days = maxAgeDays === "none" ? null : Number(maxAgeDays);
    await applySessionPolicy(maxSessions, days);
    setStatusMsg("Session retention policy applied.");
  };

  const handleClearSessions = async () => {
    await clearAllSessions();
    setStatusMsg("Cleared all saved scan sessions.");
  };

  return (
    <dialog
      ref={dialogRef}
      aria-labelledby="settings-dialog-title"
      {...({ closedby: "any" } as Record<string, string>)}
      className="w-full max-w-xl m-auto rounded-2xl overflow-hidden shadow-2xl"
    >
      <div
        className="border rounded-2xl flex flex-col max-h-[85vh] overflow-hidden"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-strong)" }}
      >
        <div
          className="px-6 py-4 border-b flex items-center justify-between"
          style={{ borderColor: "var(--border-subtle)" }}
        >
          <h1 id="settings-dialog-title" className="text-base font-semibold">
            Settings & Cache Manager
          </h1>
          <button
            type="button"
            onClick={() => dialogRef.current?.close()}
            aria-label="Close settings"
            className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
            style={{ borderColor: "var(--border-subtle)" }}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 overflow-y-auto space-y-5 text-xs">
          {/* 3-State Appearance Selector (Modern Web Guidance) */}
          <div className="space-y-2">
            <div className="font-semibold">Appearance</div>
            <div className="grid grid-cols-3 gap-2">
              {(
                [
                  { id: "system" as ColorSchemePref, label: "System", icon: Monitor },
                  { id: "light" as ColorSchemePref, label: "Light", icon: Sun },
                  { id: "dark" as ColorSchemePref, label: "Dark", icon: Moon },
                ] as const
              ).map((opt) => (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => handleTheme(opt.id)}
                  className="py-2 px-3 rounded-xl border flex items-center justify-center gap-2 font-medium cursor-pointer"
                  style={{
                    background: schemePref === opt.id ? "var(--exact-bg)" : "var(--bg-subtle)",
                    borderColor:
                      schemePref === opt.id ? "var(--exact-border)" : "var(--border-subtle)",
                    color: schemePref === opt.id ? "var(--exact-fg)" : "var(--text-secondary)",
                  }}
                >
                  <opt.icon className="w-3.5 h-3.5" />
                  {opt.label}
                </button>
              ))}
            </div>
          </div>

          {/* Recent Sessions Retention Policy */}
          <div
            className="rounded-xl p-4 border space-y-3"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            <div className="font-semibold flex items-center gap-1.5">
              <Clock className="w-4 h-4" style={{ color: "var(--brand-orbit)" }} />
              Recent Sessions Retention
            </div>
            <div className="grid grid-cols-2 gap-3">
              <label className="space-y-1 block">
                <span style={{ color: "var(--text-secondary)" }}>Max saved sessions</span>
                <select
                  value={maxSessions}
                  onChange={(e) => setMaxSessions(Number(e.target.value))}
                  className="w-full px-2.5 py-1.5 rounded-lg border"
                  style={{ borderColor: "var(--border-strong)", background: "var(--bg-surface)" }}
                >
                  <option value={5}>Keep last 5</option>
                  <option value={12}>Keep last 12 (Default)</option>
                  <option value={25}>Keep last 25</option>
                </select>
              </label>
              <label className="space-y-1 block">
                <span style={{ color: "var(--text-secondary)" }}>Max age cutoff</span>
                <select
                  value={maxAgeDays}
                  onChange={(e) => setMaxAgeDays(e.target.value)}
                  className="w-full px-2.5 py-1.5 rounded-lg border"
                  style={{ borderColor: "var(--border-strong)", background: "var(--bg-surface)" }}
                >
                  <option value="none">No time expiry</option>
                  <option value="7">Older than 7 days</option>
                  <option value="30">Older than 30 days</option>
                  <option value="90">Older than 90 days</option>
                </select>
              </label>
            </div>
            <div className="flex items-center justify-between gap-2 pt-1">
              <button
                type="button"
                onClick={handleApplyRetention}
                className="px-3 py-1.5 rounded-lg font-semibold text-white cursor-pointer"
                style={{ background: "var(--accent)" }}
              >
                Prune Now
              </button>
              <button
                type="button"
                onClick={handleClearSessions}
                className="px-3 py-1.5 rounded-lg font-medium border cursor-pointer"
                style={{ borderColor: "var(--delete-border)", color: "var(--delete-fg)" }}
              >
                Clear All ({cacheStats?.sessionsCount ?? 0})
              </button>
            </div>
          </div>

          {/* Local Cache Usage */}
          <div
            className="rounded-xl p-4 border space-y-3"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            <div className="font-semibold flex items-center gap-1.5">
              <Database className="w-4 h-4" style={{ color: "var(--exact-fg)" }} />
              Local Scan & Thumbnail Cache
            </div>
            <div className="grid grid-cols-2 gap-2 tabular-nums">
              <div>
                <span style={{ color: "var(--text-secondary)" }}>Fingerprints DB:</span>{" "}
                <strong>{formatBytes(cacheStats?.dbBytes ?? 0)}</strong> (
                {(cacheStats?.fingerprintsCount ?? 0).toLocaleString()} files)
              </div>
              <div>
                <span style={{ color: "var(--text-secondary)" }}>Thumbnails:</span>{" "}
                <strong>{formatBytes(cacheStats?.thumbnailsBytes ?? 0)}</strong> (
                {(cacheStats?.thumbnailsCount ?? 0).toLocaleString()} cached)
              </div>
              <div className="col-span-2">
                <span style={{ color: "var(--text-secondary)" }}>Quarantine Storage:</span>{" "}
                <strong>{formatBytes(cacheStats?.quarantineBytes ?? 0)}</strong>{" "}
                <span style={{ color: "var(--text-muted)" }}>(never wiped by Clear Cache)</span>
              </div>
            </div>
            <button
              type="button"
              onClick={handleClearCache}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg font-medium border cursor-pointer"
              style={{ borderColor: "var(--border-strong)", background: "var(--bg-surface)" }}
            >
              <Trash2 className="w-3.5 h-3.5" />
              Clear Fingerprint & Thumbnail Cache
            </button>
          </div>

          {/* Diagnostics */}
          <div
            className="rounded-xl p-3.5 border space-y-1 text-[11px]"
            style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
          >
            <div className="flex items-center justify-between">
              <span className="inline-flex items-center gap-1.5 font-medium">
                <Film className="w-3.5 h-3.5" />
                FFmpeg / FFprobe Sidecar
              </span>
              <span
                className="font-semibold"
                style={{ color: env?.ffmpegAvailable ? "var(--keep-fg)" : "var(--compressed-fg)" }}
              >
                {env?.ffmpegAvailable ? "Available" : "Not Found"}
              </span>
            </div>
            <div className="font-mono truncate" style={{ color: "var(--text-muted)" }} title={env?.cacheDir}>
              Data Dir: {env?.cacheDir ?? "—"}
            </div>
          </div>

          {statusMsg && (
            <div
              className="rounded-lg px-3 py-2 flex items-center gap-2 border"
              style={{
                background: "var(--keep-bg)",
                borderColor: "var(--keep-border)",
                color: "var(--keep-fg)",
              }}
            >
              <CheckCircle2 className="w-4 h-4 shrink-0" />
              {statusMsg}
            </div>
          )}
        </div>
      </div>
    </dialog>
  );
}
