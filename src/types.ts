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

export type AppMode = 'duplicates' | 'batch' | 'rename'

export type ThemeChoice = 'light' | 'dark'

export type CaseMode = 'titleCase' | 'uppercase' | 'lowercase' | 'sentenceCase'
export type TextPosition = 'start' | 'end'
export type NameOrderDirection = 'lastFirstToFirstLast' | 'firstLastToLastFirst'

export type RenameOperation =
  | { type: 'changeCase'; options: { mode: CaseMode } }
  | { type: 'addText'; options: { text: string; position: TextPosition; separator: string } }
  | {
      type: 'findReplace'
      options: { find: string; replacement: string; matchCase: boolean; wholeWord: boolean }
    }
  | { type: 'removeJunk'; options: { removeCopyMarkers: boolean; words: string[] } }
  | {
      type: 'tidy'
      options: {
        trimEnds: boolean
        collapseSpaces: boolean
        underscoresToSpaces: boolean
        commaSpacing: boolean
        removeTrailingDotOrSpace: boolean
      }
    }
  | { type: 'nameOrder'; options: { direction: NameOrderDirection } }
  | { type: 'lowercaseExtension' }

export interface RenameRule {
  enabled: boolean
  operation: RenameOperation
}

export interface RenameRules {
  rules: RenameRule[]
  keepAsWritten: string[]
  lowercaseParticles: boolean
  particles: string[]
}

export interface Settings {
  folders: string[]
  noiseWords: string[]
  fuzzy: boolean
  theme: ThemeChoice
  /** The cleaned folder the batch check compares against. */
  mainFolder?: string | null
  renameFolders?: string[]
  renameRules?: RenameRules
}

export interface RenameSource {
  path: string
  folder: string
  name: string
  sizeBytes: number
  modifiedUnixMs: number
}

export interface RenameListResult {
  files: RenameSource[]
  skippedUnsupported: number
}

export interface ExistingFile {
  path: string
  folder: string
  name: string
}

export type PlanStatus = 'willChange' | 'unchanged' | 'conflict' | 'problem'

export interface PlannedRename {
  path: string
  folder: string
  oldName: string
  newName: string
  sizeBytes: number
  modifiedUnixMs: number
  status: PlanStatus
  reason?: string | null
  lowConfidence: boolean
}

export interface PlanCounts {
  willChange: number
  unchanged: number
  conflicts: number
  problems: number
}

export interface RenamePlan {
  rows: PlannedRename[]
  counts: PlanCounts
}

export interface ExecutionStep {
  fileIndex: number
  fromPath: string
  toPath: string
  usesTemporaryName: boolean
}

export interface PlannedFileMove {
  originalPath: string
  targetPath: string
  sizeBytes: number
  modifiedUnixMs: number
}

export interface ExecutionPlan {
  files: PlannedFileMove[]
  steps: ExecutionStep[]
}

export type JournalPhase =
  | 'applying'
  | 'recovering'
  | 'committed'
  | 'undoing'
  | 'undone'
  | 'rolledBack'
  | 'canceled'
  | 'completedWithFailures'

export interface ApplyFailure {
  fileIndex: number
  sourcePath: string
  targetPath: string
  message: string
}

export interface RenameApplyResult {
  journalPath: string
  phase: JournalPhase
  renamed: number
  failed: number
  skipped: number
  failures: ApplyFailure[]
}

export interface JournalSummary {
  path: string
  phase: JournalPhase
  renamed: number
  failed: number
  skipped: number
  failures: ApplyFailure[]
  interrupted: boolean
  folders: string[]
}

export interface LeftoverTempFile {
  path: string
  folder: string
  originalName?: string | null
  originalPath?: string | null
  journalPath?: string | null
}

export interface UnreadableJournal {
  path: string
  fileName: string
  reason: string
}

export interface RenameRecoveryInfo {
  interrupted: JournalSummary[]
  leftoverTempFiles: LeftoverTempFile[]
  unreadableJournals: UnreadableJournal[]
  history: JournalSummary[]
}

export const SCAN_PROGRESS_EVENT = 'scan-progress'
