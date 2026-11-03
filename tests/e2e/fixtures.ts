import type { MockSettings } from './mockTauri'

export const baseSettings: MockSettings = {
  folders: [],
  noiseWords: [
    'service',
    'record',
    'records',
    'sr',
    'copy',
    'final',
    'scanned',
    'scan',
    'scans',
    'updated',
    'latest',
    'new',
    'old',
    'file',
    'form',
    'employee',
    'emp',
  ],
  fuzzy: false,
  theme: 'dark',
  mainFolder: null,
}

export const folders = [
  'C:\\Users\\Rey\\Documents\\LATEST',
  'C:\\Users\\Rey\\Documents\\Archive 2024',
]

export const manyFolders = [
  'C:\\Users\\Rey\\Documents\\LATEST',
  'C:\\Users\\Rey\\Documents\\Archive 2024',
  'C:\\Users\\Rey\\Documents\\Client records and signed employment contracts archive 2024-2026',
  'C:\\Users\\Rey\\OneDrive - Northwind\\Shared\\HR\\Onboarding\\Scanned forms\\2026',
  'D:\\Backups\\Finance\\Quarterly reconciliations\\Final copies',
  'D:\\Backups\\Finance\\Quarterly reconciliations\\Final copies\\Reviewed by legal',
  'C:\\Users\\Rey\\Desktop\\Misc',
]

export const mainFolder =
  'C:\\Users\\Rey\\Documents\\Employee records\\Master list'

export const batchFolders = [
  'C:\\Users\\Rey\\Downloads\\New batch - October 2026',
  'C:\\Users\\Rey\\Downloads\\New batch - November 2026',
]

function file(
  name: string,
  folder: string,
  ext: string,
  kind: 'excel' | 'word',
  modifiedIso: string,
  sizeBytes: number,
  isNewest: boolean,
  source?: 'main' | 'batch',
) {
  return {
    name,
    path: `${folder}\\${name}`,
    folder,
    ext,
    kind,
    modifiedIso,
    sizeBytes,
    isNewest,
    source: source ?? null,
  }
}

export const duplicateResult = {
  totalFiles: 1284,
  skippedItems: 3,
  exactGroups: [
    {
      displayName: 'Smith, John',
      key: 'smith john',
      lowConfidence: false,
      files: [
        file(
          'Smith, John - Employee form.xlsx',
          folders[0],
          'xlsx',
          'excel',
          '2026-10-28T10:14:00Z',
          184_320,
          true,
        ),
        file(
          'Smith John Employee form copy.xlsx',
          folders[1],
          'xlsx',
          'excel',
          '2025-04-02T09:02:00Z',
          181_760,
          false,
        ),
      ],
    },
    {
      displayName: 'Garcia, Maria',
      key: 'garcia maria',
      lowConfidence: false,
      files: [
        file(
          'Garcia, Maria - Contract.docx',
          folders[0],
          'docx',
          'word',
          '2026-09-12T13:45:00Z',
          96_512,
          true,
        ),
        file(
          'Garcia Maria Contract final.docx',
          folders[1],
          'docx',
          'word',
          '2024-11-30T16:20:00Z',
          94_208,
          false,
        ),
      ],
    },
  ],
  possibleGroups: [
    {
      displayName: 'Chen, David',
      key: 'chen david',
      lowConfidence: true,
      files: [
        file(
          'Chen, David - Onboarding form.xlsx',
          folders[0],
          'xlsx',
          'excel',
          '2026-08-03T08:30:00Z',
          74_240,
          true,
        ),
        file(
          'Chen David Onboarding form scanned.xlsx',
          folders[1],
          'xlsx',
          'excel',
          '2025-01-19T11:10:00Z',
          73_984,
          false,
        ),
      ],
    },
  ],
  unparsed: [],
}

export const batchResult = {
  totalMainFiles: 2140,
  totalBatchFiles: 326,
  skippedItems: 1,
  matchGroups: [
    {
      displayName: 'Smith, John',
      key: 'smith john',
      lowConfidence: false,
      batchNewer: true,
      files: [
        file(
          'Smith, John - Employee form.xlsx',
          mainFolder,
          'xlsx',
          'excel',
          '2024-06-10T09:00:00Z',
          182_272,
          false,
          'main',
        ),
        file(
          'Smith John Employee form copy.xlsx',
          batchFolders[0],
          'xlsx',
          'excel',
          '2026-10-27T15:20:00Z',
          184_320,
          true,
          'batch',
        ),
      ],
    },
  ],
  possibleGroups: [
    {
      displayName: 'Garcia, Maria',
      key: 'garcia maria',
      lowConfidence: true,
      batchNewer: false,
      files: [
        file(
          'Garcia, Maria - Contract.docx',
          mainFolder,
          'docx',
          'word',
          '2026-09-12T13:45:00Z',
          96_512,
          true,
          'main',
        ),
        file(
          'Garcia Maria Contract scanned.docx',
          batchFolders[1],
          'docx',
          'word',
          '2024-11-30T16:20:00Z',
          94_208,
          false,
          'batch',
        ),
      ],
    },
  ],
  notInMain: [
    {
      displayName: 'Okafor, Ada',
      key: 'okafor ada',
      lowConfidence: false,
      batchNewer: true,
      files: [
        file(
          'Okafor, Ada - New starter form.xlsx',
          batchFolders[0],
          'xlsx',
          'excel',
          '2026-11-01T10:05:00Z',
          88_064,
          true,
          'batch',
        ),
      ],
    },
  ],
  unparsedBatch: [],
  counts: { batchMatched: 180, batchNotInMain: 137, batchUnparsed: 9 },
}
