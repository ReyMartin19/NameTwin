export type FileKind = 'excel' | 'word'

/**
 * Which side of a batch check a file came from. Absent in the duplicate finder,
 * where every folder is scanned the same way.
 */
export type FileSource = 'main' | 'batch'

export interface FileEntry {
  name: string
  path: string
  folder: string
  ext: string
  kind: FileKind
  modifiedIso: string
  sizeBytes: number
  isNewest: boolean
  source?: FileSource | null
}

export interface Group {
  displayName: string
  key: string
  lowConfidence: boolean
  files: FileEntry[]
}

/** A group from the batch check, which also reports whether the newest file
 *  in it came from the new batch. */
export interface BatchGroup {
  displayName: string
  key: string
  lowConfidence: boolean
  batchNewer: boolean
  files: FileEntry[]
}

export interface BatchCounts {
  batchMatched: number
  batchNotInMain: number
  batchUnparsed: number
}

export interface UnparsedFile {
  name: string
  path: string
  folder: string
  ext: string
  kind: FileKind
  modifiedIso: string
  sizeBytes: number
}

export interface ScanResult {
  totalFiles: number
  skippedItems: number
  exactGroups: Group[]
  possibleGroups: Group[]
  unparsed: UnparsedFile[]
}

export interface BatchResult {
  totalMainFiles: number
  totalBatchFiles: number
  skippedItems: number
  /** Keys present on both sides. */
  matchGroups: BatchGroup[]
  /** Batch keys only a fuzzy match would pair with a main key. */
  possibleGroups: BatchGroup[]
  /** Batch keys with no main counterpart, grouped so batch-internal duplicates
   *  stay together. */
  notInMain: BatchGroup[]
  unparsedBatch: UnparsedFile[]
  counts: BatchCounts
}

/** Which of the two scans is running, so the UI can say so. */
export type ScanPhase = 'main' | 'batch'

export interface ScanProgress {
  filesSeen: number
  foldersVisited: number
  phase: ScanPhase
}

export type AppMode = 'duplicates' | 'batch'

export type ThemeChoice = 'system' | 'light' | 'dark'

export interface Settings {
  folders: string[]
  noiseWords: string[]
  fuzzy: boolean
  theme: ThemeChoice
  /** The cleaned folder the batch check compares against. */
  mainFolder?: string | null
}

export const SCAN_PROGRESS_EVENT = 'scan-progress'
