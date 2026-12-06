import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { BatchResult, ScanProgress, ScanResult, Settings } from '../types'
import { SCAN_PROGRESS_EVENT } from '../types'

export function scanFolders(
  paths: string[],
  noiseWords: string[],
  fuzzy: boolean,
): Promise<ScanResult> {
  return invoke<ScanResult>('scan_folders', { paths, noiseWords, fuzzy })
}
export function cancelScan(): Promise<boolean> {
  return invoke<boolean>('cancel_scan')
}

/**
 * Compares new batch folders against a cleaned main folder.
 *
 * Runs on a blocking worker thread, so the returned promise settles when both
 * walks are done. Progress arrives on the shared `scan-progress` event, tagged
 * with the phase so the UI can say which side is being read.
 */
export function checkBatch(
  mainFolder: string,
  batchFolders: string[],
  noiseWords: string[],
  fuzzy: boolean,
): Promise<BatchResult> {
  return invoke<BatchResult>('check_batch', { mainFolder, batchFolders, noiseWords, fuzzy })
}

export function openFile(path: string): Promise<void> {
  return invoke<void>('open_file', { path })
}

export function showInFolder(path: string): Promise<void> {
  return invoke<void>('show_in_folder', { path })
}

export function loadSettings(): Promise<Settings> {
  return invoke<Settings>('load_settings')
}

export function saveSettings(settings: Settings): Promise<void> {
  return invoke<void>('save_settings', { settings })
}

/**
 * Writes the whole scan result to `savePath` as UTF-8 CSV with a BOM.
 *
 * The Rust side does the writing, so the entire result is handed back to the
 * backend: what lands on disk always matches the scan, never the current
 * search or type filter.
 */
export function exportCsv(result: ScanResult, savePath: string): Promise<void> {
  return invoke<void>('export_csv', { result, savePath })
}

/**
 * Writes a whole batch result to `savePath` as UTF-8 CSV with a BOM.
 *
 * Like the duplicate export this hands the full result to the backend, so the
 * search, type and "only where batch is newer" filters never affect the file.
 */
export function exportBatchCsv(result: BatchResult, savePath: string): Promise<void> {
  return invoke<void>('export_batch_csv', { result, savePath })
}

export function onScanProgress(
  handler: (progress: ScanProgress) => void,
): Promise<UnlistenFn> {
  return listen<ScanProgress>(SCAN_PROGRESS_EVENT, (event) => handler(event.payload))
}

import type { ExistingFile, ExecutionPlan, JournalPhase, RenameApplyResult, RenameListResult, RenamePlan, RenameRecoveryInfo, RenameRules, RenameSource } from '../types'

export function renameListFiles(
  paths: string[],
  includeSubfolders: boolean,
  fileTypes: 'office' | 'all',
): Promise<RenameListResult> {
  return invoke<RenameListResult>('rename_list_files', { paths, includeSubfolders, fileTypes })
}

export interface RenameCsvRow {
  status: string
  oldName: string
  newName: string
  folder: string
  reason: string
}

export function exportRenameCsv(rows: RenameCsvRow[], savePath: string): Promise<void> {
  return invoke<void>('export_rename_csv', { rows, savePath })
}

export function renamePlan(
  files: RenameSource[],
  existingFiles: ExistingFile[],
  rules: RenameRules,
): Promise<RenamePlan> {
  return invoke<RenamePlan>('rename_plan', { files, existingFiles, rules })
}

export function renameBuildExecutionPlan(
  plan: RenamePlan,
  existingFiles: ExistingFile[],
): Promise<ExecutionPlan> {
  return invoke<ExecutionPlan>('rename_build_execution_plan', { plan, existingFiles })
}

export function renameRecheck(plan: ExecutionPlan): Promise<void> {
  return invoke<void>('rename_recheck', { plan })
}

export function renameApply(plan: ExecutionPlan): Promise<RenameApplyResult> {
  return invoke<RenameApplyResult>('rename_apply', { plan })
}

export function renameCancel(): Promise<boolean> {
  return invoke<boolean>('rename_cancel')
}

export function renameRecoveryInfo(): Promise<RenameRecoveryInfo> {
  return invoke<RenameRecoveryInfo>('rename_recovery_info')
}

export function renameRecover(journalPath: string): Promise<JournalPhase> {
  return invoke<JournalPhase>('rename_recover', { journalPath })
}

export function renameUndo(journalPath: string): Promise<void> {
  return invoke<void>('rename_undo', { journalPath })
}

export function renameDeleteJournal(journalPath: string): Promise<void> {
  return invoke<void>('rename_delete_journal', { journalPath })
}