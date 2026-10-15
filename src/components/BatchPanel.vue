<script setup lang="ts">
import { computed, ref } from 'vue'
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import BatchGroupList from './BatchGroupList.vue'
import ResultsToolbar from './ResultsToolbar.vue'
import SourcesPanel from './SourcesPanel.vue'
import UnparsedList from './UnparsedList.vue'
import { cancelScan, checkBatch, exportBatchCsv } from '../lib/api'
import { formatCount, lastSegment } from '../lib/format'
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
  const c = r.counts
  return [
    { label: 'batch files', value: formatCount(r.totalBatchFiles) },
    { label: 'match main', value: formatCount(c.batchMatched) },
    { label: 'not in main', value: formatCount(c.batchNotInMain), muted: true },
    { label: 'unparsed', value: formatCount(c.batchUnparsed), muted: true },
    { label: 'skipped', value: formatCount(r.skippedItems), muted: true },
    {
      label: 'main files compared',
      value: formatCount(r.totalMainFiles),
      title: 'Files read from the main folder for comparison',
      muted: true,
    },
  ]
})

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
      :scanning="scanning"
      :progress-text="scanProgressText"
      :progress-counts="scanProgressCounts"
      primary-label="Check batch"
      :can-start="Boolean(mainFolder) && batchFolders.length > 0"
      :fuzzy="fuzzy"
      :noise-word-count="noiseWords.length"
      :busy="scanning"
      @add="addBatchFolders"
      @start="startCheck"
      @cancel="cancel"
      @update:fuzzy="emit('update:fuzzy', $event)"
      @open-noise="emit('open-noise')"
    >
      <div class="main-slot">
        <div class="main-chip" :class="{ empty: !mainFolder }">
          <span class="main-label">Main</span>
          <span v-if="mainFolder" class="main-name" :title="mainFolder">
            {{ lastSegment(mainFolder) }}
          </span>
          <span v-else class="main-name muted">not chosen</span>
          <button
            type="button"
            class="btn secondary small"
            :disabled="scanning"
            @click="chooseMain"
          >
            {{ mainFolder ? 'Change' : 'Choose' }}
          </button>
        </div>

        <div class="batch-folder-slot">
          <span class="slot-label">New batch folders</span>
          <div class="chip-row">
            <span v-for="folder in batchFolders" :key="folder" class="chip" :title="folder">
              <span class="chip-name">{{ lastSegment(folder) }}</span>
              <button
                type="button"
                class="chip-remove"
                :aria-label="`Remove ${folder}`"
                :disabled="scanning"
                @click="removeBatchFolder(folder)"
              >
                ×
              </button>
            </span>
            <button type="button" class="btn small" :disabled="scanning" @click="addBatchFolders">
              Add batch folder
            </button>
          </div>
          <p v-if="batchFolders.length === 0" class="slot-hint">
            Add at least one new batch folder to check.
          </p>
        </div>
      </div>
    </SourcesPanel>

    <!-- Results toolbar, present only once a check has produced results. -->
    <div v-if="result" class="toolbar-row">
      <ResultsToolbar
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
        @export="exportResults"
      />
    </div>

    <div class="results">
      <p v-if="!result" class="empty-state">
        Choose the main folder, add your new batch, then press Check batch
      </p>

      <template v-else>
        <div class="list-area">
          <p v-if="totalGroupCount === 0" class="empty-state">
            Every new file already matches a main file
          </p>
          <p v-else-if="visibleGroupCount === 0" class="empty-state">
            No groups match the current filters.
          </p>
          <BatchGroupList
            v-else
            :match-groups="matchGroups"
            :possible-groups="possibleGroups"
            :not-in-main="notInMain"
            :busy="scanning"
            @open="$emit('open', $event)"
            @reveal="$emit('reveal', $event)"
            @copied="$emit('copied')"
            @copy-failed="$emit('copy-failed')"
          />
        </div>

        <UnparsedList v-if="unparsedFiles.length" :files="unparsedFiles" class="unparsed-area" />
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

/* Two labelled source slots side by side, wrapping to one column when narrow. */
.main-slot {
  display: flex;
  align-items: flex-start;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-4);
  min-width: 0;
}

.batch-folder-slot {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  min-width: 0;
  flex: 1;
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

.main-chip {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  max-width: 340px;
  height: var(--control-h);
  padding: 0 var(--sp-1) 0 var(--sp-3);
  background: var(--chip-bg);
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  font-size: 12px;
}

.main-label {
  font-weight: 650;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  font-size: 10px;
  color: var(--text-muted);
  white-space: nowrap;
}

.main-name {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  font-weight: 500;
}

.main-name.muted {
  color: var(--text-muted);
  font-weight: 400;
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
</style>
