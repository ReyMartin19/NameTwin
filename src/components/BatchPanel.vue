<script setup lang="ts">
import { computed, ref } from 'vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import BatchGroupList from './BatchGroupList.vue'
import ResultsToolbar from './ResultsToolbar.vue'
import SourcesPanel from './SourcesPanel.vue'
import UnparsedList from './UnparsedList.vue'
import { cancelScan, checkBatch, exportBatchCsv } from '../lib/api'
import { formatCount } from '../lib/format'
import type { BatchGroup, BatchResult, ScanProgress } from '../types'

type TypeFilter = 'all' | 'excel' | 'word'
type SortMode = 'name' | 'size'

const props = defineProps<{
  mainFolder: string | null
  noiseWords: string[]
  fuzzy: boolean
  progress: ScanProgress
}>()

const emit = defineEmits<{
  (e: 'update:mainFolder', value: string | null): void
  (e: 'update:fuzzy', value: boolean): void
  (e: 'open-noise'): void
  (e: 'error', message: string): void
  (e: 'notice', message: string): void
  (e: 'exported', path: string): void
  (e: 'open', path: string): void
  (e: 'reveal', path: string): void
  (e: 'copied'): void
  (e: 'copy-failed'): void
}>()

const batchFolders = ref<string[]>([])
const scanning = ref(false)
const result = ref<BatchResult | null>(null)
const exporting = ref(false)

const search = ref('')
const typeFilter = ref<TypeFilter>('all')
const sortMode = ref<SortMode>('name')
const onlyNewer = ref(false)

/* ---------- folders ---------- */

async function chooseMain() {
  try {
    const picked = await openDialog({ directory: true, multiple: false, title: 'Choose the main folder' })
    if (!picked || Array.isArray(picked)) return
    // Changing main invalidates the result and any saved paths, so start clean.
    emit('update:mainFolder', picked)
    result.value = null
  } catch (e) {
    emit('error', `Could not open the folder picker: ${e}`)
  }
}

async function addBatchFolders() {
  try {
    const picked = await openDialog({ directory: true, multiple: true, title: 'Add new batch folders' })
    if (!picked) return
    const added = Array.isArray(picked) ? picked : [picked]
    const known = new Set(batchFolders.value)
    const next = added.filter((p) => !known.has(p))
    if (next.length === 0) {
      emit('notice', 'Those folders are already in the list.')
      return
    }
    batchFolders.value = [...batchFolders.value, ...next]
  } catch (e) {
    emit('error', `Could not open the folder picker: ${e}`)
  }
}

function removeBatchFolder(path: string) {
  batchFolders.value = batchFolders.value.filter((f) => f !== path)
}

/* ---------- checking ---------- */

async function startCheck() {
  if (scanning.value) return
  if (!props.mainFolder) {
    emit('error', 'Choose the main folder first.')
    return
  }
  if (batchFolders.value.length === 0) {
    emit('error', 'Add at least one new batch folder before checking.')
    return
  }

  emit('exported', '')
  scanning.value = true
  result.value = null

  try {
    result.value = await checkBatch(
      props.mainFolder,
      batchFolders.value,
      props.noiseWords,
      props.fuzzy,
    )
    activeBatchTab.value = defaultBatchTab()
  } catch (e) {
    emit('error', `Batch check failed: ${e}`)
  } finally {
    scanning.value = false
  }
}

async function cancel() {
  try {
    const wasRunning = await cancelScan()
    if (!wasRunning) scanning.value = false
  } catch (e) {
    emit('error', `Could not cancel the check: ${e}`)
  }
}

/* ---------- derived lists ---------- */

function matchesType(group: BatchGroup): boolean {
  if (typeFilter.value === 'all') return true
  return group.files.some((f) => f.kind === typeFilter.value)
}

function matchesSearch(group: BatchGroup): boolean {
  const term = search.value.trim().toLowerCase()
  if (!term) return true
  return (
    group.displayName.toLowerCase().includes(term) ||
    group.key.includes(term) ||
    group.files.some((f) => f.name.toLowerCase().includes(term))
  )
}

/** Applied to every section; "only where batch is newer" drops whole groups
 *  that have no newer batch copy. */
function passes(group: BatchGroup): boolean {
  if (onlyNewer.value && !group.batchNewer) return false
  return matchesType(group) && matchesSearch(group)
}

function sortGroups(groups: BatchGroup[]): BatchGroup[] {
  const sorted = [...groups]
  if (sortMode.value === 'size') {
    sorted.sort((a, b) => b.files.length - a.files.length || a.displayName.localeCompare(b.displayName))
  } else {
    sorted.sort((a, b) => a.displayName.localeCompare(b.displayName))
  }
  return sorted
}

const matchGroups = computed(() => sortGroups(result.value?.matchGroups ?? []).filter(passes))
const possibleGroups = computed(() => sortGroups(result.value?.possibleGroups ?? []).filter(passes))
const notInMain = computed(() => sortGroups(result.value?.notInMain ?? []).filter(passes))
const unparsedFiles = computed(() => result.value?.unparsedBatch ?? [])

const visibleGroupCount = computed(
  () => matchGroups.value.length + possibleGroups.value.length + notInMain.value.length,
)

/** Groups in the raw result, before any filter is applied. */
const totalGroupCount = computed(
  () =>
    (result.value?.matchGroups.length ?? 0) +
    (result.value?.possibleGroups.length ?? 0) +
    (result.value?.notInMain.length ?? 0),
)

const filtered = computed(
  () => search.value.trim() !== '' || typeFilter.value !== 'all' || onlyNewer.value,
)

const canExport = computed(() => totalGroupCount.value > 0)

/** Matches the chip shape ResultsToolbar expects. */
interface StatSpec {
  label: string
  value: string
  title?: string
  muted?: boolean
}

/** One chip per number, rather than a sentence that has to be re-read. */
const summaryStats = computed<StatSpec[]>(() => {
  const r = result.value
  if (!r) return []
  return [
    { label: 'batch files', value: formatCount(r.totalBatchFiles) },
    { label: 'skipped', value: formatCount(r.skippedItems), muted: true },
    {
      label: 'main files compared',
      value: formatCount(r.totalMainFiles),
      title: 'Files read from the main folder for comparison',
      muted: true,
    },
  ]
})

const batchTabs = computed(() => {
  const r = result.value
  if (!r) return []

  const filteredMatch = matchGroups.value.length
  const filteredPossible = possibleGroups.value.length
  const filteredNotInMain = notInMain.value.length
  const filteredUnparsed = unparsedFiles.value.length
  return [
    {
      id: 'match',
      label: 'Matches in main',
      count: filteredMatch,
      total: r.matchGroups.length,
      title: `Filtered: ${formatCount(filteredMatch)} • Total: ${formatCount(r.matchGroups.length)}`,
      visible: filteredMatch > 0 || r.matchGroups.length > 0,
    },
    {
      id: 'possible',
      label: 'Possible matches',
      count: filteredPossible,
      total: r.possibleGroups.length,
      title: `Filtered: ${formatCount(filteredPossible)} • Total: ${formatCount(r.possibleGroups.length)}`,
      visible: props.fuzzy || filteredPossible > 0,
    },
    {
      id: 'not-in-main',
      label: 'Not in main',
      count: filteredNotInMain,
      total: r.notInMain.length,
      title: `Filtered: ${formatCount(filteredNotInMain)} • Total: ${formatCount(r.notInMain.length)}`,
      visible: filteredNotInMain > 0 || r.notInMain.length > 0,
    },
    {
      id: 'unparsed',
      label: 'Unparsed (batch)',
      count: filteredUnparsed,
      total: r.unparsedBatch.length,
      title: `Filtered: ${formatCount(filteredUnparsed)} • Total: ${formatCount(r.unparsedBatch.length)}`,
      visible: filteredUnparsed > 0,
    },
  ].filter((tab) => tab.visible !== false)
})

const activeBatchTab = ref<'match' | 'possible' | 'not-in-main' | 'unparsed'>('match')
const batchScroll = ref<Record<string, number>>({ match: 0, possible: 0, 'not-in-main': 0, unparsed: 0 })

function defaultBatchTab(): 'match' | 'possible' | 'not-in-main' | 'unparsed' {
  const r = result.value
  if (!r) return 'match'

  const tabs = [
    { id: 'match', count: r.matchGroups.length, visible: true },
    {
      id: 'possible',
      count: r.possibleGroups.length,
      visible: props.fuzzy || r.possibleGroups.length > 0,
    },
    { id: 'not-in-main', count: r.notInMain.length, visible: true },
    { id: 'unparsed', count: r.unparsedBatch.length, visible: r.unparsedBatch.length > 0 },
  ]

  const firstWithResults = tabs.find((tab) => tab.visible && tab.count > 0)
  return (firstWithResults?.id ?? tabs[0].id) as 'match' | 'possible' | 'not-in-main' | 'unparsed'
}

const filteredNote = computed(() =>
  filtered.value
    ? `showing ${formatCount(visibleGroupCount.value)} of ${formatCount(totalGroupCount.value)}`
    : '',
)

/* ---------- export ---------- */

/** `nametwin-batch-YYYY-MM-DD.csv`, using the local date. */
function defaultExportName(): string {
  const now = new Date()
  const year = now.getFullYear()
  const month = String(now.getMonth() + 1).padStart(2, '0')
  const day = String(now.getDate()).padStart(2, '0')
  return `nametwin-batch-${year}-${month}-${day}.csv`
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

  emit('error', '')

  try {
    const path = await saveDialog({
      title: 'Export batch results to CSV',
      defaultPath: defaultExportName(),
      filters: [{ name: 'CSV', extensions: ['csv'] }],
    })
    if (!path) return

    exporting.value = true
    await exportBatchCsv(current, path)
    emit('exported', path)
  } catch (e) {
    emit('error', `Could not export: ${describeExportError(e)}`)
  } finally {
    exporting.value = false
  }
}

/* ---------- progress text ---------- */

/** Phrased like the duplicate scan, so the two modes read the same. */
const scanProgressText = computed(() => `Scanning ${phaseLabel.value}…`)
const scanProgressCounts = computed(
  () =>
    `${formatCount(props.progress.filesSeen)} files, ${formatCount(props.progress.foldersVisited)} folders`,
)

const phaseLabel = computed(() =>
  props.progress.phase === 'batch' ? 'new batch' : 'main folder',
)
</script>

<template>
  <div class="batch">
    <!-- Same Sources panel shape as duplicate mode, in the same position. -->
    <SourcesPanel
      mode="batch"
      :main-folder="mainFolder"
      :batch-folders="batchFolders"
      :scanning="scanning"
      :progress-text="scanProgressText"
      :progress-counts="scanProgressCounts"
      primary-label="Check batch"
      :can-start="Boolean(mainFolder) && batchFolders.length > 0"
      :fuzzy="fuzzy"
      :noise-word-count="noiseWords.length"
      :busy="scanning"
      @add-batch="addBatchFolders"
      @remove-batch="removeBatchFolder"
      @choose-main="chooseMain"
      @start="startCheck"
      @cancel="cancel"
      @update:fuzzy="emit('update:fuzzy', $event)"
      @open-noise="emit('open-noise')"
    />

    <!-- Errors, notices and the export confirmation belong directly under the
         sources panel, above the results toolbar. -->
    <slot name="banners" />

    <!-- Results toolbar, present only once a check has produced results. -->
    <div v-if="result" class="toolbar-row">
      <ResultsToolbar
        :tabs="batchTabs"
        :active-tab="activeBatchTab"
        :stats="summaryStats"
        :search="search"
        :type-filter="typeFilter"
        :sort-mode="sortMode"
        :show-only-newer-control="true"
        :show-only-newer="onlyNewer"
        :can-export="canExport"
        :exporting="exporting"
        :busy="scanning"
        :filtered-note="filteredNote"
        @update:search="search = $event"
        @update:type-filter="typeFilter = $event"
        @update:sort-mode="sortMode = $event"
        @update:show-only-newer="onlyNewer = $event"
        @update:active-tab="activeBatchTab = $event as 'match' | 'possible' | 'not-in-main' | 'unparsed'"
        @export="exportResults"
      />
    </div>

    <div class="results">
      <p v-if="!result" class="empty-state">
        Choose the main folder, add your new batch, then press Check batch
      </p>

      <template v-else>
        <div class="list-area">
          <p v-if="activeBatchTab === 'match' && totalGroupCount === 0" class="empty-state">
            Every new file already matches a main file
          </p>
          <p v-else-if="activeBatchTab === 'match' && totalGroupCount > 0 && matchGroups.length === 0" class="empty-state">
            No matches in main match the current filters.
          </p>
          <BatchGroupList
            v-else-if="activeBatchTab === 'match' && totalGroupCount > 0 && matchGroups.length > 0"
            :key="activeBatchTab"
            section="match"
            :match-groups="matchGroups"
            :possible-groups="[]"
            :not-in-main="[]"
            :busy="scanning"
            :scroll-top="batchScroll[activeBatchTab] || 0"
            @update:scroll-top="batchScroll[activeBatchTab] = $event"
            @open="$emit('open', $event)"
            @reveal="$emit('reveal', $event)"
            @copied="$emit('copied')"
            @copy-failed="$emit('copy-failed')"
          />

          <p v-else-if="activeBatchTab === 'possible' && possibleGroups.length === 0" class="empty-state">
            No possible matches. Turn on fuzzy matching and scan again to look for near-matches.
          </p>
          <BatchGroupList
            v-else-if="activeBatchTab === 'possible' && possibleGroups.length > 0"
            :key="activeBatchTab"
            section="possible"
            :match-groups="[]"
            :possible-groups="possibleGroups"
            :not-in-main="[]"
            :busy="scanning"
            :scroll-top="batchScroll[activeBatchTab] || 0"
            @update:scroll-top="batchScroll[activeBatchTab] = $event"
            @open="$emit('open', $event)"
            @reveal="$emit('reveal', $event)"
            @copied="$emit('copied')"
            @copy-failed="$emit('copy-failed')"
          />

          <p v-else-if="activeBatchTab === 'not-in-main' && notInMain.length === 0" class="empty-state">
            No new names are outside the main folder.
          </p>
          <BatchGroupList
            v-else-if="activeBatchTab === 'not-in-main' && notInMain.length > 0"
            :key="activeBatchTab"
            section="not-in-main"
            :match-groups="[]"
            :possible-groups="[]"
            :not-in-main="notInMain"
            :busy="scanning"
            :scroll-top="batchScroll[activeBatchTab] || 0"
            @update:scroll-top="batchScroll[activeBatchTab] = $event"
            @open="$emit('open', $event)"
            @reveal="$emit('reveal', $event)"
            @copied="$emit('copied')"
            @copy-failed="$emit('copy-failed')"
          />

          <p v-else-if="activeBatchTab === 'unparsed' && unparsedFiles.length === 0" class="empty-state">
            No unparsed batch names found.
          </p>
          <UnparsedList
            v-else-if="activeBatchTab === 'unparsed' && unparsedFiles.length > 0"
            :files="unparsedFiles"
            class="unparsed-area"
          />
        </div>
      </template>
    </div>
  </div>
</template>

<style scoped>
.batch {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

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
</style>
