import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  CacheStats,
  CleanupReport,
  CleanupRequest,
  DuplicateGroup,
  EnvironmentInfo,
  QuarantineBatch,
  SavedSessionSummary,
  ScanConfig,
  ScanProgress,
  ScanResult,
  SmartRule,
} from "../types";

export async function pickFolders(): Promise<string[]> {
  const selected = await open({
    directory: true,
    multiple: true,
    title: "Select folder(s) to scan for duplicates",
  });
  if (!selected) return [];
  return Array.isArray(selected) ? selected : [selected];
}

export async function pickSingleFolder(title: string): Promise<string | null> {
  const selected = await open({
    directory: true,
    multiple: false,
    title,
  });
  if (!selected || Array.isArray(selected)) return null;
  return selected;
}

export async function pickAuditExportPath(defaultName: string): Promise<string | null> {
  return save({
    defaultPath: defaultName,
    filters: [
      { name: "CSV Audit Log", extensions: ["csv"] },
      { name: "JSON Audit Log", extensions: ["json"] },
    ],
  });
}

export const api = {
  getEnvironmentInfo: () => invoke<EnvironmentInfo>("get_environment_info"),
  startScan: (config: ScanConfig) => invoke<ScanResult>("start_scan", { config }),
  cancelScan: () => invoke<void>("cancel_scan"),
  listSavedSessions: () => invoke<SavedSessionSummary[]>("list_saved_sessions"),
  loadSavedSession: (scanId: string) =>
    invoke<ScanResult | null>("load_saved_session", { scanId }),
  updateSavedSession: (result: ScanResult) =>
    invoke<ScanResult>("update_saved_session", { result }),
  deleteSavedSession: (scanId: string) =>
    invoke<void>("delete_saved_session", { scanId }),
  clearAllSessions: () => invoke<number>("clear_all_sessions"),
  pruneSessionsPolicy: (maxCount: number, maxAgeDays: number | null) =>
    invoke<number>("prune_sessions_policy", { maxCount, maxAgeDays }),
  getCacheStats: () => invoke<CacheStats>("get_cache_stats"),
  clearCache: () => invoke<void>("clear_cache"),
  computeSmartSelection: (groups: DuplicateGroup[], rule: SmartRule) =>
    invoke<[string, string][]>("compute_smart_selection", { groups, rule }),
  executeCleanup: (request: CleanupRequest) =>
    invoke<CleanupReport>("execute_cleanup", { request }),
  listQuarantineBatches: () => invoke<QuarantineBatch[]>("list_quarantine_batches"),
  restoreQuarantineBatch: (batchId: string) =>
    invoke<number>("restore_quarantine_batch", { batchId }),
  restoreQuarantineItem: (batchId: string, itemId: string) =>
    invoke<string>("restore_quarantine_item", { batchId, itemId }),
  purgeQuarantineBatch: (batchId: string) =>
    invoke<number>("purge_quarantine_batch", { batchId }),
  revealInFileManager: (path: string) =>
    invoke<void>("reveal_in_file_manager", { path }),
  saveTextFile: (path: string, contents: string) =>
    invoke<void>("save_text_file", { path, contents }),
  onScanProgress: (cb: (progress: ScanProgress) => void): Promise<UnlistenFn> =>
    listen<ScanProgress>("scan-progress", (e) => cb(e.payload)),
};
