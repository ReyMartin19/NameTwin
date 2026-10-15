<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import BatchPanel from './components/BatchPanel.vue'
import GroupList from './components/GroupList.vue'
import NoiseWordsDialog from './components/NoiseWordsDialog.vue'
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
import { formatCount, lastSegment, truncateMiddle } from './lib/format'
import type {
  AppMode,
  Group,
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

const MODE_OPTIONS: { value: AppMode; label: string }[] = [
  { value: 'duplicates', label: 'Find duplicates' },
  { value: 'batch', label: 'Check new batch' },
]

const mode = ref<AppMode>('duplicates')
const folders = ref<string[]>([])
/** The cleaned folder the batch check compares against, remembered between
 *  launches. Shared noise words and the fuzzy toggle apply to both modes. */
const mainFolder = ref<string | null>(null)
const noiseWords = ref<string[]>([...DEFAULT_NOISE_WORDS])
const fuzzy = ref(false)
const theme = ref<ThemeChoice>('system')

const scanning = ref(false)
const progress = ref<ScanProgress>({ filesSeen: 0, foldersVisited: 0, phase: 'main' })
const result = ref<ScanResult | null>(null)
const error = ref('')
const notice = ref('')

const exporting = ref(false)
const exportedPath = ref('')

const search = ref('')
const typeFilter = ref<TypeFilter>('all')
const sortMode = ref<SortMode>('name')

const noiseDialogOpen = ref(false)

let unlisten: (() => void) | null = null
let settingsReady = false

/* ---------- theme ---------- */
const systemPrefersDark = ref(false)
let mediaQuery: MediaQueryList | null = null

function applyTheme() {
  const dark = theme.value === 'dark' || (theme.value === 'system' && systemPrefersDark.value)
  document.documentElement.dataset.theme = dark ? 'dark' : 'light'
}

function onSystemThemeChange(event: MediaQueryListEvent) {
  systemPrefersDark.value = event.matches
  applyTheme()
}

/** The compact header button cycles the theme instead of using a dropdown. */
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

watch([folders, noiseWords, fuzzy, theme, mainFolder], persist, { deep: true })

/* ---------- mode ---------- */

/** Shown in the footer, and as the wordmark's tooltip, rather than crowding the
 *  single-line header. */
const readOnlyNote = 'Read-only: never changes your files'

function onModeChange(next: AppMode) {
  mode.value = next
  dismissError()
  dismissNotice()
  exportedPath.value = ''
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
  folders.value = folders.value.filter((f) => f !== path)
}

/* ---------- scanning ---------- */

async function startScan() {
  if (scanning.value) return
  if (folders.value.length === 0) {
    showError('Add at least one folder before scanning.')
    return
  }

  dismissError()
  dismissNotice()
  exportedPath.value = ''
  scanning.value = true
  progress.value = { filesSeen: 0, foldersVisited: 0, phase: 'main' }
  result.value = null

  try {
    const scan = await scanFolders(folders.value, noiseWords.value, fuzzy.value)
    result.value = scan
  } catch (e) {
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

/** Matches the chip shape ResultsToolbar expects. */
interface StatSpec {
  label: string
  value: string
  title?: string
  muted?: boolean
}

/** The scan summary as separate chips rather than one long sentence, so each
 *  number can be read on its own. */
const summaryStats = computed<StatSpec[]>(() => {
  const r = result.value
  if (!r) return []
  const stats: StatSpec[] = [
    { label: 'files scanned', value: formatCount(r.totalFiles) },
    {
      label: r.exactGroups.length === 1 ? 'duplicate group' : 'duplicate groups',
      value: formatCount(r.exactGroups.length),
    },
  ]
  if (fuzzy.value) {
    stats.push({
      label: r.possibleGroups.length === 1 ? 'possible group' : 'possible groups',
      value: formatCount(r.possibleGroups.length),
      muted: true,
    })
  }
  stats.push({
    label: 'skipped',
    value: formatCount(r.skippedItems),
    title: 'Unreadable items skipped',
    muted: true,
  })
  return stats
})

const filteredNote = computed(() =>
  filtered.value
    ? `showing ${formatCount(visibleGroupCount.value)} of ${formatCount(totalGroupCount.value)}`
    : '',
)

const canExport = computed(() => totalGroupCount.value > 0)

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
  mediaQuery = window.matchMedia('(prefers-color-scheme: dark)')
  systemPrefersDark.value = mediaQuery.matches
  mediaQuery.addEventListener('change', onSystemThemeChange)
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
    theme.value = saved.theme ?? 'system'
    applyTheme()
  } catch (e) {
    console.error('could not load settings', e)
  } finally {
    settingsReady = true
  }
})

onBeforeUnmount(() => {
  unlisten?.()
  mediaQuery?.removeEventListener('change', onSystemThemeChange)
})
</script>

<template>
  <div class="app">
    <!-- Row 1: slim single-line header, identical in both modes. -->
    <header class="topbar">
      <h1 class="brand" :title="readOnlyNote">NameTwin</h1>

      <div class="mode-switch" role="group" aria-label="Mode">
        <button
          v-for="option in MODE_OPTIONS"
          :key="option.value"
          type="button"
          class="mode"
          :class="{ active: mode === option.value }"
          :aria-pressed="mode === option.value"
          @click="onModeChange(option.value)"
        >
          {{ option.label }}
        </button>
      </div>

      <div class="spacer"></div>

      <ThemeButton :theme="theme" @change="onThemeChange" />
    </header>

    <div v-if="error" class="banner error" role="alert">
      <span class="banner-text">{{ error }}</span>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="dismissError">×</button>
    </div>

    <div v-if="notice" class="banner notice" role="status">
      <span class="banner-text">{{ notice }}</span>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="dismissNotice">×</button>
    </div>

    <div v-if="exportedPath" class="banner success" role="status">
      <span class="banner-text">
        Saved to <span class="path" :title="exportedPath">{{ truncateMiddle(exportedPath, 80) }}</span>
      </span>
      <button type="button" class="btn small" @click="onReveal(exportedPath)">Open folder</button>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="exportedPath = ''">×</button>
    </div>

    <!-- Row 2: the Sources panel, in the same position in both modes. -->
    <SourcesPanel
      v-if="mode === 'duplicates'"
      :scanning="scanning"
      :progress-text="scanProgressText"
      :progress-counts="scanProgressCounts"
      primary-label="Scan"
      :can-start="folders.length > 0"
      :fuzzy="fuzzy"
      :noise-word-count="noiseWords.length"
      :busy="scanning"
      @add="addFolders"
      @start="startScan"
      @cancel="cancel"
      @update:fuzzy="fuzzy = $event"
      @open-noise="noiseDialogOpen = true"
    >
      <div class="slot">
        <span class="slot-label">Folders to scan</span>
        <div class="chip-row">
          <span v-for="folder in folders" :key="folder" class="chip" :title="folder">
            <span class="chip-name">{{ lastSegment(folder) }}</span>
            <button
              type="button"
              class="chip-remove"
              :aria-label="`Remove ${folder}`"
              :disabled="scanning"
              @click="removeFolder(folder)"
            >
              ×
            </button>
          </span>
          <button type="button" class="btn small" :disabled="scanning" @click="addFolders">
            Add folder
          </button>
        </div>
        <p v-if="folders.length === 0" class="slot-hint">Add at least one folder to scan.</p>
      </div>
    </SourcesPanel>

    <template v-if="mode === 'duplicates'">
      <!-- Row 3: results toolbar, only once a scan has produced results. -->
      <div v-if="result" class="toolbar-row">
        <ResultsToolbar
          :stats="summaryStats"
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
          @export="exportResults"
        />
      </div>

      <main class="results">
        <p v-if="!result" class="empty-state">Add a folder and press Scan</p>

        <template v-else>
          <div class="list-area">
            <p v-if="totalGroupCount === 0" class="empty-state">No duplicates found</p>
            <p v-else-if="visibleGroupCount === 0" class="empty-state">
              No duplicate groups match the current filters.
            </p>
            <GroupList
              v-else
              :exact-groups="exactGroups"
              :possible-groups="possibleGroups"
              :busy="scanning"
              @open="onOpen"
              @reveal="onReveal"
              @copied="onCopied"
              @copy-failed="onCopyFailed"
            />
          </div>

          <UnparsedList v-if="unparsedFiles.length" :files="unparsedFiles" class="unparsed-area" />
        </template>
      </main>
    </template>

    <BatchPanel
      v-else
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
    />

    <NoiseWordsDialog
      :open="noiseDialogOpen"
      :words="noiseWords"
      :defaults="DEFAULT_NOISE_WORDS"
      @close="noiseDialogOpen = false"
      @save="noiseWords = $event; noiseDialogOpen = false"
    />

    <footer class="app-foot">
      <span class="foot-note">{{ readOnlyNote }}</span>
    </footer>
  </div>
</template>

<style scoped>
.app {
  display: flex;
  flex-direction: column;
  height: 100vh;
  overflow: hidden;
}

/* Row 1: slim, one line, never wraps. */
.topbar {
  display: flex;
  align-items: center;
  gap: var(--sp-3);
  height: var(--control-h);
  padding: var(--sp-2) var(--sp-4);
  border-bottom: 1px solid var(--border);
  background: var(--surface);
  flex: none;
}

.brand {
  margin: 0;
  font-size: 15px;
  font-weight: 650;
  white-space: nowrap;
}

.mode-switch {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--chip-bg);
  flex: none;
}

.mode {
  background: none;
  border: none;
  height: calc(var(--control-h) - 6px);
  padding: 0 var(--sp-3);
  font: inherit;
  font-size: 12px;
  color: var(--text-muted);
  cursor: pointer;
  border-radius: calc(var(--radius) - 2px);
  white-space: nowrap;
}

.mode.active {
  background: var(--surface);
  color: var(--text);
  font-weight: 600;
  box-shadow: 0 1px 2px rgb(0 0 0 / 0.08);
}

.spacer {
  flex: 1;
}

/* Shared source-panel pieces, also used by BatchPanel. */
.slot {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  min-width: 0;
}

.slot-label {
  font-size: 11px;
  font-weight: 650;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-muted);
}

.slot-hint {
  margin: 0;
  font-size: 11px;
  color: var(--text-muted);
}

.chip-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-2);
}

.chip {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-1);
  max-width: 260px;
  height: var(--control-h-sm);
  background: var(--chip-bg);
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  padding: 0 var(--sp-1) 0 var(--sp-2);
  font-size: 12px;
}

.chip-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chip-remove {
  background: none;
  border: none;
  color: var(--text-muted);
  cursor: pointer;
  font-size: 14px;
  line-height: 1;
  width: 16px;
  height: 16px;
  border-radius: 50%;
}

.chip-remove:hover:not(:disabled) {
  color: var(--danger);
}

.banner {
  display: flex;
  align-items: center;
  gap: var(--sp-3);
  padding: var(--sp-2) var(--sp-4);
  font-size: 13px;
  border-bottom: 1px solid var(--border-subtle);
  flex: none;
}

.banner-text {
  flex: 1;
  min-width: 0;
}

.banner.error {
  background: var(--badge-low-bg);
  color: var(--badge-low-fg);
}

.banner.notice {
  color: var(--text-muted);
}

.banner.success {
  background: var(--badge-newest-bg);
  color: var(--badge-newest-fg);
}

.banner .path {
  font-family: Consolas, 'Cascadia Mono', monospace;
  font-size: 12px;
  word-break: break-all;
}

.banner-close {
  background: none;
  border: none;
  color: inherit;
  cursor: pointer;
  font-size: 16px;
  line-height: 1;
  padding: 0 var(--sp-1);
  opacity: 0.75;
}

.banner-close:hover {
  opacity: 1;
}

/* Row 3: the results toolbar. Sits outside the scrolling list, so it stays put
   while results scroll, and takes no vertical space before a scan finishes. */
.toolbar-row {
  flex: none;
  padding: var(--sp-2) var(--sp-4);
  border-bottom: 1px solid var(--border-subtle);
  background: var(--surface);
}

.results {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: var(--sp-3) var(--sp-4) var(--sp-4);
}

.list-area {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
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

/* Row 4: a thin status line carrying the read-only note. */
.app-foot {
  flex: none;
  display: flex;
  align-items: center;
  padding: var(--sp-1) var(--sp-4);
  border-top: 1px solid var(--border-subtle);
  background: var(--surface);
}

.foot-note {
  font-size: 11px;
  color: var(--footer-fg);
}
</style>
