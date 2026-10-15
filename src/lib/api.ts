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
