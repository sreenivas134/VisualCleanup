import { create } from "zustand";
import { api } from "../lib/api";
import type {
  ActiveBucket,
  CacheStats,
  CleanupFileTarget,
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
  cacheStats: CacheStats | null;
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

  // Selection & Undo (duplicate items + clutter items)
  markedIds: Record<string, boolean>;
  markedClutterIds: Record<string, boolean>;
  ignoredGroupIds: Record<string, boolean>;
  undoStack: Record<string, boolean>[];
  activeSmartRule: SmartRule;

  // Focused item / Comparison modal / Cleanup drawer / Settings & Shortcuts
  focusedGroupId: string | null;
  focusedItemId: string | null;
  compareGroupId: string | null;
  compareOriginalIdx: number;
  compareCandidateIdx: number;
  cleanupDrawerOpen: boolean;
  settingsOpen: boolean;
  shortcutsOpen: boolean;

  // Cleanup options
  deleteMode: DeleteMode;
  includeLivePhotoPairs: boolean;
  includeSidecars: boolean;
  preserveEarliestTimestamp: boolean;
  removeEmptyDirs: boolean;
  cleaning: boolean;
  lastCleanupReport: CleanupReport | null;

  // Actions
  init: () => Promise<void>;
  refreshCacheStats: () => Promise<void>;
  clearCache: () => Promise<void>;
  clearAllSessions: () => Promise<void>;
  applySessionPolicy: (maxCount: number, maxAgeDays: number | null) => Promise<void>;

  setRoots: (roots: string[]) => void;
  addRoots: (roots: string[]) => void;
  removeRoot: (root: string) => void;
  toggleProtectedRoot: (root: string) => void;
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
  toggleClutterMarked: (clutterId: string) => void;
  markClutterBatch: (ids: string[], marked: boolean) => void;
  markDuplicateFolderPaths: (filePaths: string[]) => void;
  setGroupKeeper: (groupId: string, keeperId: string) => void;
  applySmartRuleAll: (rule: SmartRule) => Promise<void>;
  toggleIgnoreGroup: (groupId: string) => void;
  clearAllMarks: () => void;
  undoSelection: () => void;

  setFocus: (groupId: string | null, itemId?: string | null) => void;
  openCompare: (groupId: string, candidateIdx?: number, originalIdx?: number) => void;
  closeCompare: () => void;
  setCompareCandidateIdx: (idx: number) => void;
  setCompareOriginalIdx: (idx: number) => void;

  setCleanupDrawerOpen: (open: boolean) => void;
  setSettingsOpen: (open: boolean) => void;
  setShortcutsOpen: (open: boolean) => void;
  setDeleteMode: (mode: DeleteMode) => void;
  setIncludeLivePhotoPairs: (val: boolean) => void;
  setIncludeSidecars: (val: boolean) => void;
  setPreserveEarliestTimestamp: (val: boolean) => void;
  setRemoveEmptyDirs: (val: boolean) => void;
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
    if (g.matchKind === "exact" || g.matchKind === "compressed") {
      for (const item of g.items) {
        if (!item.isRecommendedKeep && !item.isProtected) {
          marks[item.id] = true;
        }
      }
    }
  }
  return marks;
}

export const useAppStore = create<AppStore>((set, get) => ({
  env: null,
  cacheStats: null,
  config: {
    roots: [],
    protectedRoots: [],
    compareAcrossRootsOnly: false,
    includeCompressed: true,
    includeSimilar: true,
    similarityThreshold: 88,
    ignoreSystemJunk: true,
    skipCloudPlaceholders: true,
    scanClutter: true,
    minFileSizeBytes: 1,
    maxFileSizeBytes: null,
    excludePatterns: [],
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
  markedClutterIds: {},
  ignoredGroupIds: {},
  undoStack: [],
  activeSmartRule: "smartKeep",

  focusedGroupId: null,
  focusedItemId: null,
  compareGroupId: null,
  compareOriginalIdx: 0,
  compareCandidateIdx: 1,
  cleanupDrawerOpen: false,
  settingsOpen: false,
  shortcutsOpen: false,

  deleteMode: "trash",
  includeLivePhotoPairs: true,
  includeSidecars: true,
  preserveEarliestTimestamp: true,
  removeEmptyDirs: true,
  cleaning: false,
  lastCleanupReport: null,

  init: async () => {
    try {
      const [env, savedSessions, quarantineBatches, cacheStats] = await Promise.all([
        api.getEnvironmentInfo(),
        api.listSavedSessions(),
        api.listQuarantineBatches(),
        api.getCacheStats(),
      ]);
      set({ env, savedSessions, quarantineBatches, cacheStats });
    } catch (e) {
      console.error("Failed to initialize app:", e);
    }
  },

  refreshCacheStats: async () => {
    const cacheStats = await api.getCacheStats().catch(() => get().cacheStats);
    set({ cacheStats });
  },

  clearCache: async () => {
    await api.clearCache();
    await get().refreshCacheStats();
  },

  clearAllSessions: async () => {
    await api.clearAllSessions();
    set({ savedSessions: [] });
    await get().refreshCacheStats();
  },

  applySessionPolicy: async (maxCount, maxAgeDays) => {
    await api.pruneSessionsPolicy(maxCount, maxAgeDays);
    const savedSessions = await api.listSavedSessions();
    set({ savedSessions });
    await get().refreshCacheStats();
  },

  setRoots: (roots) =>
    set((s) => ({
      config: {
        ...s.config,
        roots,
        protectedRoots: s.config.protectedRoots.filter((p) => roots.includes(p)),
      },
    })),

  addRoots: (newRoots) =>
    set((s) => {
      const merged = Array.from(new Set([...s.config.roots, ...newRoots]));
      return { config: { ...s.config, roots: merged } };
    }),

  removeRoot: (root) =>
    set((s) => ({
      config: {
        ...s.config,
        roots: s.config.roots.filter((r) => r !== root),
        protectedRoots: s.config.protectedRoots.filter((r) => r !== root),
      },
    })),

  toggleProtectedRoot: (root) =>
    set((s) => {
      const exists = s.config.protectedRoots.includes(root);
      const protectedRoots = exists
        ? s.config.protectedRoots.filter((r) => r !== root)
        : [...s.config.protectedRoots, root];
      return { config: { ...s.config, protectedRoots } };
    }),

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
        phaseCompleted: 0,
        phaseTotal: 0,
        etaSeconds: null,
        itemsPerSec: null,
        currentItem: null,
        awakeLockActive: true,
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
      const [savedSessions, cacheStats] = await Promise.all([
        api.listSavedSessions().catch(() => get().savedSessions),
        api.getCacheStats().catch(() => get().cacheStats),
      ]);

      set({
        scanning: false,
        result,
        markedIds,
        markedClutterIds: {},
        ignoredGroupIds: {},
        undoStack: [],
        activeBucket: "overview",
        mediaFilter: "all",
        folderFilter: null,
        searchQuery: "",
        focusedGroupId: firstGroup?.id ?? null,
        focusedItemId: firstGroup?.items[0]?.id ?? null,
        savedSessions,
        cacheStats,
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
      const savedSessions = await api.listSavedSessions().catch(() => get().savedSessions);
      set((s) => ({
        result,
        savedSessions,
        config: {
          ...s.config,
          roots: result.roots,
          protectedRoots: result.protectedRoots ?? [],
        },
        markedIds,
        markedClutterIds: {},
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
      await get().refreshCacheStats();
    } catch (e) {
      set({ error: String(e) });
    }
  },

  resetToHome: () =>
    set({
      result: null,
      progress: null,
      markedIds: {},
      markedClutterIds: {},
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
      // Never allow marking an item in a Protected Master folder
      const targetItem = s.result?.groups
        .flatMap((g) => g.items)
        .find((i) => i.id === itemId);
      if (targetItem?.isProtected) return s;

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

  toggleClutterMarked: (clutterId) =>
    set((s) => {
      const target = s.result?.clutterItems.find((c) => c.id === clutterId);
      if (target?.isProtected) return s;
      const next = { ...s.markedClutterIds };
      if (next[clutterId]) delete next[clutterId];
      else next[clutterId] = true;
      return { markedClutterIds: next };
    }),

  markClutterBatch: (ids, marked) =>
    set((s) => {
      const next = { ...s.markedClutterIds };
      const protectedSet = new Set(
        (s.result?.clutterItems ?? []).filter((c) => c.isProtected).map((c) => c.id)
      );
      for (const id of ids) {
        if (protectedSet.has(id)) continue;
        if (marked) next[id] = true;
        else delete next[id];
      }
      return { markedClutterIds: next };
    }),

  markDuplicateFolderPaths: (filePaths) =>
    set((s) => {
      if (!s.result) return s;
      const pathSet = new Set(filePaths);
      const next = { ...s.markedIds };
      for (const g of s.result.groups) {
        for (const item of g.items) {
          if (pathSet.has(item.path) && !item.isProtected) {
            next[item.id] = true;
          }
        }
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
        if (item.id === keeperId || item.isProtected) {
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
      if (g.matchKind === "exact" || g.matchKind === "compressed" || rule === "sharpest") {
        for (const item of g.items) {
          if (item.id !== keepId && !item.isProtected) {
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
      markedClutterIds: {},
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

  openCompare: (compareGroupId, candidateIdx = 1, originalIdx = 0) =>
    set({ compareGroupId, compareCandidateIdx: candidateIdx, compareOriginalIdx: originalIdx }),

  closeCompare: () => set({ compareGroupId: null }),

  setCompareCandidateIdx: (compareCandidateIdx) => set({ compareCandidateIdx }),
  setCompareOriginalIdx: (compareOriginalIdx) => set({ compareOriginalIdx }),

  setCleanupDrawerOpen: (cleanupDrawerOpen) => set({ cleanupDrawerOpen }),
  setSettingsOpen: (settingsOpen) => set({ settingsOpen }),
  setShortcutsOpen: (shortcutsOpen) => set({ shortcutsOpen }),
  setDeleteMode: (deleteMode) => set({ deleteMode }),
  setIncludeLivePhotoPairs: (includeLivePhotoPairs) => set({ includeLivePhotoPairs }),
  setIncludeSidecars: (includeSidecars) => set({ includeSidecars }),
  setPreserveEarliestTimestamp: (preserveEarliestTimestamp) =>
    set({ preserveEarliestTimestamp }),
  setRemoveEmptyDirs: (removeEmptyDirs) => set({ removeEmptyDirs }),

  executeCleanup: async () => {
    const {
      result,
      markedIds,
      markedClutterIds,
      ignoredGroupIds,
      deleteMode,
      includeLivePhotoPairs,
      includeSidecars,
      preserveEarliestTimestamp,
      removeEmptyDirs,
    } = get();
    if (!result) return;

    const seenPaths = new Set<string>();
    const targets: CleanupFileTarget[] = [];

    for (const g of result.groups) {
      if (ignoredGroupIds[g.id]) continue;
      // Pick the first unmarked item in the group as the kept Original reference
      const keptItem = g.items.find((i) => !markedIds[i.id]) ?? g.items[0];
      for (const item of g.items) {
        if (markedIds[item.id] && !item.isProtected && !seenPaths.has(item.path)) {
          seenPaths.add(item.path);
          targets.push({
            path: item.path,
            expectedSize: item.size,
            expectedMtimeMs: item.mtimeMs,
            groupId: g.id,
            livePhotoPairPath: item.livePhotoPairPath,
            sidecarPaths: item.sidecarPaths ?? [],
            keepOriginalPath:
              keptItem && keptItem.path !== item.path ? keptItem.path : null,
          });
        }
      }
    }

    for (const c of result.clutterItems) {
      if (markedClutterIds[c.id] && !c.isProtected && !seenPaths.has(c.path)) {
        seenPaths.add(c.path);
        targets.push({
          path: c.path,
          expectedSize: c.size,
          expectedMtimeMs: c.mtimeMs,
          groupId: "clutter",
          livePhotoPairPath: null,
          sidecarPaths: c.sidecarPaths ?? [],
          keepOriginalPath: null,
        });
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
        includeSidecars,
        preserveEarliestTimestamp,
        removeEmptyDirs,
        scanRoots: result.roots,
        protectedRoots: result.protectedRoots ?? [],
      });

      const deletedPaths = new Set(
        report.outcomes.filter((o) => o.success).map((o) => o.path)
      );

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

      const nextClutterMarks = { ...markedClutterIds };
      const updatedClutter = result.clutterItems.filter((c) => {
        if (deletedPaths.has(c.path)) {
          delete nextClutterMarks[c.id];
          return false;
        }
        return true;
      });

      const updatedDupFolders = result.duplicateFolders
        .map((fg) => ({
          ...fg,
          folders: fg.folders.filter(
            (f) => !f.filePaths.every((fp) => deletedPaths.has(fp))
          ),
        }))
        .filter((fg) => fg.folders.length >= 2);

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
        clutterItems: updatedClutter,
        duplicateFolders: updatedDupFolders,
        stats: {
          ...result.stats,
          exactGroups: updatedGroups.filter((g) => g.matchKind === "exact").length,
          compressedGroups: updatedGroups.filter((g) => g.matchKind === "compressed").length,
          similarGroups: updatedGroups.filter((g) => g.matchKind === "similar").length,
          duplicateFolderGroups: updatedDupFolders.length,
          clutterItemsCount: updatedClutter.length,
          exactReclaimableBytes: exactReclaim,
          compressedReclaimableBytes: compReclaim,
          similarReclaimableBytes: simReclaim,
          totalReclaimableBytes: exactReclaim + compReclaim + simReclaim,
        },
      };

      // Persist reconciled session to SQLite so Recent Sessions reflects real remaining reclaimable bytes
      const reconciledResult = await api
        .updateSavedSession(updatedResult)
        .catch(() => updatedResult);

      const [quarantineBatches, cacheStats, savedSessions] = await Promise.all([
        api.listQuarantineBatches().catch(() => get().quarantineBatches),
        api.getCacheStats().catch(() => get().cacheStats),
        api.listSavedSessions().catch(() => get().savedSessions),
      ]);

      set({
        cleaning: false,
        result: reconciledResult,
        markedIds: nextMarks,
        markedClutterIds: nextClutterMarks,
        lastCleanupReport: report,
        quarantineBatches,
        cacheStats,
        savedSessions,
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
