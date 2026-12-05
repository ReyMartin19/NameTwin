import assert from 'node:assert/strict'
import test from 'node:test'
import { removeBatchFolderResults } from './batchResults.ts'
import type { BatchGroup, BatchResult, FileEntry, UnparsedFile } from '../types'

function file(
  name: string,
  folder: string,
  source: 'main' | 'batch',
  modifiedIso: string,
  isNewest = false,
): FileEntry {
  return {
    name,
    path: `${folder}\\${name}`,
    folder,
    ext: 'xlsx',
    kind: 'excel',
    modifiedIso,
    sizeBytes: 10,
    isNewest,
    source,
  }
}

function group(key: string, files: FileEntry[], batchNewer = false): BatchGroup {
  return { displayName: key, key, lowConfidence: false, batchNewer, files }
}

function unparsed(folder: string): UnparsedFile {
  return {
    name: 'unknown.xlsx',
    path: `${folder}\\unknown.xlsx`,
    folder,
    ext: 'xlsx',
    kind: 'excel',
    modifiedIso: '2024-01-01T00:00:00Z',
    sizeBytes: 10,
  }
}

function result(
  matchGroups: BatchGroup[],
  notInMain: BatchGroup[],
  unparsedBatch: UnparsedFile[] = [],
): BatchResult {
  const batchMatched = matchGroups.reduce(
    (count, item) => count + item.files.filter((entry) => entry.source === 'batch').length,
    0,
  )
  const batchNotInMain = notInMain.reduce(
    (count, item) => count + item.files.filter((entry) => entry.source === 'batch').length,
    0,
  )
  return {
    totalMainFiles: 1,
    totalBatchFiles: batchMatched + batchNotInMain + unparsedBatch.length,
    skippedItems: 0,
    matchGroups,
    possibleGroups: [],
    notInMain,
    unparsedBatch,
    counts: { batchMatched, batchNotInMain, batchUnparsed: unparsedBatch.length },
  }
}

test('removing a batch folder retains other folders and updates batch counts', () => {
  const scanned = result(
    [],
    [
      group('new name', [
        file('first.xlsx', '\\\\?\\C:\\Batch A\\Nested', 'batch', '2024-01-02T00:00:00Z'),
        file('second.xlsx', 'C:\\Batch B', 'batch', '2024-01-03T00:00:00Z'),
      ]),
      group('separate name', [
        file('third.xlsx', 'C:\\Batch A-other', 'batch', '2024-01-04T00:00:00Z'),
      ]),
    ],
    [unparsed('C:\\Batch A'), unparsed('C:\\Batch B')],
  )

  const updated = removeBatchFolderResults(scanned, 'C:\\Batch A')

  assert.deepEqual(updated.notInMain.map((item) => item.key), ['new name', 'separate name'])
  assert.deepEqual(updated.notInMain[0].files.map((item) => item.name), ['second.xlsx'])
  assert.deepEqual(updated.unparsedBatch.map((item) => item.folder), ['C:\\Batch B'])
  assert.equal(updated.totalBatchFiles, 3)
  assert.deepEqual(updated.counts, { batchMatched: 0, batchNotInMain: 2, batchUnparsed: 1 })
})

test('removing the newest batch file updates match flags and drops empty groups', () => {
  const scanned = result(
    [
      group(
        'matched name',
        [
          file('newest.xlsx', 'C:\\Batch A', 'batch', '2024-07-01T00:00:00Z', true),
          file('main.xlsx', 'C:\\Main', 'main', '2024-06-01T00:00:00Z'),
          file('remaining.xlsx', 'C:\\Batch B', 'batch', '2024-05-01T00:00:00Z'),
        ],
        true,
      ),
      group('removed name', [
        file('only.xlsx', 'C:\\Batch A', 'batch', '2024-04-01T00:00:00Z', true),
      ]),
    ],
    [],
  )

  const updated = removeBatchFolderResults(scanned, 'C:\\Batch A')

  assert.equal(updated.matchGroups.length, 1)
  assert.deepEqual(updated.matchGroups[0].files.map((item) => item.name), ['main.xlsx', 'remaining.xlsx'])
  assert.equal(updated.matchGroups[0].files[0].isNewest, true)
  assert.equal(updated.matchGroups[0].files[1].isNewest, false)
  assert.equal(updated.matchGroups[0].batchNewer, false)
  assert.equal(updated.totalBatchFiles, 1)
  assert.deepEqual(updated.counts, { batchMatched: 1, batchNotInMain: 0, batchUnparsed: 0 })
})
