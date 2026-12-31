import { useEffect, useMemo, useState } from "react";
import {
  Search,
  Sun,
  Moon,
  PanelRight,
  FolderSync,
  Undo2,
  Trash2,
  Sparkles,
  X,
} from "lucide-react";
import { formatBytes, shortFolderName } from "./lib/format";
import { getResolvedScheme, toggleColorScheme } from "./lib/theme";
import { useAppStore } from "./store/useAppStore";
import { HomeDropzone } from "./components/HomeDropzone";
import { Sidebar } from "./components/Sidebar";
import { OverviewDashboard } from "./components/OverviewDashboard";
import { WorkspaceFeed } from "./components/WorkspaceFeed";
import { RightInspector } from "./components/RightInspector";
import { ComparisonModal } from "./components/ComparisonModal";
import { CleanupDrawer } from "./components/CleanupDrawer";
import { QuarantineView } from "./components/QuarantineView";

export function App() {
  const {
    result,
    scanning,
    activeBucket,
    searchQuery,
    inspectorOpen,
    markedIds,
    ignoredGroupIds,
    undoStack,
    focusedGroupId,
    compareGroupId,
    cleanupDrawerOpen,
    init,
    resetToHome,
    setSearchQuery,
    toggleInspector,
    toggleItemMarked,
    clearAllMarks,
    undoSelection,
    openCompare,
    setCleanupDrawerOpen,
  } = useAppStore();

  const [renderedTheme, setRenderedTheme] = useState<"light" | "dark">(() => getResolvedScheme());

  useEffect(() => {
    void init();
  }, [init]);

  // Global keyboard shortcuts (Spacebar compare, Cmd/Ctrl+Z undo, 1-9 toggle copy, I inspector)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      const typing =
        target &&
        (target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT" ||
          target.isContentEditable);
      if (typing || compareGroupId || cleanupDrawerOpen) return;

      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        undoSelection();
        return;
      }

      if (e.code === "Space" && focusedGroupId && result) {
        const g = result.groups.find((gr) => gr.id === focusedGroupId);
        if (g && g.category !== "other") {
          e.preventDefault();
          openCompare(g.id, 1);
        }
        return;
      }

      if (e.key.toLowerCase() === "i" && result) {
        toggleInspector();
        return;
      }

      if (/^[1-9]$/.test(e.key) && focusedGroupId && result) {
        const g = result.groups.find((gr) => gr.id === focusedGroupId);
        const idx = Number(e.key) - 1;
        if (g && g.items[idx]) {
          e.preventDefault();
          toggleItemMarked(g.items[idx].id);
        }
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [
    result,
    focusedGroupId,
    compareGroupId,
    cleanupDrawerOpen,
    undoSelection,
    openCompare,
    toggleInspector,
    toggleItemMarked,
  ]);

  // Live selection metrics for bottom Floating Action Dock
  const selectionStats = useMemo(() => {
    if (!result) return { count: 0, bytes: 0, exact: 0, compressed: 0, similar: 0 };
    let count = 0;
    let bytes = 0;
    let exact = 0;
    let compressed = 0;
    let similar = 0;
    for (const g of result.groups) {
      if (ignoredGroupIds[g.id]) continue;
      for (const item of g.items) {
        if (markedIds[item.id]) {
          count += 1;
          bytes += item.size;
          if (g.matchKind === "exact") exact += 1;
          else if (g.matchKind === "compressed") compressed += 1;
          else similar += 1;
        }
      }
    }
    return { count, bytes, exact, compressed, similar };
  }, [result, markedIds, ignoredGroupIds]);

  const showWorkspace = !!result && !scanning;
  const showStandaloneQuarantine = !showWorkspace && activeBucket === "quarantine";

  return (
    <div className="h-screen w-screen flex flex-col overflow-hidden">
      {/* Top Studio Header Bar (52px) */}
      <header
        className="h-13 px-4 border-b flex items-center justify-between gap-4 shrink-0 select-none"
        style={{ background: "var(--bg-surface)", borderColor: "var(--border-subtle)" }}
      >
        <div className="flex items-center gap-3 min-w-0">
          <button
            type="button"
            onClick={resetToHome}
            className="flex items-center gap-2 font-semibold text-sm cursor-pointer hover:opacity-85 shrink-0"
          >
            <span
              className="w-7 h-7 rounded-lg flex items-center justify-center text-white"
              style={{ background: "linear-gradient(135deg, #4f46e5, #16a34a)" }}
            >
              <Sparkles className="w-4 h-4" />
            </span>
            <span>VisualCleanup</span>
          </button>

          {showWorkspace && result && (
            <>
              <span style={{ color: "var(--border-strong)" }}>/</span>
              <div
                className="inline-flex items-center gap-2 px-2.5 py-1 rounded-lg text-xs border max-w-xs"
                style={{ background: "var(--bg-subtle)", borderColor: "var(--border-subtle)" }}
                title={result.roots.join("\n")}
              >
                <span className="truncate font-medium">
                  {result.roots.map(shortFolderName).join(" + ")}
                </span>
                <button
                  type="button"
                  onClick={resetToHome}
                  className="inline-flex items-center gap-1 text-[11px] font-medium cursor-pointer hover:underline shrink-0"
                  style={{ color: "var(--exact-fg)" }}
                >
                  <FolderSync className="w-3 h-3" />
                  New Scan
                </button>
              </div>
            </>
          )}
        </div>

        {/* Center Search Input (when viewing workspace) */}
        {showWorkspace && (
          <div className="flex-1 max-w-md relative">
            <Search
              className="w-3.5 h-3.5 absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none"
              style={{ color: "var(--text-muted)" }}
            />
            <input
              type="search"
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              placeholder="Filter by filename, folder (e.g. WhatsApp), or format…"
              className="w-full pl-8 pr-7 py-1.5 rounded-xl text-xs border outline-none"
              style={{
                background: "var(--bg-subtle)",
                borderColor: "var(--border-subtle)",
              }}
            />
            {searchQuery && (
              <button
                type="button"
                onClick={() => setSearchQuery("")}
                aria-label="Clear search"
                className="absolute right-2.5 top-1/2 -translate-y-1/2 cursor-pointer"
                style={{ color: "var(--text-muted)" }}
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        )}

        {/* Right Controls */}
        <div className="flex items-center gap-2 shrink-0">
          {showWorkspace && activeBucket !== "overview" && activeBucket !== "quarantine" && (
            <button
              type="button"
              onClick={toggleInspector}
              className="p-2 rounded-lg border cursor-pointer transition-colors"
              style={{
                background: inspectorOpen ? "var(--exact-bg)" : "transparent",
                borderColor: inspectorOpen ? "var(--exact-border)" : "var(--border-subtle)",
                color: inspectorOpen ? "var(--exact-fg)" : "var(--text-secondary)",
              }}
              title="Toggle Inspector panel (I)"
              aria-label="Toggle Inspector panel"
            >
              <PanelRight className="w-4 h-4" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setRenderedTheme(toggleColorScheme())}
            className="p-2 rounded-lg border cursor-pointer transition-colors"
            style={{ borderColor: "var(--border-subtle)", color: "var(--text-secondary)" }}
            title={renderedTheme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
            aria-label={renderedTheme === "dark" ? "Switch to light mode" : "Switch to dark mode"}
          >
            {renderedTheme === "dark" ? <Sun className="w-4 h-4" /> : <Moon className="w-4 h-4" />}
          </button>
        </div>
      </header>

      {/* Main Content Area */}
      <main className="flex-1 flex min-h-0 overflow-hidden relative">
        {showWorkspace ? (
          <>
            <Sidebar />
            {activeBucket === "overview" ? (
              <OverviewDashboard />
            ) : activeBucket === "quarantine" ? (
              <QuarantineView />
            ) : (
              <>
                <WorkspaceFeed />
                {inspectorOpen && <RightInspector />}
              </>
            )}

            {/* Floating Bottom Action Dock */}
            {selectionStats.count > 0 && (
              <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-20 max-w-[92vw]">
                <div
                  className="px-4 py-2.5 rounded-2xl border shadow-2xl backdrop-blur-xl flex items-center gap-4"
                  style={{
                    background: "var(--bg-surface)",
                    borderColor: "var(--border-strong)",
                  }}
                >
                  <div className="flex items-center gap-3 text-xs tabular-nums">
                    <span className="font-semibold">
                      {selectionStats.count} marked
                    </span>
                    <span className="hidden sm:inline" style={{ color: "var(--text-secondary)" }}>
                      ({selectionStats.exact} Exact · {selectionStats.compressed} Compressed
                      {selectionStats.similar > 0 ? ` · ${selectionStats.similar} Similar` : ""})
                    </span>
                    <span
                      className="px-2 py-0.5 rounded-md font-bold"
                      style={{ background: "var(--keep-bg)", color: "var(--keep-fg)" }}
                    >
                      {formatBytes(selectionStats.bytes)} to reclaim
                    </span>
                  </div>

                  <div className="flex items-center gap-1.5">
                    {undoStack.length > 0 && (
                      <button
                        type="button"
                        onClick={undoSelection}
                        className="p-1.5 rounded-lg border cursor-pointer hover:opacity-80"
                        style={{ borderColor: "var(--border-subtle)" }}
                        title="Undo selection change (Cmd/Ctrl+Z)"
                        aria-label="Undo selection change"
                      >
                        <Undo2 className="w-3.5 h-3.5" />
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={clearAllMarks}
                      className="px-2.5 py-1.5 rounded-lg text-xs border cursor-pointer hover:opacity-80"
                      style={{
                        borderColor: "var(--border-subtle)",
                        color: "var(--text-secondary)",
                      }}
                    >
                      Clear
                    </button>
                    <button
                      type="button"
                      onClick={() => setCleanupDrawerOpen(true)}
                      className="inline-flex items-center gap-1.5 px-4 py-1.5 rounded-xl text-xs font-semibold text-white cursor-pointer transition-opacity hover:opacity-95"
                      style={{ background: "var(--accent)" }}
                    >
                      <Trash2 className="w-3.5 h-3.5" />
                      Review & Clean
                    </button>
                  </div>
                </div>
              </div>
            )}
          </>
        ) : showStandaloneQuarantine ? (
          <div className="flex-1 flex flex-col min-h-0">
            <div className="px-6 pt-4">
              <button
                type="button"
                onClick={resetToHome}
                className="text-xs font-medium hover:underline cursor-pointer"
                style={{ color: "var(--exact-fg)" }}
              >
                ← Back to Home
              </button>
            </div>
            <QuarantineView />
          </div>
        ) : (
          <HomeDropzone />
        )}
      </main>

      {/* Native <dialog> Modals */}
      <ComparisonModal />
      <CleanupDrawer />
    </div>
  );
}

export default App;
