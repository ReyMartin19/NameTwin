<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import BannerStack from './components/BannerStack.vue'
import BatchPanel from './components/BatchPanel.vue'
import GroupList from './components/GroupList.vue'
import NoiseWordsDialog from './components/NoiseWordsDialog.vue'
import RenamePanel from './components/RenamePanel.vue'
import ResultsToolbar from './components/ResultsToolbar.vue'
import SourcesPanel from './components/SourcesPanel.vue'
import ThemeButton from './components/ThemeButton.vue'
import UnparsedList from './components/UnparsedList.vue'
import {
  cancelScan,
  exportCsv,
  loadSettings,
  onScanProgress,
  openFile,
  saveSettings,
  scanFolders,
  showInFolder,
} from './lib/api'
import { formatCount } from './lib/format'
import type {
  AppMode,
  Group,
  RenameRules,
  ScanProgress,
  ScanResult,
  Settings,
  ThemeChoice,
} from './types'

type TypeFilter = 'all' | 'excel' | 'word'
type SortMode = 'name' | 'size'

const DEFAULT_NOISE_WORDS = [
  'service', 'record', 'records', 'sr', 'copy', 'final', 'scanned', 'scan', 'scans',
  'updated', 'latest', 'new', 'old', 'file', 'form', 'employee', 'emp',
]

const mode = ref<AppMode>('duplicates')
const folders = ref<string[]>([])
/** The cleaned folder the batch check compares against, remembered between
 *  launches. Shared noise words and the fuzzy toggle apply to both modes. */
const mainFolder = ref<string | null>(null)
const noiseWords = ref<string[]>([...DEFAULT_NOISE_WORDS])
const fuzzy = ref(false)
const theme = ref<ThemeChoice>('light')

const defaultRenameRules: RenameRules = {
  rules: [
    { enabled: false, operation: { type: 'changeCase', options: { mode: 'titleCase' } } },
    { enabled: false, operation: { type: 'addText', options: { text: '', position: 'start', separator: ' ' } } },
    { enabled: false, operation: { type: 'findReplace', options: { find: '', replacement: '', matchCase: false, wholeWord: false } } },
    { enabled: false, operation: { type: 'removeJunk', options: { removeCopyMarkers: true, words: [...DEFAULT_NOISE_WORDS] } } },
    { enabled: false, operation: { type: 'tidy', options: { trimEnds: true, collapseSpaces: true, underscoresToSpaces: true, commaSpacing: true, removeTrailingDotOrSpace: true } } },
    { enabled: false, operation: { type: 'nameOrder', options: { direction: 'lastFirstToFirstLast' } } },
    { enabled: false, operation: { type: 'lowercaseExtension' } },
  ],
  keepAsWritten: [],
  lowercaseParticles: false,
  particles: ['al', 'ap', 'da', 'de', 'de la', 'del', 'di', 'du', 'el', 'la', 'le', 'van', 'von'],
}
const renameFolders = ref<string[]>([])
const renameRules = ref<RenameRules>(structuredClone(defaultRenameRules))
const renameBusy = ref(false)

const scanning = ref(false)
const progress = ref<ScanProgress>({ filesSeen: 0, foldersVisited: 0, phase: 'main' })
const result = ref<ScanResult | null>(null)
let scannedFolders: string[] = []
const error = ref('')
const notice = ref('')

const exporting = ref(false)
const exportedPath = ref('')

const search = ref('')
const typeFilter = ref<TypeFilter>('all')
const sortMode = ref<SortMode>('name')

const noiseDialogOpen = ref(false)
type TourId = 'duplicates' | 'batch' | 'rename-setup' | 'rename-rules' | 'rename-preview'
const activeTour = ref<TourId | null>(null)
const tourStep = ref(0)
const duplicatesTourTrigger = ref<HTMLButtonElement | null>(null)
const batchTourTrigger = ref<HTMLButtonElement | null>(null)
const tourPopover = ref<HTMLElement | null>(null)
const tourNextButton = ref<HTMLButtonElement | null>(null)
const tourSpotlight = ref<{ top: number; left: number; right: number; bottom: number } | null>(null)
const tourPosition = ref({ left: 16, top: 16 })

const duplicatesTourSteps = [
  {
    title: 'Choose folders',
    target: '.sources.duplicates .sources-area .source-btn',
    description: 'Add one or more folders. NameTwin scans the supported files in those folders and compares their names.',
  },
  {
    title: 'Choose how names are compared',
    target: '.sources.duplicates .fuzzy-control',
    description: 'Exact matching is always available. Turn on Fuzzy to include near-matches, and adjust Noise words to ignore common words in file names.',
  },
  {
    title: 'Start the scan',
    target: '.sources.duplicates .primary-action',
    description: 'Press Scan after adding folders. You can cancel a scan while it is running.',
  },
  {
    title: 'Review your results',
    target: '.duplicate-results .results-heading',
    description: 'Browse duplicate groups and possible matches, search or sort the list, then open a file, reveal it in its folder, or export the results.',
  },
] as const

const batchTourSteps = [
  {
    title: 'Choose the main folder',
    target: '.sources.batch-source .batch-col:first-child .source-btn',
    description: 'Select the folder with the existing files you want to compare against.',
  },
  {
    title: 'Add batch folders',
    target: '.sources.batch-source .batch-col:last-child .source-btn',
    description: 'Add one or more folders containing the new files to check against the main folder.',
  },
  {
    title: 'Choose matching options',
    target: '.sources.batch-source .fuzzy-control',
    description: 'Exact matching is always available. Turn on Fuzzy to include near-matches, and adjust Noise words to ignore common words in file names.',
  },
  {
    title: 'Check the batch',
    target: '.sources.batch-source .primary-action',
    description: 'Press Check batch to compare file names. You can cancel while the check is running.',
  },
  {
    title: 'Review your results',
    target: '.batch-results .results-heading',
    description: 'Browse matches, possible matches, files not in the main folder, and unparsed names. Search, sort, or export the results.',
  },
] as const

const renameSetupTourSteps = [
  {
    title: 'Choose file types',
    target: '.folders-card .setup-file-types',
    description: 'Choose Excel and Word files only, or include all file types in the preview.',
  },
  {
    title: 'Add folders',
    target: '.folders-card .setup-folder-picker',
    description: 'Add one or more folders. Folder chips show the selected folder names; remove a folder with ×.',
  },
  {
    title: 'Check the file counts',
    target: '.folders-card .setup-stats',
    description: 'These counts summarize the loaded files and preview outcomes, including conflicts and problems.',
  },
] as const

const renameRulesTourSteps = [
  {
    title: 'Enable a rule',
    target: '.rules-card .rule-first .rule-toggle',
    description: 'Rules are off until enabled. Turn on only the changes you want applied to file names.',
  },
  {
    title: 'Configure its options',
    target: '.rules-card .rule-first .rule-options',
    description: 'Each rule has its own settings. For example, choose the casing style here.',
  },
  {
    title: 'Set rule order',
    target: '.rules-card .rule-order',
    description: 'Use the arrow buttons to reorder rules. Each enabled rule is applied in the displayed order.',
  },
] as const

const renamePreviewTourSteps = [
  {
    title: 'Preview or history',
    target: '.preview-card .tabs',
    description: 'Switch between the proposed rename preview and previous rename batches.',
  },
  {
    title: 'Filter the preview',
    target: '.preview-card .preview-filters',
    description: 'Search, filter by status, and sort the proposed file names.',
  },
  {
    title: 'Review and apply',
    target: '.preview-card .preview-actions',
    description: 'Only checked “Will change” rows are applied. Refresh to detect external file changes, or export the preview.',
  },
] as const

const currentTourSteps = computed(() =>
  activeTour.value === 'batch'
    ? batchTourSteps
    : activeTour.value === 'rename-setup'
      ? renameSetupTourSteps
      : activeTour.value === 'rename-rules'
        ? renameRulesTourSteps
        : activeTour.value === 'rename-preview'
          ? renamePreviewTourSteps
          : duplicatesTourSteps,
)
const currentTourStep = computed(() => currentTourSteps.value[tourStep.value])

let unlisten: (() => void) | null = null
let settingsReady = false

/* ---------- theme ---------- */

function applyTheme() {
  document.documentElement.dataset.theme = theme.value === 'dark' ? 'dark' : 'light'
}

/** The compact header button toggles between light and dark themes. */
function onThemeChange(next: ThemeChoice) {
  theme.value = next
  applyTheme()
}

/* ---------- persistence ---------- */

function currentSettings(): Settings {
  return {
    folders: folders.value,
    noiseWords: noiseWords.value,
    fuzzy: fuzzy.value,
    theme: theme.value,
    mainFolder: mainFolder.value,
    renameFolders: renameFolders.value,
    renameRules: renameRules.value,
  }
}

async function persist() {
  if (!settingsReady) return
  try {
    await saveSettings(currentSettings())
  } catch (e) {
    console.error('could not save settings', e)
  }
}

watch([folders, noiseWords, fuzzy, theme, mainFolder, renameFolders, renameRules], persist, { deep: true })

/* ---------- mode ---------- */

function onModeChange(next: AppMode) {
  mode.value = next
  dismissError()
  dismissNotice()
  exportedPath.value = ''
}

function updateTourPosition() {
  const step = currentTourStep.value
  if (!step) return
  const selector = step.target
  const target = document.querySelector<HTMLElement>(selector)
  if (!target) {
    tourSpotlight.value = null
    return
  }

  const rect = target.getBoundingClientRect()
  const padding = 6
  const left = Math.max(0, rect.left - padding)
  const top = Math.max(0, rect.top - padding)
  const right = Math.min(window.innerWidth, rect.right + padding)
  const bottom = Math.min(window.innerHeight, rect.bottom + padding)
  tourSpotlight.value = { top, left, right, bottom }

  const popoverWidth = Math.min(360, window.innerWidth - 32)
  const popoverHeight = tourPopover.value?.offsetHeight ?? 210
  const belowTop = bottom + 12
  const nextTop = belowTop + popoverHeight <= window.innerHeight - 16
    ? belowTop
    : Math.max(16, top - popoverHeight - 12)
  const nextLeft = Math.min(
    Math.max(16, rect.left),
    Math.max(16, window.innerWidth - popoverWidth - 16),
  )
  tourPosition.value = { left: nextLeft, top: nextTop }
}

async function showTourStep() {
  await nextTick()
  const step = currentTourStep.value
  if (!step) return
  const target = document.querySelector<HTMLElement>(step.target)
  target?.scrollIntoView({ block: 'nearest', inline: 'nearest', behavior: 'smooth' })
  updateTourPosition()
  await nextTick()
  tourNextButton.value?.focus()
}

async function openTour(tour: TourId) {
  activeTour.value = tour
  tourStep.value = 0
  window.addEventListener('resize', updateTourPosition)
  window.addEventListener('scroll', updateTourPosition, true)
  await showTourStep()
}

async function closeTour() {
  const tour = activeTour.value
  window.removeEventListener('resize', updateTourPosition)
  window.removeEventListener('scroll', updateTourPosition, true)
  activeTour.value = null
  tourSpotlight.value = null
  await nextTick()
  if (tour === 'batch') batchTourTrigger.value?.focus()
  else if (tour === 'duplicates') duplicatesTourTrigger.value?.focus()
  else document.querySelector<HTMLButtonElement>(`[data-tour-trigger="${tour}"]`)?.focus()
}

function moveTour() {
  if (tourStep.value >= currentTourSteps.value.length - 1) {
    void closeTour()
    return
  }
  tourStep.value++
  void showTourStep()
}

/* ---------- banners ---------- */

function showError(message: string) {
  error.value = message
}

function dismissError() {
  error.value = ''
}

function dismissNotice() {
  notice.value = ''
}

function onNotice(message: string) {
  notice.value = message
}

/* ---------- folder chips ---------- */

async function addFolders() {
  dismissError()
  try {
    const picked = await openDialog({ directory: true, multiple: true, title: 'Add folders' })
    if (!picked) return
    const added = Array.isArray(picked) ? picked : [picked]
    const known = new Set(folders.value)
    const next = added.filter((p) => !known.has(p))
    if (next.length === 0) {
      notice.value = 'Those folders are already in the list.'
      return
    }
    folders.value = [...folders.value, ...next]
    dismissNotice()
  } catch (e) {
    showError(`Could not open the folder picker: ${e}`)
  }
}

function removeFolder(path: string) {
  if (scanning.value || exporting.value) return
  const wasScanned = scannedFolders.includes(path)
  folders.value = folders.value.filter((f) => f !== path)
  if (!wasScanned || !result.value) return
  if (folders.value.length === 0) {
    resetDuplicateResults()
    return
  }
  void startScan(true)
}

function resetDuplicateResults() {
  result.value = null
  scannedFolders = []
  search.value = ''
  typeFilter.value = 'all'
  sortMode.value = 'name'
  activeDuplicateTab.value = 'duplicate'
  duplicateScroll.value = { duplicate: 0, possible: 0, unparsed: 0 }
  progress.value = { filesSeen: 0, foldersVisited: 0, phase: 'main' }
  exportedPath.value = ''
  dismissError()
  dismissNotice()
}

function clearDuplicateResults() {
  if (scanning.value || exporting.value) return
  resetDuplicateResults()
}

/* ---------- scanning ---------- */

async function startScan(preserveResults = false) {
  if (scanning.value || exporting.value) return
  if (folders.value.length === 0) {
    showError('Add at least one folder before scanning.')
    return
  }

  dismissError()
  dismissNotice()
  exportedPath.value = ''
  scanning.value = true
  progress.value = { filesSeen: 0, foldersVisited: 0, phase: 'main' }
  const foldersToScan = [...folders.value]
  if (!preserveResults) {
    result.value = null
    scannedFolders = []
  }

  try {
    const scan = await scanFolders(foldersToScan, noiseWords.value, fuzzy.value)
    result.value = scan
    scannedFolders = foldersToScan
    activeDuplicateTab.value = defaultDuplicateTab()
  } catch (e) {
    result.value = null
    scannedFolders = []
    showError(`Scan failed: ${e}`)
  } finally {
    scanning.value = false
  }
}

async function cancel() {
  try {
    const wasRunning = await cancelScan()
    if (!wasRunning) scanning.value = false
  } catch (e) {
    showError(`Could not cancel the scan: ${e}`)
  }
}

/* ---------- derived lists ---------- */

function matchesType(group: Group): boolean {
  if (typeFilter.value === 'all') return true
  return group.files.some((f) => f.kind === typeFilter.value)
}

function matchesSearch(group: Group): boolean {
  const term = search.value.trim().toLowerCase()
  if (!term) return true
  return (
    group.displayName.toLowerCase().includes(term) ||
    group.key.includes(term) ||
    group.files.some((f) => f.name.toLowerCase().includes(term))
  )
}

function sortGroups(groups: Group[]): Group[] {
  const sorted = [...groups]
  if (sortMode.value === 'size') {
    sorted.sort((a, b) => b.files.length - a.files.length || a.displayName.localeCompare(b.displayName))
  } else {
    sorted.sort((a, b) => a.displayName.localeCompare(b.displayName))
  }
  return sorted
}

const exactGroups = computed(() => sortGroups(result.value?.exactGroups ?? []).filter(matchesType).filter(matchesSearch))
const possibleGroups = computed(() => sortGroups(result.value?.possibleGroups ?? []).filter(matchesType).filter(matchesSearch))
const unparsedFiles = computed(() => result.value?.unparsed ?? [])

const visibleGroupCount = computed(
  () => exactGroups.value.length + possibleGroups.value.length,
)

/** Groups in the raw result, before any search or type filter is applied. */
const totalGroupCount = computed(
  () => (result.value?.exactGroups.length ?? 0) + (result.value?.possibleGroups.length ?? 0),
)

const filtered = computed(() => search.value.trim() !== '' || typeFilter.value !== 'all')

const duplicateTabs = computed(() => {
  const r = result.value
  if (!r) return []

  const filteredExact = exactGroups.value.length
  const filteredPossible = possibleGroups.value.length
  const filteredUnparsed = unparsedFiles.value.length

  return [
    {
      id: 'duplicate',
      label: 'Duplicate groups',
      count: filteredExact,
      total: r.exactGroups.length,
      title: `Filtered: ${formatCount(filteredExact)} • Total: ${formatCount(r.exactGroups.length)}`,
      visible: filteredExact > 0 || r.exactGroups.length > 0,
    },
    {
      id: 'possible',
      label: 'Possible groups',
      count: filteredPossible,
      total: r.possibleGroups.length,
      title: `Filtered: ${formatCount(filteredPossible)} • Total: ${formatCount(r.possibleGroups.length)}`,
      visible: fuzzy.value || filteredPossible > 0,
    },
    {
      id: 'unparsed',
      label: 'Unparsed names',
      count: filteredUnparsed,
      total: r.unparsed.length,
      title: `Filtered: ${formatCount(filteredUnparsed)} • Total: ${formatCount(r.unparsed.length)}`,
      visible: filteredUnparsed > 0,
    },
  ].filter((tab) => tab.visible !== false)
})

const activeDuplicateTab = ref('duplicate')
const duplicateScroll = ref<Record<string, number>>({ duplicate: 0, possible: 0, unparsed: 0 })

function defaultDuplicateTab(): string {
  const r = result.value
  if (!r) return 'duplicate'

  const tabs = [
    { id: 'duplicate', count: r.exactGroups.length, visible: true },
    {
      id: 'possible',
      count: r.possibleGroups.length,
      visible: fuzzy.value || r.possibleGroups.length > 0,
    },
    { id: 'unparsed', count: r.unparsed.length, visible: r.unparsed.length > 0 },
  ]

  const firstWithResults = tabs.find((tab) => tab.visible && tab.count > 0)
  return firstWithResults?.id ?? tabs[0].id
}

const filteredNote = computed(() =>
  filtered.value
    ? `showing ${formatCount(visibleGroupCount.value)} of ${formatCount(totalGroupCount.value)}`
    : '',
)

const canExport = computed(() => totalGroupCount.value > 0)
const canClear = computed(() => result.value !== null)

/** Phase wording shared with the batch check, so both modes read the same. */
const scanProgressText = computed(() => 'Scanning folders…')
const scanProgressCounts = computed(
  () =>
    `${formatCount(progress.value.filesSeen)} files, ${formatCount(progress.value.foldersVisited)} folders`,
)

/* ---------- export ---------- */

/** `nametwin-results-YYYY-MM-DD.csv`, using the local date. */
function defaultExportName(): string {
  const now = new Date()
  const year = now.getFullYear()
  const month = String(now.getMonth() + 1).padStart(2, '0')
  const day = String(now.getDate()).padStart(2, '0')
  return `nametwin-results-${year}-${month}-${day}.csv`
}

/** Adds a hint when the write failed because Excel has the file open. */
function describeExportError(e: unknown): string {
  const message = typeof e === 'string' ? e : e instanceof Error ? e.message : String(e)
  if (/being used by another process|in use|sharing violation/i.test(message)) {
    return `${message} — the file may be open in Excel. Close it and try again.`
  }
  return message
}

async function exportResults() {
  const current = result.value
  if (!current || !canExport.value || exporting.value) return

  dismissError()
  exportedPath.value = ''

  try {
    const path = await saveDialog({
      title: 'Export results to CSV',
      defaultPath: defaultExportName(),
      filters: [{ name: 'CSV', extensions: ['csv'] }],
    })
    if (!path) return

    exporting.value = true
    await exportCsv(current, path)
    exportedPath.value = path
  } catch (e) {
    showError(`Could not export: ${describeExportError(e)}`)
  } finally {
    exporting.value = false
  }
}

/* ---------- row actions ---------- */

async function onOpen(path: string) {
  try {
    await openFile(path)
  } catch (e) {
    showError(`Could not open the file: ${e}`)
  }
}

async function onReveal(path: string) {
  try {
    await showInFolder(path)
  } catch (e) {
    showError(`Could not show the folder: ${e}`)
  }
}

function onCopied() {
  dismissError()
  notice.value = 'Path copied to the clipboard.'
}

function onCopyFailed() {
  showError('Could not copy the path to the clipboard.')
}

/* ---------- lifecycle ---------- */

onMounted(async () => {
  applyTheme()

  unlisten = await onScanProgress((p) => {
    progress.value = p
  })

  try {
    const saved = await loadSettings()
    folders.value = saved.folders ?? []
    mainFolder.value = saved.mainFolder ?? null
    // `??` not `||`: an intentionally empty list is a valid choice, not a
    // request for the defaults. Rust always serialises the field, so a missing
    // value only happens for a hand-edited file.
    noiseWords.value = saved.noiseWords ?? [...DEFAULT_NOISE_WORDS]
    fuzzy.value = saved.fuzzy ?? false
    theme.value = saved.theme === 'dark' ? 'dark' : 'light'
    renameFolders.value = saved.renameFolders ?? []
    if (saved.renameRules) {
      renameRules.value = saved.renameRules
    }
    applyTheme()
  } catch (e) {
    console.error('could not load settings', e)
  } finally {
    settingsReady = true
  }
})

onBeforeUnmount(() => {
  unlisten?.()
})
</script>

<template>
  <div class="app">
    <aside class="sidebar" aria-label="Primary sidebar">
      <div class="brand-zone">
        <span class="app-mark" aria-hidden="true">
          <svg
            viewBox="0 0 24 24"
            width="24"
            height="24"
            fill="none"
            stroke="currentColor"
            stroke-width="1.8"
            stroke-linejoin="round"
          >
            <rect x="3.2" y="8" width="12.8" height="12.8" rx="3.2" />
            <rect x="8" y="3.2" width="12.8" height="12.8" rx="3.2" />
          </svg>
        </span>
        <span class="brand-copy">
          <strong>NameTwin</strong>
          <small>File name checker</small>
        </span>
      </div>

      <span class="sidebar-label">Workspace</span>
      <nav class="mode-zone" aria-label="Main navigation">
        <div class="mode-switch" role="group" aria-label="Mode">
          <button
            type="button"
            class="mode"
            :class="{ active: mode === 'duplicates' }"
            :aria-pressed="mode === 'duplicates'"
            @click="onModeChange('duplicates')"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <rect x="5.5" y="2.5" width="8" height="9" rx="1.5" />
              <path d="M3 5.5v7A1.5 1.5 0 0 0 4.5 14h6" />
            </svg>
            <span>Duplicates</span>
            <span v-if="mode === 'duplicates'" class="active-dot" aria-hidden="true"></span>
          </button>
          <button
            type="button"
            class="mode"
            :class="{ active: mode === 'batch' }"
            :aria-pressed="mode === 'batch'"
            @click="onModeChange('batch')"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <rect x="2.5" y="3" width="11" height="10" rx="1.5" />
              <path d="M2.5 6h11" />
            </svg>
            <span>Batch</span>
            <span v-if="mode === 'batch'" class="active-dot" aria-hidden="true"></span>
          </button>
          <button
            type="button"
            class="mode"
            :class="{ active: mode === 'rename' }"
            :aria-pressed="mode === 'rename'"
            @click="onModeChange('rename')"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="m3 11.8-.6 2.2 2.2-.6L13 5l-1.6-1.6z" />
              <path d="m10.5 3.9 1.6 1.6M2.5 14.5h11" />
            </svg>
            <span>Rename</span>
            <span v-if="mode === 'rename'" class="active-dot" aria-hidden="true"></span>
          </button>
        </div>
      </nav>

      <div class="sidebar-bottom">
        <p class="privacy-note">
          <svg viewBox="0 0 16 16" aria-hidden="true">
            <rect x="4" y="7" width="8" height="6.5" rx="1.2" />
            <path d="M5.7 7V5a2.3 2.3 0 0 1 4.6 0v2" />
          </svg>
          Only Rename can rename files. Duplicates and Batch are read-only.
        </p>
        <div class="theme-control">
          <span class="appearance-label">
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M12.8 9.5A5.7 5.7 0 0 1 6.5 3.2a5.8 5.8 0 1 0 6.3 6.3Z" />
            </svg>
            Appearance
          </span>
          <span class="theme-choice">{{ theme === 'dark' ? 'Dark' : 'Light' }}</span>
          <ThemeButton :theme="theme" @change="onThemeChange" />
        </div>
      </div>
    </aside>

    <div class="workspace" :class="{ 'rename-mode': mode === 'rename' }">
      <section class="duplicate-view" v-show="mode === 'duplicates'">
          <header class="page-heading">
            <div class="page-heading-title">
              <h1>Duplicates</h1>
              <button ref="duplicatesTourTrigger" type="button" class="btn small" aria-label="Take the Duplicates guided tour" @click="openTour('duplicates')">?</button>
            </div>
          </header>

          <SourcesPanel
            mode="duplicates"
            :folders="folders"
            :scanning="scanning"
            :progress-text="scanProgressText"
            :progress-counts="scanProgressCounts"
            :primary-label="result ? 'Scan again' : 'Scan'"
            :can-start="folders.length > 0 && !exporting"
            :fuzzy="fuzzy"
            :noise-word-count="noiseWords.length"
            :busy="scanning || exporting"
            @add-folder="addFolders"
            @remove-folder="removeFolder"
            @start="startScan"
            @cancel="cancel"
            @update:fuzzy="fuzzy = $event"
            @open-noise="noiseDialogOpen = true"
          />

          <BannerStack
            :error="error"
            :notice="notice"
            :exported-path="exportedPath"
            @dismiss-error="dismissError"
            @dismiss-notice="dismissNotice"
            @clear-export="exportedPath = ''"
            @reveal="onReveal"
          />

          <section class="duplicate-results" aria-label="Results">
            <header class="results-heading">
              <h2>Results</h2>
              <div class="results-meta">
                <div v-if="result" class="scan-summary">
                  <span class="scan-complete" aria-label="Scan complete">✓</span>
                  <span><strong>{{ formatCount(result.totalFiles) }}</strong> files scanned</span>
                  <span class="summary-separator" aria-hidden="true">·</span>
                  <span>{{ formatCount(result.skippedItems) }} skipped</span>
                  <span class="summary-info" title="Unreadable items skipped" aria-label="Unreadable items skipped">ⓘ</span>
                </div>
                <button
                  v-if="canClear"
                  type="button"
                  class="btn small"
                  :disabled="scanning || exporting"
                  title="Clear results"
                  aria-label="Clear results"
                  @click="clearDuplicateResults"
                >
                  Clear
                </button>
              </div>
            </header>

            <div v-if="!result" class="empty-results">
              <span class="empty-results-icon" aria-hidden="true">
                <svg viewBox="0 0 40 40" fill="none">
                  <path d="M7 12.5a2 2 0 0 1 2-2h8l3 3.5h11a2 2 0 0 1 2 2v13a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2z" />
                  <circle cx="23.5" cy="23.5" r="5.5" />
                  <path d="m27.5 27.5 4 4" />
                </svg>
              </span>
              <h3>Ready when you are</h3>
              <p>Add a folder and press Scan to find files that share a name.</p>
            </div>

            <Transition v-else name="results-reveal">
              <div class="results-content">
                <ResultsToolbar
                  :tabs="duplicateTabs"
                  :active-tab="activeDuplicateTab"
                  :stats="[]"
                  :search="search"
                  :type-filter="typeFilter"
                  :sort-mode="sortMode"
                  :show-only-newer-control="false"
                  :show-only-newer="false"
                  :can-export="canExport"
                  :exporting="exporting"
                  :busy="scanning"
                  :filtered-note="filteredNote"
                  @update:search="search = $event"
                  @update:type-filter="typeFilter = $event"
                  @update:sort-mode="sortMode = $event"
                  @update:active-tab="activeDuplicateTab = $event"
                  @export="exportResults"
                />

                <main class="results">
                  <p v-if="activeDuplicateTab === 'duplicate' && totalGroupCount === 0" class="empty-state">
                    No duplicates found
                  </p>
                  <p
                    v-else-if="activeDuplicateTab === 'duplicate' && totalGroupCount > 0 && exactGroups.length === 0"
                    class="empty-state"
                  >
                    No duplicate groups match the current filters.
                  </p>
                  <GroupList
                    v-else-if="activeDuplicateTab === 'duplicate' && totalGroupCount > 0 && exactGroups.length > 0"
                    :key="activeDuplicateTab"
                    section="exact"
                    :exact-groups="exactGroups"
                    :possible-groups="[]"
                    :busy="scanning"
                    :scroll-top="duplicateScroll[activeDuplicateTab] || 0"
                    @update:scroll-top="duplicateScroll[activeDuplicateTab] = $event"
                    @open="onOpen"
                    @reveal="onReveal"
                    @copied="onCopied"
                    @copy-failed="onCopyFailed"
                  />

                  <p
                    v-else-if="activeDuplicateTab === 'possible' && possibleGroups.length === 0"
                    class="empty-state"
                  >
                    No possible groups. Turn on fuzzy matching and scan again to look for near-matches.
                  </p>
                  <GroupList
                    v-else-if="activeDuplicateTab === 'possible' && possibleGroups.length > 0"
                    :key="activeDuplicateTab"
                    section="possible"
                    :exact-groups="[]"
                    :possible-groups="possibleGroups"
                    :busy="scanning"
                    :scroll-top="duplicateScroll[activeDuplicateTab] || 0"
                    @update:scroll-top="duplicateScroll[activeDuplicateTab] = $event"
                    @open="onOpen"
                    @reveal="onReveal"
                    @copied="onCopied"
                    @copy-failed="onCopyFailed"
                  />

                  <p v-else-if="activeDuplicateTab === 'unparsed' && unparsedFiles.length === 0" class="empty-state">
                    No unparsed names found.
                  </p>
                  <UnparsedList
                    v-else-if="activeDuplicateTab === 'unparsed' && unparsedFiles.length > 0"
                    :files="unparsedFiles"
                    class="unparsed-area"
                  />
                </main>
              </div>
            </Transition>
          </section>
      </section>

      <section class="batch-view" v-show="mode === 'batch'">
        <header class="page-heading">
          <div class="page-heading-title">
            <h1>Batch</h1>
            <button ref="batchTourTrigger" type="button" class="btn small" aria-label="Take the Batch guided tour" @click="openTour('batch')">?</button>
          </div>
        </header>

        <BatchPanel
          :main-folder="mainFolder"
          :noise-words="noiseWords"
          :fuzzy="fuzzy"
          :progress="progress"
          @update:main-folder="mainFolder = $event"
          @update:fuzzy="fuzzy = $event"
          @open-noise="noiseDialogOpen = true"
          @error="showError"
          @notice="onNotice"
          @exported="exportedPath = $event"
          @open="onOpen"
          @reveal="onReveal"
          @copied="onCopied"
          @copy-failed="onCopyFailed"
        >
          <template #banners>
            <BannerStack
              :error="error"
              :notice="notice"
              :exported-path="exportedPath"
              @dismiss-error="dismissError"
              @dismiss-notice="dismissNotice"
              @clear-export="exportedPath = ''"
              @reveal="onReveal"
            />
          </template>
        </BatchPanel>
      </section>

      <section class="rename-view" v-show="mode === 'rename'">
        <RenamePanel
          :busy="renameBusy"
          :folders="renameFolders"
          :rules="renameRules"
          :active="mode === 'rename'"
          @update:folders="renameFolders = $event"
          @update:rules="renameRules = $event"
          @busy-change="renameBusy = $event"
          @guide="openTour"
        />
      </section>

      <NoiseWordsDialog
        :open="noiseDialogOpen"
        :words="noiseWords"
        :defaults="DEFAULT_NOISE_WORDS"
        @close="noiseDialogOpen = false"
        @save="noiseWords = $event; noiseDialogOpen = false"
      />

      <div v-if="activeTour" class="tour-layer" @keydown.esc.stop.prevent="closeTour">
        <template v-if="tourSpotlight">
          <div
            class="tour-shade"
            :style="{ left: '0', top: '0', width: '100vw', height: `${tourSpotlight.top}px` }"
            aria-hidden="true"
            @click="closeTour"
          ></div>
          <div
            class="tour-shade"
            :style="{ left: '0', top: `${tourSpotlight.top}px`, width: `${tourSpotlight.left}px`, height: `${tourSpotlight.bottom - tourSpotlight.top}px` }"
            aria-hidden="true"
            @click="closeTour"
          ></div>
          <div
            class="tour-shade"
            :style="{ left: `${tourSpotlight.right}px`, top: `${tourSpotlight.top}px`, width: `calc(100vw - ${tourSpotlight.right}px)`, height: `${tourSpotlight.bottom - tourSpotlight.top}px` }"
            aria-hidden="true"
            @click="closeTour"
          ></div>
          <div
            class="tour-shade"
            :style="{ left: '0', top: `${tourSpotlight.bottom}px`, width: '100vw', height: `calc(100dvh - ${tourSpotlight.bottom}px)` }"
            aria-hidden="true"
            @click="closeTour"
          ></div>
          <div
            class="tour-spotlight"
            :style="{ left: `${tourSpotlight.left}px`, top: `${tourSpotlight.top}px`, width: `${tourSpotlight.right - tourSpotlight.left}px`, height: `${tourSpotlight.bottom - tourSpotlight.top}px` }"
            aria-hidden="true"
          ></div>
        </template>
        <section
          ref="tourPopover"
          class="tour-popover"
          :style="{ left: `${tourPosition.left}px`, top: `${tourPosition.top}px` }"
          role="region"
          :aria-label="`${activeTour === 'batch' ? 'Batch' : activeTour.startsWith('rename-') ? 'Rename' : 'Duplicates'} guided tour`"
          aria-live="polite"
        >
          <div class="tour-heading">
            <span class="tour-progress">Step {{ tourStep + 1 }} of {{ currentTourSteps.length }}</span>
            <button type="button" class="tour-close" aria-label="Close guided tour" @click="closeTour">×</button>
          </div>
          <h2 class="tour-title">{{ currentTourStep.title }}</h2>
          <p class="tour-description">{{ currentTourStep.description }}</p>
          <footer class="tour-actions">
            <button type="button" class="btn secondary" @click="closeTour">Skip tour</button>
            <div class="tour-spacer"></div>
            <button ref="tourNextButton" type="button" class="btn primary" @click="moveTour">
              {{ tourStep === currentTourSteps.length - 1 ? 'Done' : 'Next' }}
            </button>
          </footer>
        </section>
      </div>

      <footer class="app-foot">
        <span class="foot-note" aria-hidden="true"></span>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.app {
  display: grid;
  grid-template-columns: 224px minmax(0, 1fr);
  height: 100vh;
  height: 100dvh;
  overflow: hidden;
  background: var(--page-bg);
}

.sidebar {
  display: flex;
  flex-direction: column;
  min-height: 0;
  margin: 12px;
  padding: 18px 14px 18px;
  border: 1px solid var(--panel-border);
  border-radius: 14px;
  background: var(--panel-bg);
}

.workspace {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
}

.workspace.rename-mode {
  scrollbar-width: none;
}

.workspace.rename-mode::-webkit-scrollbar {
  display: none;
}

.brand-zone {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  padding: 0 3px;
}

.brand-copy {
  display: flex;
  flex-direction: column;
  min-width: 0;
  line-height: 1.25;
}

.brand-copy strong {
  font-size: 15px;
  font-weight: 650;
}

.brand-copy small {
  color: var(--text-muted);
  font-size: 11px;
}

.app-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 34px;
  height: 34px;
  border-radius: 9px;
  color: var(--accent);
}

.app-mark {
  background: var(--accent);
  color: #fff;
}

.sidebar-label {
  margin: 38px 9px 10px;
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 700;
  letter-spacing: 0.1em;
  text-transform: uppercase;
}

.mode-zone {
  display: flex;
  min-width: 0;
}

.mode-switch {
  display: flex;
  flex-direction: column;
  width: 100%;
  gap: 3px;
}

.mode {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 38px;
  padding: 8px 10px;
  border: 1px solid transparent;
  border-radius: var(--radius);
  background: none;
  color: var(--text-secondary);
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
  cursor: pointer;
  transition: color 0.12s ease, background 0.12s ease;
}

.mode svg {
  width: 15px;
  height: 15px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.mode:hover:not(.active) {
  background: var(--surface-hover);
  color: var(--text);
}

.mode.active {
  border-color: var(--panel-border);
  background: var(--mode-active-bg);
  color: var(--mode-active-fg);
  font-weight: 600;
}

.active-dot {
  width: 5px;
  height: 5px;
  margin-left: auto;
  border-radius: 50%;
  background: currentColor;
}

.sidebar-bottom {
  margin-top: auto;
}

.privacy-note {
  display: flex;
  align-items: center;
  gap: 7px;
  margin: 0 6px 14px;
  color: var(--text-muted);
  font-size: 10px;
}

.privacy-note svg,
.appearance-label svg {
  width: 13px;
  height: 13px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.theme-control {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  min-height: 38px;
  padding: 5px 8px;
  border: 1px solid var(--panel-border);
  border-radius: var(--radius);
  color: var(--text-muted);
  font-size: 11px;
}

.appearance-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  white-space: nowrap;
}

.theme-choice {
  margin-left: auto;
  color: var(--text);
  font-weight: 600;
}

.theme-control :deep(.theme-switch) {
  width: 28px;
  height: 24px;
  padding: 0;
  border: 0;
  background: transparent;
}

.theme-control :deep(.switch-track) {
  display: none;
}

.theme-control :deep(.theme-switch)::after {
  width: 6px;
  height: 6px;
  border-right: 1px solid var(--text-muted);
  border-bottom: 1px solid var(--text-muted);
  content: '';
  transform: rotate(45deg) translateY(-2px);
}

.theme-control :deep(.switch-thumb) {
  display: none;
}

@media (prefers-reduced-motion: reduce) {
  .mode {
    transition: none;
  }
}

.duplicate-view,
.batch-view,
.rename-view {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
  padding: 22px 30px 18px 2px;
}

.rename-view {
  overflow: hidden;
}

.page-heading {
  flex: none;
}

.page-heading-title {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.tour-layer {
  position: fixed;
  inset: 0;
  z-index: 30;
  pointer-events: none;
}

.tour-shade {
  position: fixed;
  background: rgb(0 0 0 / 0.55);
  pointer-events: auto;
}

.tour-spotlight {
  position: fixed;
  z-index: 1;
  border: 2px solid var(--accent);
  border-radius: 8px;
  box-shadow: 0 0 0 2px var(--panel-bg);
  pointer-events: none;
  transition: left 160ms ease, top 160ms ease, width 160ms ease, height 160ms ease;
}

.tour-popover {
  position: fixed;
  z-index: 2;
  width: min(360px, calc(100vw - 32px));
  padding: 16px;
  border: 1px solid var(--panel-border);
  border-radius: 10px;
  background: var(--panel-bg);
  color: var(--text);
  box-shadow: 0 12px 36px rgb(0 0 0 / 0.3);
  pointer-events: auto;
}

.tour-heading,
.tour-actions {
  display: flex;
  align-items: center;
  gap: 8px;
}

.tour-progress {
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 600;
}

.tour-close {
  display: inline-grid;
  width: 28px;
  height: 28px;
  margin-left: auto;
  place-items: center;
  border: 1px solid var(--panel-border);
  border-radius: 6px;
  background: var(--surface);
  color: var(--text-muted);
  font: inherit;
  font-size: 19px;
  cursor: pointer;
}

.tour-close:hover {
  background: var(--surface-hover);
  color: var(--text);
}

.tour-title {
  margin: 0;
  padding-top: 12px;
  font-size: 16px;
}

.tour-description {
  margin: 6px 0 14px;
  color: var(--text-muted);
  font-size: 13px;
  line-height: 1.5;
}

.tour-spacer {
  flex: 1;
}

.page-heading h1 {
  margin: 0;
  font-size: 34px;
  font-weight: 700;
  letter-spacing: -0.035em;
  line-height: 1.15;
}

.page-heading p {
  margin: 4px 0 0;
  color: var(--text-muted);
  font-size: 13px;
}

.rename-placeholder {
  display: grid;
  flex: 1;
  min-height: 0;
  place-items: center;
  margin-top: 16px;
  padding: 24px;
  border: 1px solid var(--panel-border);
  border-radius: 10px;
  background: var(--panel-bg);
  text-align: center;
}

.rename-placeholder h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
}

.rename-placeholder p {
  margin: 5px 0 0;
  color: var(--text-muted);
  font-size: 13px;
}

.duplicate-results {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  margin-top: 16px;
}

.results-heading {
  display: flex;
  flex: none;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  min-height: 24px;
  margin-bottom: 8px;
}

.results-heading h2 {
  margin: 0;
  font-size: 17px;
  font-weight: 650;
}

.results-meta {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
  min-width: 0;
}

.scan-summary {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  color: var(--text-muted);
  font-size: 11px;
  white-space: nowrap;
}

.scan-summary strong {
  color: var(--text);
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}

.scan-complete {
  color: var(--badge-newest-fg);
  font-size: 15px;
  font-weight: 700;
}

.summary-separator,
.summary-info {
  color: var(--text-muted);
}

.summary-info {
  font-size: 12px;
}

.empty-results {
  display: flex;
  flex: 1;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  min-height: 0;
  padding: 28px;
  border: 1px solid var(--panel-border);
  border-radius: 10px;
  background: var(--panel-bg);
  text-align: center;
}

.results-content {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
}

.results-reveal-enter-active {
  transition: opacity 180ms ease-out, transform 180ms ease-out;
}

.results-reveal-enter-from {
  opacity: 0;
  transform: translateY(6px);
}

@media (prefers-reduced-motion: reduce) {
  .results-reveal-enter-active {
    transition: none;
  }
}

.empty-results-icon {
  display: grid;
  flex: none;
  width: 92px;
  height: 92px;
  place-items: center;
  margin-bottom: 14px;
  border: 1px solid var(--panel-border);
  border-radius: 24px;
  background: var(--surface-hover);
  color: var(--accent);
}

.empty-results-icon svg {
  width: 60px;
  height: 60px;
  padding: 12px;
  border-radius: 15px;
  background: var(--mode-active-bg);
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.empty-results h3 {
  margin: 0;
  font-size: 19px;
  font-weight: 650;
}

.empty-results p {
  margin: 5px 0 0;
  color: var(--text-muted);
  font-size: 13px;
}

.results {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: 12px 0 0;
}

.unparsed-area {
  flex: none;
  margin-top: var(--sp-4);
}

.empty-state {
  margin: auto;
  padding: var(--sp-5) 0;
  color: var(--text-muted);
  text-align: center;
}

.app-foot {
  flex: none;
  display: flex;
  align-items: center;
  padding: var(--sp-1) var(--sp-4);
  border-top: 1px solid var(--border-subtle);
  background: var(--surface);
}

.app-foot {
  display: none;
}

@media (max-width: 760px) {
  .app {
    grid-template-columns: 80px minmax(0, 1fr);
  }

  .sidebar {
    align-items: center;
    margin: 8px;
    padding-right: 8px;
    padding-left: 8px;
  }

  .brand-copy,
  .sidebar-label,
  .mode span:not(.active-dot),
  .privacy-note,
  .appearance-label,
  .theme-choice {
    display: none;
  }

  .mode {
    justify-content: center;
    padding: 8px;
  }

  .active-dot {
    display: none;
  }

  .theme-control {
    padding: 4px;
  }

  .duplicate-view,
  .batch-view,
  .rename-view {
    padding: 18px 16px 14px;
  }
}

@media (max-height: 720px) {
  .sidebar {
    padding-top: 12px;
    padding-bottom: 12px;
  }

  .duplicate-view,
  .batch-view,
  .rename-view {
    padding-top: 14px;
    padding-bottom: 10px;
  }

  .page-heading h1 {
    font-size: 30px;
  }
}

@media (max-width: 820px) {
  .rename-view {
    overflow: visible;
  }
}

.foot-note {
  font-size: 11px;
  color: var(--footer-fg);
}
</style>
