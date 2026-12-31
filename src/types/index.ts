export type MediaCategory = "image" | "video" | "other";
export type MatchKind = "exact" | "compressed" | "similar";
export type ItemRole = "original" | "exactCopy" | "compressedCopy" | "similarCopy";
export type SmartRule =
  | "smartKeep"
  | "highestQuality"
  | "sharpest"
  | "oldest"
  | "newest"
  | "shortestPath";
export type DeleteMode = "trash" | "quarantine" | "hardlink" | "permanent";
export type ClutterKind = "screenshot" | "blurryPhoto" | "spaceHog";
export type ActiveBucket =
  | "overview"
  | "exact"
  | "compressed"
  | "similar"
  | "folders"
  | "clutter"
  | "quarantine";
export type MediaFilter = "all" | MediaCategory;
export type SortOption = "reclaimable" | "count" | "largest" | "similarity";

export interface ScanConfig {
  roots: string[];
  protectedRoots: string[];
  compareAcrossRootsOnly: boolean;
  includeCompressed: boolean;
  includeSimilar: boolean;
  similarityThreshold: number;
  ignoreSystemJunk: boolean;
  skipCloudPlaceholders: boolean;
  scanClutter: boolean;
  minFileSizeBytes: number;
  maxFileSizeBytes: number | null;
  excludePatterns: string[];
  preferredFolders: string[];
}

export interface MediaMetadata {
  width: number | null;
  height: number | null;
  durationSec: number | null;
  bitrateBps: number | null;
  videoCodec: string | null;
  fps: number | null;
  formatLabel: string;
  hasExif: boolean;
  dateTaken: string | null;
  cameraModel: string | null;
  hasGps: boolean;
  orientation: number;
  sharpnessScore: number | null;
}

export interface CompressionDetails {
  ssim: number;
  sizeReductionPct: number;
  downscaled: boolean;
  reencoded: boolean;
  exifStripped: boolean;
  lowerBitrate: boolean;
  trimmed: boolean;
  summaryLabel: string;
}

export interface DuplicateItem {
  id: string;
  path: string;
  root: string;
  relPath: string;
  parentRel: string;
  fileName: string;
  extension: string;
  size: number;
  mtimeMs: number;
  category: MediaCategory;
  meta: MediaMetadata;
  role: ItemRole;
  isRecommendedKeep: boolean;
  keepReasons: string[];
  qualityScore: number;
  similarityPct: number;
  compression: CompressionDetails | null;
  livePhotoPairPath: string | null;
  sidecarPaths: string[];
  isProtected: boolean;
  isSharpest: boolean;
}

export interface DuplicateGroup {
  id: string;
  matchKind: MatchKind;
  category: MediaCategory;
  items: DuplicateItem[];
  reclaimableBytes: number;
  totalBytes: number;
  avgSimilarityPct: number;
}

export interface DuplicateFolderEntry {
  folderPath: string;
  relPath: string;
  isProtected: boolean;
  filePaths: string[];
}

export interface DuplicateFolderGroup {
  id: string;
  fileCount: number;
  folderBytes: number;
  reclaimableBytes: number;
  folders: DuplicateFolderEntry[];
}

export interface ClutterItem {
  id: string;
  path: string;
  relPath: string;
  parentRel: string;
  fileName: string;
  extension: string;
  size: number;
  mtimeMs: number;
  category: MediaCategory;
  meta: MediaMetadata;
  clutterKind: ClutterKind;
  reason: string;
  isProtected: boolean;
  sidecarPaths: string[];
}

export interface FolderWaste {
  folderPath: string;
  duplicateCount: number;
  reclaimableBytes: number;
}

export interface ScanStats {
  totalFilesScanned: number;
  totalFoldersScanned: number;
  totalBytesScanned: number;
  exactGroups: number;
  compressedGroups: number;
  similarGroups: number;
  exactReclaimableBytes: number;
  compressedReclaimableBytes: number;
  similarReclaimableBytes: number;
  totalReclaimableBytes: number;
  imageReclaimableBytes: number;
  videoReclaimableBytes: number;
  otherReclaimableBytes: number;
  skippedUnreadable: number;
  skippedCloudPlaceholders: number;
  duplicateFolderGroups: number;
  clutterItemsCount: number;
  durationMs: number;
  ffmpegAvailable: boolean;
}

export interface ScanProgress {
  scanId: string;
  phase: string;
  message: string;
  filesDiscovered: number;
  filesProcessed: number;
  foldersScanned: number;
  groupsFound: number;
  reclaimableBytes: number;
  percent: number;
  phaseCompleted: number;
  phaseTotal: number;
  etaSeconds: number | null;
  itemsPerSec: number | null;
  currentItem: string | null;
  awakeLockActive: boolean;
}

export interface ScanResult {
  scanId: string;
  roots: string[];
  protectedRoots: string[];
  createdAt: string;
  stats: ScanStats;
  groups: DuplicateGroup[];
  duplicateFolders: DuplicateFolderGroup[];
  clutterItems: ClutterItem[];
  topWastedFolders: FolderWaste[];
}

export interface SavedSessionSummary {
  scanId: string;
  roots: string[];
  createdAt: string;
  totalGroups: number;
  reclaimableBytes: number;
}

export interface CleanupFileTarget {
  path: string;
  expectedSize: number;
  expectedMtimeMs: number;
  groupId: string;
  livePhotoPairPath: string | null;
  sidecarPaths: string[];
  keepOriginalPath: string | null;
}

export interface CleanupRequest {
  mode: DeleteMode;
  targets: CleanupFileTarget[];
  quarantineRoot: string | null;
  includeLivePhotoPairs: boolean;
  includeSidecars: boolean;
  preserveEarliestTimestamp: boolean;
  removeEmptyDirs: boolean;
  scanRoots: string[];
  protectedRoots: string[];
}

export interface CleanupItemOutcome {
  path: string;
  success: boolean;
  bytesFreed: number;
  quarantinedTo: string | null;
  error: string | null;
}

export interface CleanupReport {
  batchId: string;
  mode: DeleteMode;
  succeeded: number;
  failed: number;
  bytesFreed: number;
  emptyDirsRemoved: number;
  timestampsPreserved: number;
  outcomes: CleanupItemOutcome[];
}

export interface QuarantineItemRecord {
  id: string;
  batchId: string;
  originalPath: string;
  quarantinedPath: string;
  size: number;
  restored: boolean;
}

export interface QuarantineBatch {
  batchId: string;
  createdAt: string;
  totalItems: number;
  activeItems: number;
  totalBytes: number;
  items: QuarantineItemRecord[];
}

export interface EnvironmentInfo {
  ffmpegAvailable: boolean;
  ffprobeAvailable: boolean;
  platform: string;
  cacheDir: string;
}

export interface CacheStats {
  dbBytes: number;
  thumbnailsBytes: number;
  thumbnailsCount: number;
  quarantineBytes: number;
  sessionsCount: number;
  fingerprintsCount: number;
}
