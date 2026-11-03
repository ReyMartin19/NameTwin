<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import BannerStack from './components/BannerStack.vue'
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
import { formatCount } from './lib/format'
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
  { value: 'duplicates', label: 'Duplicates' },
  { value: 'batch', label: 'Batch' },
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
    activeDuplicateTab.value = defaultDuplicateTab()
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
  return [
    { label: 'files scanned', value: formatCount(r.totalFiles) },
    {
      label: 'skipped',
      value: formatCount(r.skippedItems),
      title: 'Unreadable items skipped',
      muted: true,
    },
  ]
})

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
    <!-- Row 1: 52px header. The logo and mode switch share the left side; the
         right-hand track holds the read-only note and theme control. -->
    <header class="topbar">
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
        <h1 class="sr-only">NameTwin</h1>
      </div>

      <div class="mode-zone">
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
      </div>

      <div class="actions-zone">
        <span
          class="read-only"
          role="note"
          :title="readOnlyNote"
          :aria-label="readOnlyNote"
        >
          <svg
            class="lock-icon"
            viewBox="0 0 16 16"
            width="14"
            height="14"
            fill="none"
            stroke="currentColor"
            stroke-width="1.4"
            stroke-linecap="round"
            stroke-linejoin="round"
            aria-hidden="true"
          >
            <rect x="3" y="7" width="10" height="7" rx="2" />
            <path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2" />
          </svg>
          <span class="read-only-text" aria-hidden="true">{{ readOnlyNote }}</span>
        </span>
        <ThemeButton :theme="theme" @change="onThemeChange" />
      </div>
    </header>

    <!-- Row 2: one Sources panel, in the same position in both modes. -->
    <template v-if="mode === 'duplicates'">
      <SourcesPanel
        mode="duplicates"
        :folders="folders"
        :scanning="scanning"
        :progress-text="scanProgressText"
        :progress-counts="scanProgressCounts"
        primary-label="Scan"
        :can-start="folders.length > 0"
        :fuzzy="fuzzy"
        :noise-word-count="noiseWords.length"
        :busy="scanning"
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
      <!-- Row 3: results toolbar, only once a scan has produced results. -->
      <div v-if="result" class="toolbar-row">
        <ResultsToolbar
          :tabs="duplicateTabs"
          :active-tab="activeDuplicateTab"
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
          @update:active-tab="activeDuplicateTab = $event"
          @export="exportResults"
        />
      </div>

      <main class="results">
        <p v-if="!result" class="empty-state">Add a folder and press Scan</p>

        <template v-else>
          <div class="list-area">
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
          </div>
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

/* Row 1: fixed 52px header. The logo and the mode switch sit together on the
   left; the right-hand track holds the read-only note and theme control. */
.topbar {
  display: grid;
  grid-template-columns: auto auto minmax(0, 1fr);
  align-items: center;
  column-gap: 22px;
  flex: none;
  height: 52px;
  padding: 0 20px;
  border-bottom: 1px solid var(--panel-border);
  background: var(--page-bg);
}

.brand-zone {
  display: flex;
  align-items: center;
  min-width: 0;
}

.app-mark {
  display: inline-flex;
  flex: none;
  color: var(--accent);
}

.mode-zone {
  display: flex;
  justify-content: flex-start;
  min-width: 0;
}

/* Plain text tabs: no background container, so the two modes read as simple
   links beside the logo. The active mode is marked by colour, weight and a
   short accent underline. */
.mode-switch {
  display: inline-flex;
  align-items: center;
  flex: none;
  gap: 20px;
}

.mode {
  padding: 6px 0;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: none;
  color: var(--text-secondary);
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  line-height: 1.2;
  white-space: nowrap;
  cursor: pointer;
  transition: color 0.12s ease, border-color 0.12s ease;
}

.mode:hover:not(.active) {
  color: var(--text);
}

.mode.active {
  border-bottom-color: var(--accent);
  color: var(--mode-active-fg);
  font-weight: 600;
}

.actions-zone {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 16px;
  min-width: 0;
}

.read-only {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: var(--text-muted);
  font-size: 12px;
  white-space: nowrap;
}

.lock-icon {
  flex: none;
}

@media (max-width: 980px) {
  .read-only-text {
    display: none;
  }
}

@media (prefers-reduced-motion: reduce) {
  .mode {
    transition: none;
  }
}

/* Row 3: the results toolbar. Sits outside the scrolling list, so it stays put
   while results scroll, and takes no vertical space before a scan finishes. */
.toolbar-row {
  flex: none;
  margin: 10px 20px 0;
  padding: 10px 14px;
  border: 1px solid var(--panel-border);
  border-radius: 12px;
  background: var(--panel-bg);
}

.results {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: var(--sp-3) 20px var(--sp-4);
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
