import { create } from "zustand";
import { api } from "../lib/api";
import type {
  ActiveBucket,
  CleanupReport,
  DeleteMode,
  DuplicateGroup,
  EnvironmentInfo,
  MediaFilter,
  QuarantineBatch,
  SavedSessionSummary,
  ScanConfig,
  ScanProgress,
  ScanResult,
  SmartRule,
  SortOption,
} from "../types";

interface AppStore {
  env: EnvironmentInfo | null;
  config: ScanConfig;
  scanning: boolean;
  progress: ScanProgress | null;
  error: string | null;

  result: ScanResult | null;
  savedSessions: SavedSessionSummary[];
  quarantineBatches: QuarantineBatch[];

  // Navigation & Filters
  activeBucket: ActiveBucket;
  mediaFilter: MediaFilter;
  folderFilter: string | null;
  searchQuery: string;
  sortBy: SortOption;
  similarityMin: number;
  inspectorOpen: boolean;

  // Selection & Undo
  markedIds: Record<string, boolean>;
  ignoredGroupIds: Record<string, boolean>;
  undoStack: Record<string, boolean>[];
  activeSmartRule: SmartRule;

  // Focused item / Comparison modal / Cleanup drawer
  focusedGroupId: string | null;
  focusedItemId: string | null;
  compareGroupId: string | null;
  compareCandidateIdx: number;
  cleanupDrawerOpen: boolean;
  deleteMode: DeleteMode;
  includeLivePhotoPairs: boolean;
  cleaning: boolean;
  lastCleanupReport: CleanupReport | null;

  // Actions
  init: () => Promise<void>;
  setRoots: (roots: string[]) => void;
  addRoots: (roots: string[]) => void;
  removeRoot: (root: string) => void;
  updateConfig: (patch: Partial<ScanConfig>) => void;
  runScan: () => Promise<void>;
  cancelScan: () => Promise<void>;
  openSavedSession: (scanId: string) => Promise<void>;
  removeSavedSession: (scanId: string) => Promise<void>;
  resetToHome: () => void;

  setActiveBucket: (bucket: ActiveBucket) => void;
  setMediaFilter: (filter: MediaFilter) => void;
  setFolderFilter: (folder: string | null) => void;
  setSearchQuery: (q: string) => void;
  setSortBy: (sort: SortOption) => void;
  setSimilarityMin: (val: number) => void;
  toggleInspector: () => void;

  toggleItemMarked: (itemId: string) => void;
  setGroupKeeper: (groupId: string, keeperId: string) => void;
  applySmartRuleAll: (rule: SmartRule) => Promise<void>;
  toggleIgnoreGroup: (groupId: string) => void;
  clearAllMarks: () => void;
  undoSelection: () => void;

  setFocus: (groupId: string | null, itemId?: string | null) => void;
  openCompare: (groupId: string, candidateIdx?: number) => void;
  closeCompare: () => void;
  setCompareCandidateIdx: (idx: number) => void;

  setCleanupDrawerOpen: (open: boolean) => void;
  setDeleteMode: (mode: DeleteMode) => void;
  setIncludeLivePhotoPairs: (val: boolean) => void;
  executeCleanup: () => Promise<void>;
  dismissCleanupReport: () => void;

  refreshQuarantine: () => Promise<void>;
  restoreBatch: (batchId: string) => Promise<void>;
  restoreItem: (batchId: string, itemId: string) => Promise<void>;
  purgeBatch: (batchId: string) => Promise<void>;
}

function buildInitialMarks(groups: DuplicateGroup[]): Record<string, boolean> {
  const marks: Record<string, boolean> = {};
  for (const g of groups) {
    // Auto-mark redundant copies in Exact and verified Compressed groups;
    // Leave Similar/Burst groups unmarked by default so users confirm expressions/crops
    if (g.matchKind === "exact" || g.matchKind === "compressed") {
      for (const item of g.items) {
        if (!item.isRecommendedKeep) {
          marks[item.id] = true;
        }
      }
    }
  }
  return marks;
}

export const useAppStore = create<AppStore>((set, get) => ({
  env: null,
  config: {
    roots: [],
    includeCompressed: true,
    includeSimilar: true,
    similarityThreshold: 88,
    ignoreSystemJunk: true,
    minFileSizeBytes: 1,
    preferredFolders: ["DCIM", "Camera"],
  },
  scanning: false,
  progress: null,
  error: null,

  result: null,
  savedSessions: [],
  quarantineBatches: [],

  activeBucket: "overview",
  mediaFilter: "all",
  folderFilter: null,
  searchQuery: "",
  sortBy: "reclaimable",
  similarityMin: 75,
  inspectorOpen: true,

  markedIds: {},
  ignoredGroupIds: {},
  undoStack: [],
  activeSmartRule: "smartKeep",

  focusedGroupId: null,
  focusedItemId: null,
  compareGroupId: null,
  compareCandidateIdx: 1,
  cleanupDrawerOpen: false,
  deleteMode: "trash",
  includeLivePhotoPairs: true,
  cleaning: false,
  lastCleanupReport: null,

  init: async () => {
    try {
      const [env, savedSessions, quarantineBatches] = await Promise.all([
        api.getEnvironmentInfo(),
        api.listSavedSessions(),
        api.listQuarantineBatches(),
      ]);
      set({ env, savedSessions, quarantineBatches });
    } catch (e) {
      console.error("Failed to initialize app:", e);
    }
  },

  setRoots: (roots) => set((s) => ({ config: { ...s.config, roots } })),

  addRoots: (newRoots) =>
    set((s) => {
      const merged = Array.from(new Set([...s.config.roots, ...newRoots]));
      return { config: { ...s.config, roots: merged } };
    }),

  removeRoot: (root) =>
    set((s) => ({
      config: { ...s.config, roots: s.config.roots.filter((r) => r !== root) },
    })),

  updateConfig: (patch) =>
    set((s) => ({ config: { ...s.config, ...patch } })),

  runScan: async () => {
    const { config } = get();
    if (config.roots.length === 0) return;

    set({
      scanning: true,
      error: null,
      progress: {
        scanId: "",
        phase: "walking",
        message: "Starting scan…",
        filesDiscovered: 0,
        filesProcessed: 0,
        foldersScanned: 0,
        groupsFound: 0,
        reclaimableBytes: 0,
        percent: 1,
      },
      lastCleanupReport: null,
    });

    const unlisten = await api.onScanProgress((progress) => {
      set({ progress });
    });

    try {
      const result = await api.startScan(config);
      const markedIds = buildInitialMarks(result.groups);
      const firstGroup = result.groups[0] ?? null;
      const savedSessions = await api.listSavedSessions().catch(() => get().savedSessions);

      set({
        scanning: false,
        result,
        markedIds,
        ignoredGroupIds: {},
        undoStack: [],
        activeBucket: "overview",
        mediaFilter: "all",
        folderFilter: null,
        searchQuery: "",
        focusedGroupId: firstGroup?.id ?? null,
        focusedItemId: firstGroup?.items[0]?.id ?? null,
        savedSessions,
      });
    } catch (e) {
      set({
        scanning: false,
        error: e instanceof Error ? e.message : String(e),
      });
    } finally {
      unlisten();
    }
  },

  cancelScan: async () => {
    await api.cancelScan();
    set({ scanning: false });
  },

  openSavedSession: async (scanId) => {
    try {
      const result = await api.loadSavedSession(scanId);
      if (!result) return;
      const markedIds = buildInitialMarks(result.groups);
      const firstGroup = result.groups[0] ?? null;
      set((s) => ({
        result,
        config: { ...s.config, roots: result.roots },
        markedIds,
        ignoredGroupIds: {},
        undoStack: [],
        activeBucket: "overview",
        mediaFilter: "all",
        folderFilter: null,
        searchQuery: "",
        focusedGroupId: firstGroup?.id ?? null,
        focusedItemId: firstGroup?.items[0]?.id ?? null,
      }));
    } catch (e) {
      set({ error: String(e) });
    }
  },

  removeSavedSession: async (scanId) => {
    try {
      await api.deleteSavedSession(scanId);
      set((s) => ({
        savedSessions: s.savedSessions.filter((sess) => sess.scanId !== scanId),
      }));
    } catch (e) {
      set({ error: String(e) });
    }
  },

  resetToHome: () =>
    set({
      result: null,
      progress: null,
      markedIds: {},
      ignoredGroupIds: {},
      undoStack: [],
      focusedGroupId: null,
      focusedItemId: null,
      compareGroupId: null,
      cleanupDrawerOpen: false,
      activeBucket: "overview",
    }),

  setActiveBucket: (activeBucket) => set({ activeBucket }),
  setMediaFilter: (mediaFilter) => set({ mediaFilter }),
  setFolderFilter: (folderFilter) => set({ folderFilter }),
  setSearchQuery: (searchQuery) => set({ searchQuery }),
  setSortBy: (sortBy) => set({ sortBy }),
  setSimilarityMin: (similarityMin) => set({ similarityMin }),
  toggleInspector: () => set((s) => ({ inspectorOpen: !s.inspectorOpen })),

  toggleItemMarked: (itemId) =>
    set((s) => {
      const next = { ...s.markedIds };
      if (next[itemId]) {
        delete next[itemId];
      } else {
        next[itemId] = true;
      }
      return {
        markedIds: next,
        undoStack: [...s.undoStack.slice(-24), s.markedIds],
      };
    }),

  setGroupKeeper: (groupId, keeperId) =>
    set((s) => {
      const group = s.result?.groups.find((g) => g.id === groupId);
      if (!group) return s;
      const next = { ...s.markedIds };
      for (const item of group.items) {
        if (item.id === keeperId) {
          delete next[item.id];
        } else {
          next[item.id] = true;
        }
      }
      return {
        markedIds: next,
        undoStack: [...s.undoStack.slice(-24), s.markedIds],
      };
    }),

  applySmartRuleAll: async (rule) => {
    const { result, markedIds, undoStack } = get();
    if (!result) return;
    const pairs = await api.computeSmartSelection(result.groups, rule);
    const keeperByGroup = new Map(pairs);
    const next: Record<string, boolean> = {};
    for (const g of result.groups) {
      const keepId = keeperByGroup.get(g.id) ?? g.items[0]?.id;
      if (g.matchKind === "exact" || g.matchKind === "compressed") {
        for (const item of g.items) {
          if (item.id !== keepId) {
            next[item.id] = true;
          }
        }
      }
    }
    set({
      markedIds: next,
      activeSmartRule: rule,
      undoStack: [...undoStack.slice(-24), markedIds],
    });
  },

  toggleIgnoreGroup: (groupId) =>
    set((s) => {
      const nextIgnored = { ...s.ignoredGroupIds };
      const nextMarks = { ...s.markedIds };
      if (nextIgnored[groupId]) {
        delete nextIgnored[groupId];
      } else {
        nextIgnored[groupId] = true;
        const group = s.result?.groups.find((g) => g.id === groupId);
        if (group) {
          for (const item of group.items) {
            delete nextMarks[item.id];
          }
        }
      }
      return {
        ignoredGroupIds: nextIgnored,
        markedIds: nextMarks,
        undoStack: [...s.undoStack.slice(-24), s.markedIds],
      };
    }),

  clearAllMarks: () =>
    set((s) => ({
      markedIds: {},
      undoStack: [...s.undoStack.slice(-24), s.markedIds],
    })),

  undoSelection: () =>
    set((s) => {
      if (s.undoStack.length === 0) return s;
      const prev = s.undoStack[s.undoStack.length - 1];
      return {
        markedIds: prev,
        undoStack: s.undoStack.slice(0, -1),
      };
    }),

  setFocus: (focusedGroupId, focusedItemId = null) =>
    set({ focusedGroupId, focusedItemId }),

  openCompare: (compareGroupId, candidateIdx = 1) =>
    set({ compareGroupId, compareCandidateIdx: candidateIdx }),

  closeCompare: () => set({ compareGroupId: null }),

  setCompareCandidateIdx: (compareCandidateIdx) => set({ compareCandidateIdx }),

  setCleanupDrawerOpen: (cleanupDrawerOpen) => set({ cleanupDrawerOpen }),
  setDeleteMode: (deleteMode) => set({ deleteMode }),
  setIncludeLivePhotoPairs: (includeLivePhotoPairs) => set({ includeLivePhotoPairs }),

  executeCleanup: async () => {
    const { result, markedIds, ignoredGroupIds, deleteMode, includeLivePhotoPairs } = get();
    if (!result) return;

    const targets = [];
    for (const g of result.groups) {
      if (ignoredGroupIds[g.id]) continue;
      for (const item of g.items) {
        if (markedIds[item.id]) {
          targets.push({
            path: item.path,
            expectedSize: item.size,
            expectedMtimeMs: item.mtimeMs,
            groupId: g.id,
            livePhotoPairPath: item.livePhotoPairPath,
          });
        }
      }
    }
    if (targets.length === 0) return;

    set({ cleaning: true });
    try {
      const report = await api.executeCleanup({
        mode: deleteMode,
        targets,
        quarantineRoot: null,
        includeLivePhotoPairs,
      });

      const deletedPaths = new Set(
        report.outcomes.filter((o) => o.success).map((o) => o.path)
      );

      // Prune successfully removed files from groups and recompute stats cleanly
      const updatedGroups: DuplicateGroup[] = [];
      const nextMarks = { ...markedIds };

      for (const g of result.groups) {
        const remaining = g.items.filter((i) => !deletedPaths.has(i.path));
        for (const removed of g.items.filter((i) => deletedPaths.has(i.path))) {
          delete nextMarks[removed.id];
        }
        if (remaining.length >= 2) {
          const totalBytes = remaining.reduce((acc, i) => acc + i.size, 0);
          const keepSize = remaining[0]?.size ?? 0;
          updatedGroups.push({
            ...g,
            items: remaining,
            totalBytes,
            reclaimableBytes: Math.max(0, totalBytes - keepSize),
          });
        }
      }

      const exactReclaim = updatedGroups
        .filter((g) => g.matchKind === "exact")
        .reduce((a, g) => a + g.reclaimableBytes, 0);
      const compReclaim = updatedGroups
        .filter((g) => g.matchKind === "compressed")
        .reduce((a, g) => a + g.reclaimableBytes, 0);
      const simReclaim = updatedGroups
        .filter((g) => g.matchKind === "similar")
        .reduce((a, g) => a + g.reclaimableBytes, 0);

      const updatedResult: ScanResult = {
        ...result,
        groups: updatedGroups,
        stats: {
          ...result.stats,
          exactGroups: updatedGroups.filter((g) => g.matchKind === "exact").length,
          compressedGroups: updatedGroups.filter((g) => g.matchKind === "compressed").length,
          similarGroups: updatedGroups.filter((g) => g.matchKind === "similar").length,
          exactReclaimableBytes: exactReclaim,
          compressedReclaimableBytes: compReclaim,
          similarReclaimableBytes: simReclaim,
          totalReclaimableBytes: exactReclaim + compReclaim + simReclaim,
        },
      };

      const quarantineBatches = await api.listQuarantineBatches().catch(() => get().quarantineBatches);

      set({
        cleaning: false,
        result: updatedResult,
        markedIds: nextMarks,
        lastCleanupReport: report,
        quarantineBatches,
      });
    } catch (e) {
      set({
        cleaning: false,
        error: e instanceof Error ? e.message : String(e),
      });
    }
  },

  dismissCleanupReport: () => set({ lastCleanupReport: null, cleanupDrawerOpen: false }),

  refreshQuarantine: async () => {
    const quarantineBatches = await api.listQuarantineBatches();
    set({ quarantineBatches });
  },

  restoreBatch: async (batchId) => {
    await api.restoreQuarantineBatch(batchId);
    await get().refreshQuarantine();
  },

  restoreItem: async (batchId, itemId) => {
    await api.restoreQuarantineItem(batchId, itemId);
    await get().refreshQuarantine();
  },

  purgeBatch: async (batchId) => {
    await api.purgeQuarantineBatch(batchId);
    await get().refreshQuarantine();
  },
}));
