import { displayPath } from './displayPath.ts'
import type { BatchGroup, BatchResult, FileEntry } from '../types'

function normalizedPath(path: string): string {
  return displayPath(path).replace(/\//g, '\\').replace(/\\+$/, '').toLowerCase()
}

function isWithinFolder(folder: string, root: string): boolean {
  const normalizedFolder = normalizedPath(folder)
  const normalizedRoot = normalizedPath(root)
  return normalizedFolder === normalizedRoot || normalizedFolder.startsWith(`${normalizedRoot}\\`)
}

function batchFileCount(groups: BatchGroup[]): number {
  return groups.reduce(
    (count, group) => count + group.files.filter((file) => file.source === 'batch').length,
    0,
  )
}

function withoutBatchFolder(group: BatchGroup, folder: string): BatchGroup | null {
  const files = group.files.filter(
    (file) => file.source !== 'batch' || !isWithinFolder(file.folder, folder),
  )
  const batchFiles = files.filter((file) => file.source === 'batch')
  if (batchFiles.length === 0) return null

  const mainFiles = files.filter((file) => file.source === 'main')
  const newest = files[0]
  const batchNewer =
    newest?.source === 'batch' &&
    mainFiles.length > 0 &&
    mainFiles.every((file) => newest.modifiedIso > file.modifiedIso)

  return {
    ...group,
    batchNewer,
    files: files.map((file, index): FileEntry => ({ ...file, isNewest: index === 0 })),
  }
}

function withoutBatchFolderFromGroups(groups: BatchGroup[], folder: string): BatchGroup[] {
  return groups.flatMap((group) => {
    const updated = withoutBatchFolder(group, folder)
    return updated ? [updated] : []
  })
}

export function removeBatchFolderResults(result: BatchResult, folder: string): BatchResult {
  const matchGroups = withoutBatchFolderFromGroups(result.matchGroups, folder)
  const possibleGroups = withoutBatchFolderFromGroups(result.possibleGroups, folder)
  const notInMain = withoutBatchFolderFromGroups(result.notInMain, folder)
  const unparsedBatch = result.unparsedBatch.filter((file) => !isWithinFolder(file.folder, folder))
  const batchMatched = batchFileCount(matchGroups) + batchFileCount(possibleGroups)
  const batchNotInMain = batchFileCount(notInMain)
  const batchUnparsed = unparsedBatch.length

  return {
    ...result,
    totalBatchFiles: batchMatched + batchNotInMain + batchUnparsed,
    matchGroups,
    possibleGroups,
    notInMain,
    unparsedBatch,
    counts: { batchMatched, batchNotInMain, batchUnparsed },
  }
}
