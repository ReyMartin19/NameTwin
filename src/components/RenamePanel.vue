<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { save as saveDialog, open } from '@tauri-apps/plugin-dialog'
import { RecycleScroller } from 'vue-virtual-scroller'
import StatChip from './StatChip.vue'
import type {
  ExistingFile,
  ExecutionPlan,
  JournalPhase,
  PlannedRename,
  RenameApplyResult,
  RenamePlan,
  RenameRecoveryInfo,
  RenameRule,
  RenameRules,
  RenameSource,
} from '../types'
import {
  exportRenameCsv,
  renameApply,
  renameBuildExecutionPlan,
  renameCancel,
  renameListFiles,
  renamePlan,
  renameRecheck,
  renameRecover,
  renameRecoveryInfo,
  renameUndo,
  showInFolder,
} from '../lib/api'
import { lastSegment } from '../lib/format'

const props = defineProps<{
  busy: boolean
  rules: RenameRules
  folders: string[]
  active?: boolean
}>()

const emit = defineEmits<{
  (e: 'update:rules', value: RenameRules): void
  (e: 'update:folders', value: string[]): void
  (e: 'busy-change', value: boolean): void
  (e: 'guide', value: 'rename-setup' | 'rename-rules' | 'rename-preview'): void
}>()

function cloneRules<T>(v: T): T { return JSON.parse(JSON.stringify(v)) as T }

const loadingFiles = ref(false)
const planning = ref(false)
const applying = ref(false)
const loadError = ref<string | null>(null)
const planError = ref<string | null>(null)
const applyError = ref<string | null>(null)
const infoMessage = ref<string | null>(null)

const sources = ref<RenameSource[]>([])
const existingFiles = ref<ExistingFile[]>([])
const plan = ref<RenamePlan | null>(null)
const executionPlan = ref<ExecutionPlan | null>(null)
const result = ref<RenameApplyResult | null>(null)
const recovery = ref<RenameRecoveryInfo | null>(null)
const recoveryError = ref<string | null>(null)
const showConfirm = ref(false)
const activeTab = ref<'preview' | 'history'>('preview')
const statusFilter = ref<'all' | 'willChange' | 'conflict' | 'problem' | 'unchanged' | 'conflictOrProblem'>('all')
const search = ref('')
const sortBy = ref<'status' | 'oldName' | 'newName' | 'folder'>('status')
const sortDir = ref<'asc' | 'desc'>('asc')

const includeSubfolders = ref(false)
const fileTypes = ref<'office' | 'all'>('office')
const skippedUnsupported = ref(0)

const excluded = ref<Set<string>>(new Set())
const renderMs = ref<number | null>(null)
const renderCount = ref(0)
let previewDebounce: ReturnType<typeof setTimeout> | null = null

const localRules = ref<RenameRules>(cloneRules(props.rules))
const localFolders = ref<string[]>([...props.folders])
const showAllFolders = ref(false)

const visibleFolders = computed(() => {
  if (showAllFolders.value) return localFolders.value

  const folders: string[] = []
  let nameLength = 0
  for (const folder of localFolders.value) {
    if (folders.length >= 5) break
    const name = lastSegment(folder)
    if (folders.length > 0 && nameLength + name.length > 64) break
    folders.push(folder)
    nameLength += name.length
  }
  return folders
})

const hiddenFolderCount = computed(() => Math.max(0, localFolders.value.length - visibleFolders.value.length))

watch(() => props.rules, (v) => { localRules.value = cloneRules(v) }, { deep: true })
watch(() => props.folders, (v) => { localFolders.value = [...v] })
watch(() => props.active, async (isActive) => { if (isActive) await refreshRecovery() })

function emitRules() {
  emit('update:rules', cloneRules(localRules.value))
  schedulePreview()
}
function emitFolders() { emit('update:folders', [...localFolders.value]) }
function schedulePreview() {
  if (previewDebounce) clearTimeout(previewDebounce)
  previewDebounce = setTimeout(() => {
    previewDebounce = null
    if (sources.value.length > 0 && localFolders.value.length > 0) void buildPreview()
  }, 150)
}

const willChangeRows = computed(() => (plan.value?.rows ?? []).filter(r => r.status === 'willChange'))
const selectedWillChangeRows = computed(() => willChangeRows.value.filter(r => !excluded.value.has(r.path)))
const excludedWillChangeCount = computed(() => willChangeRows.value.length - selectedWillChangeRows.value.length)
const conflictRows = computed(() => (plan.value?.rows ?? []).filter(r => r.status === 'conflict'))
const problemRows = computed(() => (plan.value?.rows ?? []).filter(r => r.status === 'problem'))
const unchangedRows = computed(() => (plan.value?.rows ?? []).filter(r => r.status === 'unchanged'))

const sortedRows = computed(() => {
  const rows = [...(plan.value?.rows ?? [])]
  const dir = sortDir.value === 'asc' ? 1 : -1
  const statusOrder: Record<string, number> = { conflict: 0, problem: 1, willChange: 2, unchanged: 3 }
  rows.sort((a, b) => {
    let av: string | number = ''
    let bv: string | number = ''
    switch (sortBy.value) {
      case 'status': av = statusOrder[a.status] ?? 9; bv = statusOrder[b.status] ?? 9; break
      case 'oldName': av = a.oldName.toLowerCase(); bv = b.oldName.toLowerCase(); break
      case 'newName': av = a.newName.toLowerCase(); bv = b.newName.toLowerCase(); break
      case 'folder': av = a.folder.toLowerCase(); bv = b.folder.toLowerCase(); break
    }
    if (av < bv) return -1 * dir
    if (av > bv) return 1 * dir
    return a.oldName.toLowerCase().localeCompare(b.oldName.toLowerCase())
  })
  return rows
})

const filteredRows = computed(() => {
  const q = search.value.trim().toLowerCase()
  return sortedRows.value.filter(r => {
    if (statusFilter.value === 'willChange' && r.status !== 'willChange') return false
    if (statusFilter.value === 'conflict' && r.status !== 'conflict') return false
    if (statusFilter.value === 'problem' && r.status !== 'problem') return false
    if (statusFilter.value === 'unchanged' && r.status !== 'unchanged') return false
    if (statusFilter.value === 'conflictOrProblem' && r.status !== 'conflict' && r.status !== 'problem') return false
    if (!q) return true
    return r.oldName.toLowerCase().includes(q) || r.newName.toLowerCase().includes(q) || r.folder.toLowerCase().includes(q) || (r.reason || '').toLowerCase().includes(q)
  })
})

const scrollerRows = computed(() => filteredRows.value.map((r, i) => ({ ...r, id: r.path + '|' + i })))

watch(filteredRows, async (rows) => {
  const t0 = performance.now()
  await nextTick()
  renderMs.value = Math.round((performance.now() - t0) * 100) / 100
  renderCount.value = rows.length
}, { flush: 'post' })

const canApply = computed(() =>
  !applying.value && !loadingFiles.value && !planning.value && !!executionPlan.value && selectedWillChangeRows.value.length > 0
)

const excludedCount = computed(() => (plan.value?.rows.length ?? 0) - selectedWillChangeRows.value.length)

function statusLabel(status: PlannedRename['status']): string {
  switch (status) {
    case 'willChange': return 'Will change'
    case 'unchanged': return 'Unchanged'
    case 'conflict': return 'Conflict'
    case 'problem': return 'Problem'
  }
}

function phaseLabel(phase: JournalPhase): string {
  switch (phase) {
    case 'committed': return 'Completed'
    case 'completedWithFailures': return 'Completed with failures'
    case 'canceled': return 'Canceled'
    case 'rolledBack': return 'Rolled back'
    case 'undone': return 'Undone'
    case 'applying': return 'Interrupted (applying)'
    case 'recovering': return 'Interrupted (recovering)'
    case 'undoing': return 'Interrupted (undoing)'
  }
}

function ruleLabel(rule: RenameRule): string {
  switch (rule.operation.type) {
    case 'changeCase': return `Change case (${rule.operation.options.mode})`
    case 'addText': return `Add text (${rule.operation.options.position})`
    case 'findReplace': return 'Find & replace'
    case 'removeJunk': return 'Remove junk'
    case 'tidy': return 'Tidy'
    case 'nameOrder': return 'Name order (First / Last)'
    case 'lowercaseExtension': return 'Lowercase extension'
  }
}

function nameDiff(oldName: string, newName: string): { prefix: string; oldMid: string; newMid: string; suffix: string } {
  if (oldName === newName) return { prefix: oldName, oldMid: '', newMid: '', suffix: '' }
  let i = 0
  const max = Math.min(oldName.length, newName.length)
  while (i < max && oldName[i] === newName[i]) i++
  let o = oldName.length - 1
  let n = newName.length - 1
  while (o >= i && n >= i && oldName[o] === newName[n]) { o--; n-- }
  return { prefix: oldName.slice(0, i), oldMid: oldName.slice(i, o + 1), newMid: newName.slice(i, n + 1), suffix: oldName.slice(o + 1) }
}

async function pickFolders() {
  const selected = await open({ directory: true, multiple: true, title: 'Choose folders to rename files in' })
  if (!selected) return
  const picked = Array.isArray(selected) ? selected : [selected]
  const next = [...localFolders.value]
  for (const p of picked) { if (!next.includes(p)) next.push(p) }
  if (next.length === localFolders.value.length) return
  localFolders.value = next
  emitFolders()
  await loadFiles()
}

function removeFolder(path: string) {
  localFolders.value = localFolders.value.filter(f => f !== path)
  emitFolders()
  void loadFiles()
}

async function loadFiles() {
  loadingFiles.value = true
  loadError.value = null
  planError.value = null
  infoMessage.value = null
  result.value = null
  if (localFolders.value.length === 0) {
    sources.value = []
    existingFiles.value = []
    skippedUnsupported.value = 0
    plan.value = null
    executionPlan.value = null
    excluded.value = new Set()
    loadingFiles.value = false
    return
  }
  try {
    const res = await renameListFiles(localFolders.value, includeSubfolders.value, fileTypes.value)
    sources.value = res.files
    skippedUnsupported.value = res.skippedUnsupported
    existingFiles.value = res.files.map(i => ({ path: i.path, folder: i.folder, name: i.name }))
    excluded.value = new Set()
    await buildPreview()
  } catch (e) {
    loadError.value = String(e)
    sources.value = []
    existingFiles.value = []
    skippedUnsupported.value = 0
    plan.value = null
    executionPlan.value = null
  } finally {
    loadingFiles.value = false
  }
}

async function buildPreview() {
  if (localFolders.value.length === 0) { plan.value = null; executionPlan.value = null; return }
  planning.value = true
  planError.value = null
  try {
    const nextPlan = await renamePlan(sources.value, existingFiles.value, localRules.value)
    const nextExcluded = new Set<string>()
    for (const row of nextPlan.rows) {
      if (row.status === 'willChange' && excluded.value.has(row.path)) nextExcluded.add(row.path)
    }
    excluded.value = nextExcluded
    plan.value = nextPlan
    await rebuildExecutionPlan()
  } catch (e) {
    planError.value = String(e)
    plan.value = null
    executionPlan.value = null
  } finally {
    planning.value = false
  }
}

async function rebuildExecutionPlan() {
  if (!plan.value) { executionPlan.value = null; return }
  const selected = new Set(selectedWillChangeRows.value.map(r => r.path))
  const planForApply: RenamePlan = {
    rows: plan.value.rows.map(r => {
      if (r.status === 'willChange' && !selected.has(r.path)) {
        return { ...r, status: 'unchanged' as const, reason: 'Excluded by you (not applied).' }
      }
      return r
    }),
    counts: { ...plan.value.counts },
  }
  const counts = { willChange: 0, unchanged: 0, conflicts: 0, problems: 0 }
  for (const r of planForApply.rows) {
    if (r.status === 'willChange') counts.willChange++
    else if (r.status === 'unchanged') counts.unchanged++
    else if (r.status === 'conflict') counts.conflicts++
    else if (r.status === 'problem') counts.problems++
  }
  planForApply.counts = counts
  if (counts.willChange > 0) {
    executionPlan.value = await renameBuildExecutionPlan(planForApply, existingFiles.value)
  } else {
    executionPlan.value = null
  }
}

function toggleExclude(path: string) {
  const next = new Set(excluded.value)
  if (next.has(path)) next.delete(path); else next.add(path)
  excluded.value = next
  void rebuildExecutionPlan().catch(e => { planError.value = String(e) })
}
function setAllVisible(checked: boolean) {
  const next = new Set(excluded.value)
  for (const row of filteredRows.value) {
    if (row.status !== 'willChange') continue
    if (checked) next.delete(row.path); else next.add(row.path)
  }
  excluded.value = next
  void rebuildExecutionPlan().catch(e => { planError.value = String(e) })
}

async function refreshRecovery() {
  try { recoveryError.value = null; recovery.value = await renameRecoveryInfo() } catch (e) { recoveryError.value = String(e) }
}

async function requestApply() {
  applyError.value = null
  infoMessage.value = null
  if (!executionPlan.value || selectedWillChangeRows.value.length === 0) return
  try { await renameRecheck(executionPlan.value) } catch (e) {
    applyError.value = `Sources changed since this preview: ${String(e)} Refresh the preview, then review and apply again.`
    return
  }
  showConfirm.value = true
}

async function confirmApply() {
  if (!executionPlan.value) return
  showConfirm.value = false
  applying.value = true
  emit('busy-change', true)
  applyError.value = null
  infoMessage.value = null
  try {
    await renameRecheck(executionPlan.value)
    const res = await renameApply(executionPlan.value)
    result.value = res
    await loadFiles()
    await refreshRecovery()
  } catch (e) {
    applyError.value = String(e)
    await refreshRecovery()
  } finally {
    applying.value = false
    emit('busy-change', false)
  }
}

async function cancelApply() { try { await renameCancel() } catch { /* ignore */ } }

async function doRecover(journalPath: string) {
  try {
    applyError.value = null
    await renameRecover(journalPath)
    infoMessage.value = 'Recovery completed. Review the folder and refresh the preview.'
    await refreshRecovery()
    await loadFiles()
  } catch (e) { applyError.value = String(e); await refreshRecovery() }
}

async function doUndo(journalPath: string) {
  try {
    applyError.value = null
    await renameUndo(journalPath)
    infoMessage.value = 'Undo completed. The renamed files were restored.'
    await refreshRecovery()
    await loadFiles()
  } catch (e) { applyError.value = String(e); await refreshRecovery() }
}

async function openFolder(path: string) { try { await showInFolder(path) } catch (e) { applyError.value = String(e) } }

function onRuleToggle(index: number, enabled: boolean) { localRules.value.rules[index].enabled = enabled; emitRules() }
function onRuleOption(rule: RenameRule, key: string, value: unknown) { ;(rule.operation as any).options[key] = value; emitRules() }
function updateKeepAsWritten(text: string) { localRules.value.keepAsWritten = text.split(',').map(s => s.trim()).filter(Boolean); emitRules() }
function updateParticles(text: string) { localRules.value.particles = text.split(',').map(s => s.trim()).filter(Boolean); emitRules() }
function updateJunkWords(rule: RenameRule, text: string) { ;(rule.operation as any).options.words = text.split(',').map(s => s.trim()).filter(Boolean); emitRules() }
function moveRule(index: number, dir: -1 | 1) {
  const next = index + dir
  if (next < 0 || next >= localRules.value.rules.length) return
  const arr = localRules.value.rules
  const [item] = arr.splice(index, 1)
  arr.splice(next, 0, item)
  emitRules()
}

async function exportPreview() {
  if (!plan.value) return
  const savePath = await saveDialog({ defaultPath: 'nametwin-rename-preview.csv', filters: [{ name: 'CSV', extensions: ['csv'] }] })
  if (!savePath) return
  const rows = filteredRows.value.map(r => ({
    status: statusLabel(r.status) + (r.status === 'willChange' && excluded.value.has(r.path) ? ' (excluded by you)' : ''),
    oldName: r.oldName,
    newName: r.newName,
    folder: r.folder,
    reason: r.reason ?? (r.status === 'willChange' ? (excluded.value.has(r.path) ? 'Excluded by you (not applied).' : 'Ready') : ''),
  }))
  await exportRenameCsv(rows, savePath)
  infoMessage.value = `Exported preview to ${savePath}`
}

async function bench(n: number) {
  const rows: PlannedRename[] = []
  for (let i = 0; i < n; i++) {
    const status = i % 11 === 0 ? 'conflict' : i % 17 === 0 ? 'problem' : i % 5 === 0 ? 'unchanged' : 'willChange'
    rows.push({
      path: `C:\\bench\\folder\\file_${i}.xlsx`,
      folder: 'C:\\bench\\folder',
      oldName: `file_${i} name (${i}).xlsx`,
      newName: status === 'willChange' ? `File ${i} Name.xlsx` : `file_${i} name (${i}).xlsx`,
      sizeBytes: 1000 + i,
      modifiedUnixMs: Date.now(),
      status: status as PlannedRename['status'],
      reason: status === 'conflict' ? 'A different file already uses this name.' : status === 'problem' ? 'Invalid filename.' : null,
      lowConfidence: i % 29 === 0,
    })
  }
  const t0 = performance.now()
  plan.value = { rows, counts: { willChange: rows.filter(r=>r.status==='willChange').length, unchanged: rows.filter(r=>r.status==='unchanged').length, conflicts: rows.filter(r=>r.status==='conflict').length, problems: rows.filter(r=>r.status==='problem').length } }
  executionPlan.value = null
  excluded.value = new Set()
  await nextTick()
  renderMs.value = Math.round((performance.now() - t0) * 100) / 100
  renderCount.value = rows.length
  infoMessage.value = `Benchmark: ${n.toLocaleString()} rows generated; virtualized list updated in ${renderMs.value} ms (measured around nextTick). Scroll/filter/sort remain responsive.`
}

onMounted(async () => { await refreshRecovery() })
onBeforeUnmount(() => {
  if (previewDebounce) clearTimeout(previewDebounce)
})
</script>

<template>
  <div class="rename-panel">
    <div v-if="recoveryError" class="banner error">{{ recoveryError }}</div>

    <section v-if="recovery && (recovery.interrupted.length > 0 || recovery.leftoverTempFiles.length > 0 || recovery.unreadableJournals.length > 0)" class="recovery-box" aria-label="Recovery needed">
      <div class="recovery-head"><strong>Recovery needed</strong><span>Something was interrupted or left behind. Nothing is deleted automatically.</span></div>
      <div v-for="item in recovery.interrupted" :key="item.path" class="recovery-item">
        <div class="recovery-item-main">
          <span class="badge danger">Interrupted</span>
          <span class="recovery-title">{{ phaseLabel(item.phase) }}</span>
          <span class="recovery-meta">{{ item.renamed }} renamed, {{ item.failed }} failed, {{ item.skipped }} untouched</span>
        </div>
        <p class="recovery-detail">Journal: <code>{{ item.path }}</code></p>
        <p class="recovery-detail">Resume/roll back will reconcile this batch safely: it completes or rolls back only the unfinished group and keeps/records completed work as the journal indicates. No files are overwritten.</p>
        <div class="recovery-actions">
          <button type="button" class="btn secondary" @click="doRecover(item.path)">Resume / Roll back safely</button>
          <button type="button" class="btn secondary" @click="openFolder(item.folders[0])" :disabled="!item.folders[0]">Show folder</button>
        </div>
      </div>
      <div v-if="recovery.unreadableJournals.length > 0" class="leftovers">
        <p class="leftovers-title">Unreadable journals (reported only, never deleted by the app)</p>
        <p class="leftovers-note">These journal files could not be read or use an older format. They were skipped so the rest of recovery and history still work.</p>
        <div v-for="item in recovery.unreadableJournals" :key="item.path" class="leftover-row">
          <div class="leftover-main">
            <code class="leftover-path">{{ item.fileName }}</code>
            <span class="leftover-meta">{{ item.reason }}</span>
          </div>
          <button type="button" class="btn secondary" @click="openFolder(item.path)">Show in folder</button>
        </div>
      </div>
      <div v-if="recovery.leftoverTempFiles.length > 0" class="leftovers">
        <p class="leftovers-title">Leftover temp files (reported only, never deleted by the app)</p>
        <p class="leftovers-note">These files may be a renamed user record left behind by an old crash. The app does not delete them. Check the folder before taking action.</p>
        <div v-for="tmp in recovery.leftoverTempFiles" :key="tmp.path" class="leftover-row">
          <div class="leftover-main">
            <code class="leftover-path">{{ tmp.path }}</code>
            <span class="leftover-meta"><template v-if="tmp.originalName">Original name: {{ tmp.originalName }}</template><template v-else>Original name: unknown (no matching journal record)</template></span>
          </div>
          <button type="button" class="btn secondary" @click="openFolder(tmp.folder)">Show in folder</button>
        </div>
      </div>
    </section>

    <div class="layout">
      <section class="card folders-card">
        <div class="card-head">
          <div class="card-heading">
            <span class="section-step">SETUP</span>
          </div>
          <button type="button" class="btn secondary small guide-trigger" data-tour-trigger="rename-setup" aria-label="Setup guide" @click="emit('guide', 'rename-setup')">?</button>
        </div>
        <div class="options-row">
          <select class="setup-file-types" v-model="fileTypes" aria-label="File types" :disabled="applying">
            <option value="office">Excel / Word only</option>
            <option value="all">All file types</option>
          </select>
          <label class="inline-check"><input type="checkbox" v-model="includeSubfolders" :disabled="applying" /> Include subfolders</label>
        </div>
        <div class="folder-picker-row setup-folder-picker">
          <button type="button" class="btn secondary small" @click="pickFolders" :disabled="applying">Add folder</button>
          <span class="folder-separator" aria-hidden="true"></span>
          <div v-if="localFolders.length === 0" class="folder-placeholder" aria-label="No folders selected">
            <span>Folder name</span>
          </div>
          <div v-else class="folder-chips" :class="{ expanded: showAllFolders }">
            <div v-for="folder in visibleFolders" :key="folder" class="folder-chip" :title="folder">
              <span class="folder-name">{{ lastSegment(folder) }}</span>
              <button
                type="button"
                class="folder-remove"
                :aria-label="`Remove ${lastSegment(folder)} folder`"
                :title="`Remove ${lastSegment(folder)} folder`"
                :disabled="applying"
                @click="removeFolder(folder)"
              >×</button>
            </div>
            <button
              v-if="hiddenFolderCount > 0"
              type="button"
              class="folder-more"
              @click="showAllFolders = true"
            >See all +{{ hiddenFolderCount }}</button>
            <button
              v-else-if="showAllFolders"
              type="button"
              class="folder-more"
              @click="showAllFolders = false"
            >Show less</button>
          </div>
        </div>
        <div class="stats setup-stats">
          <StatChip label="Files loaded" :value="sources.length" />
          <StatChip label="Will change" :value="plan?.counts.willChange ?? 0" />
          <StatChip label="Excluded by you" :value="excludedWillChangeCount" :muted="excludedWillChangeCount === 0" />
          <StatChip label="Unchanged" :value="plan?.counts.unchanged ?? 0" :muted="(plan?.counts.unchanged ?? 0) === 0" />
          <StatChip label="Conflicts" :value="plan?.counts.conflicts ?? 0" :muted="(plan?.counts.conflicts ?? 0) === 0" />
          <StatChip label="Problems" :value="plan?.counts.problems ?? 0" :muted="(plan?.counts.problems ?? 0) === 0" />
        </div>
        <p v-if="skippedUnsupported > 0" class="muted skip-note">{{ skippedUnsupported.toLocaleString() }} files skipped: unsupported type (default scope is Excel/Word). Switch to â€œAll file typesâ€ to include them.</p>
        <p v-if="loadingFiles" class="muted">Loading filesâ€¦</p>
        <p v-if="loadError" class="banner error">{{ loadError }}</p>
      </section>

      <section class="card rules-card">
        <div class="card-head">
          <div class="card-heading">
            <span class="section-step">RULE</span>
          </div>
          <div class="rule-heading-actions">
            <span class="enabled-count">{{ localRules.rules.filter(r => r.enabled).length }} enabled</span>
            <button type="button" class="btn secondary small guide-trigger" data-tour-trigger="rename-rules" aria-label="Rules guide" @click="emit('guide', 'rename-rules')">?</button>
          </div>
        </div>
        <div class="rules">
          <div v-for="(rule, index) in localRules.rules" :key="index" class="rule-row" :class="{ 'rule-first': index === 0, 'rule-second': index === 1 }">
            <div class="rule-top">
              <label class="rule-toggle">
                <input type="checkbox" :checked="rule.enabled" @change="onRuleToggle(index, ($event.target as HTMLInputElement).checked)" />
                <span class="rule-name">{{ ruleLabel(rule) }}</span>
              </label>
              <div class="rule-order">
                <button type="button" class="btn secondary small" @click="moveRule(index, -1)" :disabled="index===0" title="Move rule up">â†‘</button>
                <button type="button" class="btn secondary small" @click="moveRule(index, 1)" :disabled="index===localRules.rules.length-1" title="Move rule down">â†“</button>
              </div>
            </div>
            <div class="rule-options" v-if="rule.operation.type === 'changeCase'">
              <label>Mode <select :value="rule.operation.options.mode" @change="onRuleOption(rule,'mode',($event.target as HTMLSelectElement).value)"><option value="titleCase">Title case</option><option value="uppercase">UPPERCASE</option><option value="lowercase">lowercase</option><option value="sentenceCase">Sentence case</option></select></label>
            </div>
            <div class="rule-options" v-else-if="rule.operation.type === 'addText'">
              <label>Text <input type="text" :value="rule.operation.options.text" @input="onRuleOption(rule,'text',($event.target as HTMLInputElement).value)" /></label>
              <label>Position <select :value="rule.operation.options.position" @change="onRuleOption(rule,'position',($event.target as HTMLSelectElement).value)"><option value="start">Start</option><option value="end">End</option></select></label>
              <label>Separator <input type="text" :value="rule.operation.options.separator" @input="onRuleOption(rule,'separator',($event.target as HTMLInputElement).value)" /></label>
            </div>
            <div class="rule-options" v-else-if="rule.operation.type === 'findReplace'">
              <label>Find <input type="text" :value="rule.operation.options.find" @input="onRuleOption(rule,'find',($event.target as HTMLInputElement).value)" /></label>
              <label>Replace <input type="text" :value="rule.operation.options.replacement" @input="onRuleOption(rule,'replacement',($event.target as HTMLInputElement).value)" /></label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.matchCase" @change="onRuleOption(rule,'matchCase',($event.target as HTMLInputElement).checked)" /> Match case</label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.wholeWord" @change="onRuleOption(rule,'wholeWord',($event.target as HTMLInputElement).checked)" /> Whole word</label>
            </div>
            <div class="rule-options" v-else-if="rule.operation.type === 'removeJunk'">
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.removeCopyMarkers" @change="onRuleOption(rule,'removeCopyMarkers',($event.target as HTMLInputElement).checked)" /> Remove (1), copy markers</label>
              <label class="wide">Extra words (comma separated) <input type="text" :value="rule.operation.options.words.join(', ')" @input="updateJunkWords(rule, ($event.target as HTMLInputElement).value)" /></label>
            </div>
            <div class="rule-options" v-else-if="rule.operation.type === 'tidy'">
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.trimEnds" @change="onRuleOption(rule,'trimEnds',($event.target as HTMLInputElement).checked)" /> Trim ends</label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.collapseSpaces" @change="onRuleOption(rule,'collapseSpaces',($event.target as HTMLInputElement).checked)" /> Collapse spaces</label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.underscoresToSpaces" @change="onRuleOption(rule,'underscoresToSpaces',($event.target as HTMLInputElement).checked)" /> Underscores to spaces</label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.commaSpacing" @change="onRuleOption(rule,'commaSpacing',($event.target as HTMLInputElement).checked)" /> Comma spacing</label>
              <label class="inline-check"><input type="checkbox" :checked="rule.operation.options.removeTrailingDotOrSpace" @change="onRuleOption(rule,'removeTrailingDotOrSpace',($event.target as HTMLInputElement).checked)" /> Remove trailing dot/space</label>
            </div>
            <div class="rule-options" v-else-if="rule.operation.type === 'nameOrder'">
              <label>Direction <select :value="rule.operation.options.direction" @change="onRuleOption(rule,'direction',($event.target as HTMLSelectElement).value)"><option value="lastFirstToFirstLast">Last, First â†’ First Last</option><option value="firstLastToLastFirst">First Last â†’ Last, First</option></select></label>
              <label class="inline-check"><input type="checkbox" :checked="localRules.lowercaseParticles" @change="localRules.lowercaseParticles = ($event.target as HTMLInputElement).checked; emitRules()" /> Lowercase particles</label>
              <label class="wide">Particles (comma separated) <input type="text" :value="localRules.particles.join(', ')" @input="updateParticles(($event.target as HTMLInputElement).value)" /></label>
            </div>
            <div class="rule-options" v-else><span class="muted">Lowercases the file extension.</span></div>
          </div>
          <div class="rule-row"><label class="rule-name wide">Keep as written (comma separated) <input type="text" :value="localRules.keepAsWritten.join(', ')" @input="updateKeepAsWritten(($event.target as HTMLInputElement).value)" placeholder="PCP, RN, MD, PA-C" /></label></div>
        </div>
      </section>
    </div>

    <section class="card preview-card">
      <div class="card-head">
        <div class="preview-heading">
          <div class="preview-title-row">
            <span class="section-step">PREVIEW</span>
            <button type="button" class="btn secondary small guide-trigger" data-tour-trigger="rename-preview" aria-label="Preview guide" @click="emit('guide', 'rename-preview')">?</button>
          </div>
          <div class="tabs" role="tablist" aria-label="Rename sections">
            <button type="button" role="tab" :aria-selected="activeTab === 'preview'" class="tab" :class="{ active: activeTab === 'preview' }" @click="activeTab = 'preview'">Preview</button>
            <button type="button" role="tab" :aria-selected="activeTab === 'history'" class="tab" :class="{ active: activeTab === 'history' }" @click="activeTab = 'history'; refreshRecovery()">History</button>
          </div>
        </div>
        <div class="card-actions">
          <button type="button" class="btn secondary" @click="buildPreview" :disabled="planning || loadingFiles || sources.length === 0">Refresh</button>
          <button type="button" class="btn secondary" @click="exportPreview" :disabled="!plan || plan.rows.length === 0">Export CSV</button>
          <button type="button" class="btn danger-btn" @click="requestApply" :disabled="!canApply" title="Review and confirm before renaming real files">Apply renames</button>
          <button v-if="applying" type="button" class="btn secondary" @click="cancelApply">Cancel after current file</button>
        </div>
      </div>
      <div v-if="planError" class="banner error">{{ planError }}</div>
      <div v-if="applyError" class="banner error">{{ applyError }}</div>
      <div v-if="infoMessage" class="banner info">{{ infoMessage }}</div>

      <div v-if="result" class="result-box" aria-label="Last apply result">
        <div class="result-head">
          <strong>{{ phaseLabel(result.phase) }}</strong>
          <span class="result-counts">{{ result.renamed }} renamed, {{ result.failed }} failed, {{ result.skipped }} untouched/skipped</span>
        </div>
        <p class="muted">Journal: <code>{{ result.journalPath }}</code></p>
        <div v-if="result.failures.length > 0" class="failures">
          <p class="failures-title">Failures (files left unchanged):</p>
          <div v-for="(f, i) in result.failures" :key="i" class="failure-row">
            <span class="badge danger">Failed</span>
            <span class="failure-path" :title="f.sourcePath">{{ lastSegment(f.sourcePath) }}</span>
            <span class="failure-reason">{{ f.message }}</span>
          </div>
        </div>
        <div class="recovery-actions">
          <button v-if="result.phase === 'committed' || result.phase === 'completedWithFailures' || result.phase === 'canceled'" type="button" class="btn secondary" @click="doUndo(result.journalPath)">Undo this batch</button>
        </div>
      </div>

      <div v-if="activeTab === 'preview'" class="preview">
        <div class="preview-filters">
          <label class="search">Search <input type="search" v-model="search" placeholder="Filter by name, folder, or reason" /></label>
          <label>Status
            <select v-model="statusFilter">
              <option value="all">All</option>
              <option value="willChange">Only changes</option>
              <option value="conflictOrProblem">Only conflicts and problems</option>
              <option value="conflict">Only conflicts</option>
              <option value="problem">Only problems</option>
              <option value="unchanged">Only unchanged</option>
            </select>
          </label>
          <label>Sort
            <select v-model="sortBy">
              <option value="status">Status</option>
              <option value="oldName">Current name</option>
              <option value="newName">New name</option>
              <option value="folder">Folder</option>
            </select>
          </label>
          <label>Direction
            <select v-model="sortDir"><option value="asc">Ascending</option><option value="desc">Descending</option></select>
          </label>
          <span class="muted">Showing {{ filteredRows.length.toLocaleString() }} of {{ (plan?.rows.length ?? 0).toLocaleString() }}</span>
          <span v-if="renderMs !== null" class="muted perf">Render/update: {{ renderMs }} ms for {{ renderCount.toLocaleString() }} rows (virtualized)</span>
        </div>
        <div class="preview-actions">
          <button type="button" class="btn secondary small" @click="setAllVisible(true)">Check visible will-change</button>
          <button type="button" class="btn secondary small" @click="setAllVisible(false)">Uncheck visible will-change</button>
          <span class="muted">Dev perf: </span>
          <button type="button" class="btn secondary small" @click="bench(5000)">Bench 5,000</button>
          <button type="button" class="btn secondary small" @click="bench(50000)">Bench 50,000</button>
        </div>

        <div class="table-head" aria-hidden="true">
          <span class="col-check">Apply</span>
          <span class="col-status">Status</span>
          <span class="col-old">Current name</span>
          <span class="col-new">New name / change</span>
          <span class="col-folder">Folder</span>
          <span class="col-reason">Reason</span>
        </div>
        <RecycleScroller
          v-if="scrollerRows.length > 0"
          class="scroller"
          :items="scrollerRows"
          :item-size="44"
          key-field="id"
          v-slot="{ item }"
        >
          <div class="row" :class="item.status">
            <span class="col-check">
              <input v-if="item.status === 'willChange'" type="checkbox" :checked="!excluded.has(item.path)" @change="toggleExclude(item.path)" :title="excluded.has(item.path) ? 'Excluded (will not be renamed)' : 'Included (will be renamed)'" />
              <span v-else class="muted">â€”</span>
            </span>
            <span class="col-status"><span class="badge" :class="item.status">{{ statusLabel(item.status) }}</span><span v-if="item.status==='willChange' && excluded.has(item.path)" class="badge muted-badge">Excluded</span></span>
            <span class="col-old name" :title="item.oldName">
              <template v-if="item.status==='willChange'">
                <span>{{ nameDiff(item.oldName, item.newName).prefix }}</span><span class="diff-old">{{ nameDiff(item.oldName, item.newName).oldMid }}</span><span>{{ nameDiff(item.oldName, item.newName).suffix }}</span>
              </template>
              <template v-else>{{ item.oldName }}</template>
            </span>
            <span class="col-new name" :title="item.newName">
              <template v-if="item.status==='willChange'">
                <span>{{ nameDiff(item.oldName, item.newName).prefix }}</span><span class="diff-new">{{ nameDiff(item.oldName, item.newName).newMid }}</span><span>{{ nameDiff(item.oldName, item.newName).suffix }}</span>
              </template>
              <template v-else>{{ item.newName }}</template>
            </span>
            <span class="col-folder folder" :title="item.folder">{{ lastSegment(item.folder) }}</span>
            <span class="col-reason reason">
              <span v-if="item.status==='willChange' && excluded.has(item.path)">Excluded by you (not applied).</span>
              <span v-else-if="item.reason">{{ item.reason }}</span>
              <span v-else-if="item.status === 'willChange'" class="muted">Ready</span>
              <span v-else class="muted">â€”</span>
              <span v-if="item.lowConfidence" class="low"> Low confidence</span>
            </span>
          </div>
        </RecycleScroller>
        <div v-else class="empty">
          <div>
            <div class="empty-icon" aria-hidden="true"><span>▧</span><b>→</b><span>▧</span></div>
            <h3>No files to preview</h3>
            <p>Add a folder, then load the preview to see the proposed names.</p>
          </div>
        </div>
      </div>

      <div v-else class="history">
        <div class="history-head">
          <p class="muted">Recent batches (kept up to 50; older completed journals are removed only when safe). Interrupted batches can be resumed/rolled back.</p>
          <button type="button" class="btn secondary" @click="refreshRecovery">Refresh</button>
        </div>
        <div v-if="!recovery || recovery.history.length === 0" class="muted">No rename history yet.</div>
        <div v-for="item in (recovery?.history ?? [])" :key="item.path" class="history-row">
          <div class="history-main">
            <span class="badge" :class="{ danger: item.interrupted || item.phase==='completedWithFailures', ok: item.phase==='committed' || item.phase==='undone' || item.phase==='rolledBack' }">{{ phaseLabel(item.phase) }}</span>
            <span class="history-counts">{{ item.renamed }} renamed, {{ item.failed }} failed, {{ item.skipped }} untouched</span>
            <code class="history-path" :title="item.path">{{ lastSegment(item.path) }}</code>
          </div>
          <div v-if="item.failures.length > 0" class="history-failures">
            <div v-for="(f, i) in item.failures" :key="i" class="failure-row compact">
              <span class="failure-path" :title="f.sourcePath">{{ lastSegment(f.sourcePath) }}</span>
              <span class="failure-reason">{{ f.message }}</span>
            </div>
          </div>
          <div class="recovery-actions">
            <button v-if="item.interrupted" type="button" class="btn secondary" @click="doRecover(item.path)">Resume / Roll back safely</button>
            <button v-if="item.phase === 'committed' || item.phase === 'completedWithFailures' || item.phase === 'canceled'" type="button" class="btn secondary" @click="doUndo(item.path)">Undo</button>
            <button type="button" class="btn secondary" @click="openFolder(item.folders[0])" :disabled="!item.folders[0]">Show folder</button>
          </div>
        </div>
      </div>
    </section>

    <div v-if="showConfirm" class="modal-backdrop" role="dialog" aria-modal="true" aria-label="Confirm rename">
      <div class="modal">
        <h3>Apply renames to real files?</h3>
        <p>This will rename <strong>{{ selectedWillChangeRows.length }}</strong> file{{ selectedWillChangeRows.length === 1 ? '' : 's' }} on disk.</p>
        <ul class="confirm-list">
          <li><strong>{{ selectedWillChangeRows.length }}</strong> will change (checked)</li>
          <li><strong>{{ excludedCount }}</strong> excluded ({{ excludedWillChangeCount }} unchecked by you, {{ conflictRows.length }} conflicts, {{ problemRows.length }} problems, {{ unchangedRows.length }} unchanged)</li>
          <li>Real files will be changed (renamed on disk). No files are deleted or overwritten.</li>
          <li>This batch can be undone from the result report or History.</li>
        </ul>
        <p class="muted">Conflicts and problems are excluded automatically. Unchecked rows are excluded by you.</p>
        <div class="modal-actions">
          <button type="button" class="btn secondary" @click="showConfirm = false">Cancel</button>
          <button type="button" class="btn danger-btn" @click="confirmApply">Rename {{ selectedWillChangeRows.length }} file{{ selectedWillChangeRows.length === 1 ? '' : 's' }}</button>
        </div>
      </div>
    </div>
  </div>
</template>


<style scoped>
.rename-panel { position: relative; display: grid; flex: 1; min-height: 0; grid-template-columns: minmax(0, 1.5fr) minmax(380px, 1fr); grid-template-rows: auto minmax(0, 1fr); column-gap: 20px; row-gap: 12px; align-items: stretch; padding: 0 4px 0 0; color: var(--text); }
.layout { display: contents; }
.folders-card { grid-column: 1; grid-row: 1; }
.rules-card { position: absolute; top: 0; right: 4px; width: 40%; height: 100%; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--control-border-strong) var(--control-bg); }
.preview-card { display: flex; flex-direction: column; grid-column: 1; grid-row: 2; min-height: 0; overflow: hidden; }
.recovery-box, .result-box, .banner { grid-column: 1 / -1; }
.card { background: var(--panel-bg); border: 1px solid var(--panel-border); border-radius: 8px; padding: 14px; min-width: 0; }
.card-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 12px; flex-wrap: wrap; }
.card-heading { display: flex; flex-direction: column; gap: 2px; }
.card-head h2 { margin: 0; font-size: 15px; font-weight: 700; }
.section-step { color: var(--accent); font-size: 10px; font-weight: 800; letter-spacing: .09em; line-height: 1.2; }
.enabled-count { color: var(--text-muted); border: 1px solid var(--panel-border); background: var(--control-bg); border-radius: 999px; padding: 3px 8px; font-size: 11px; }
.guide-trigger { width: 26px; height: 26px; padding: 0; font-weight: 700; }
.rule-heading-actions { display: flex; align-items: center; gap: 8px; }
.card-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; }
.muted { color: var(--text-muted); font-size: 12px; }
.stats { display: flex; align-items: stretch; flex-wrap: wrap; gap: 0; margin-top: 12px; padding: 8px 0 0; border-top: 1px solid var(--panel-border); }
.stats > * { position: relative; padding: 0 10px; }
.stats > *:first-child { padding-left: 0; }
.stats > * + *::before { position: absolute; top: 3px; bottom: 3px; left: 0; width: 1px; background: var(--panel-border); content: ''; }
.folder-picker-row { display: flex; align-items: center; gap: 8px; min-width: 0; }
.folder-picker-row > .btn { flex: none; height: 30px; }
.folder-chips { display: flex; align-items: center; gap: 6px; flex: 1; min-width: 0; overflow-x: auto; padding: 0 1px; scrollbar-width: thin; }
.folder-chips.expanded { flex-wrap: wrap; overflow-x: visible; }
.folder-separator { flex: none; width: 1px; height: 22px; background: var(--panel-border); }
.folder-placeholder { display: inline-flex; align-items: center; height: 30px; max-width: 180px; padding: 4px 9px; border: 1px dashed var(--control-border-strong); border-radius: 6px; background: var(--control-bg); color: var(--text-muted); font-size: 12px; }
.folder-placeholder span { opacity: .75; }
.folder-chip { display: inline-flex; flex: none; align-items: center; gap: 7px; height: 30px; max-width: 180px; padding: 4px 5px 4px 9px; border: 1px solid var(--panel-border); border-radius: 6px; background: var(--control-bg); font-size: 12px; }
.folder-name { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
.folder-remove { display: inline-grid; flex: none; width: 20px; height: 20px; padding: 0; place-items: center; border: 0; border-radius: 50%; background: transparent; color: var(--text-muted); font-size: 16px; line-height: 1; cursor: pointer; }
.folder-remove:hover:not(:disabled) { background: var(--surface-hover); color: var(--text); }
.folder-remove:disabled { opacity: .5; cursor: default; }
.folder-more { flex: none; min-height: 30px; padding: 4px 9px; border: 1px solid var(--panel-border); border-radius: 999px; background: var(--panel-bg); color: var(--text-muted); font: inherit; font-size: 12px; cursor: pointer; white-space: nowrap; }
.folder-more:hover { color: var(--text); background: var(--surface-hover); }
.options-row { display: flex; gap: 14px; align-items: center; flex-wrap: wrap; margin-bottom: 10px; padding-bottom: 10px; border-bottom: 1px solid var(--panel-border); font-size: 12px; color: var(--text-muted); }
.skip-note { margin-top: 8px; }
.rules { display: flex; flex-direction: column; gap: 6px; }
.rule-row { padding: 8px; border: 1px solid var(--panel-border); border-radius: 7px; background: var(--control-bg); }
.rule-row:last-child { margin-top: 2px; }
.rule-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.rule-order { display: flex; gap: 4px; }
.rule-toggle { display: flex; gap: 8px; align-items: center; font-size: 13px; font-weight: 600; }
.rule-options { display: flex; gap: 8px 10px; flex-wrap: wrap; margin-top: 8px; padding-left: 22px; font-size: 11px; color: var(--text-muted); }
.rule-options label { display: flex; gap: 6px; align-items: center; }
.rule-options input[type="text"] { height: 28px; font: inherit; font-size: 11px; padding: 3px 6px; border: 1px solid var(--control-border); border-radius: 5px; background: var(--input-bg); color: var(--text); }
.rule-options select { height: 28px; font-size: 11px; }
.rule-options .wide { flex: 1 1 260px; }
.rule-options .wide input { width: 100%; }
.inline-check { white-space: nowrap; }
select { appearance: none; padding-right: 28px; border: 1px solid var(--control-border); border-radius: 6px; background-color: var(--input-bg); background-image: linear-gradient(45deg, transparent 50%, var(--text-muted) 50%), linear-gradient(135deg, var(--text-muted) 50%, transparent 50%); background-position: calc(100% - 13px) 50%, calc(100% - 9px) 50%; background-repeat: no-repeat; background-size: 4px 4px; color: var(--text); cursor: pointer; }
select:hover:not(:disabled) { border-color: var(--accent); }
select:focus-visible { border-color: var(--focus); outline: 2px solid var(--focus); outline-offset: 2px; }
select:disabled { opacity: .55; cursor: default; }
input[type="checkbox"] { appearance: none; display: inline-grid; flex: none; width: 16px; height: 16px; margin: 0; place-content: center; border: 1px solid var(--control-border-strong); border-radius: 4px; background: var(--input-bg); color: var(--on-accent); cursor: pointer; transition: background-color .12s ease, border-color .12s ease, box-shadow .12s ease; }
input[type="checkbox"]::before { width: 7px; height: 4px; border-bottom: 2px solid currentColor; border-left: 2px solid currentColor; content: ''; transform: rotate(-45deg) scale(0); }
input[type="checkbox"]:checked { border-color: var(--accent); background: var(--accent); }
input[type="checkbox"]:checked::before { transform: rotate(-45deg) scale(1); }
input[type="checkbox"]:hover:not(:disabled) { border-color: var(--accent); }
input[type="checkbox"]:focus-visible { outline: 2px solid var(--focus); outline-offset: 2px; }
input[type="checkbox"]:disabled { opacity: .55; cursor: default; }
.preview-card > .card-head { padding-bottom: 10px; border-bottom: 1px solid var(--panel-border); }
.preview-card > .card-head { flex: none; }
.preview { display: flex; flex: 1; flex-direction: column; min-height: 0; }
.history { flex: 1; min-height: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--control-border-strong) var(--control-bg); }
.history::-webkit-scrollbar { width: 10px; }
.history::-webkit-scrollbar-track { background: var(--control-bg); }
.history::-webkit-scrollbar-thumb { border: 2px solid var(--panel-bg); border-radius: 999px; background: var(--control-border-strong); }
.history::-webkit-scrollbar-thumb:hover { background: var(--text-muted); }
.preview-heading { display: flex; flex-direction: column; align-items: flex-start; gap: 4px; }
.preview-title-row { display: flex; align-items: center; gap: 8px; }
.preview-heading h2 { margin: 0; font-size: 15px; }
.preview-heading .section-step { padding-right: 0; }
.tabs { display: flex; gap: 4px; }
.tab { border: 0; background: transparent; padding: 6px 8px; font: inherit; font-size: 12px; color: var(--text-muted); border-bottom: 2px solid transparent; cursor: pointer; }
.tab.active { color: var(--text); border-bottom-color: var(--accent, #2f6feb); font-weight: 600; }
.preview-filters { display: flex; gap: 12px; align-items: center; flex-wrap: wrap; margin: 10px 0; font-size: 12px; }
.preview-filters .search input { margin-left: 6px; min-width: 220px; padding: 5px 8px; border: 1px solid var(--panel-border, #ccc); border-radius: 6px; background: var(--input-bg, #fff); color: var(--text); }
.preview-actions { display: flex; gap: 8px; align-items: center; flex-wrap: wrap; margin-bottom: 8px; }
.perf { margin-left: auto; }
.table-head, .row { display: grid; grid-template-columns: 52px 110px minmax(160px, 1.2fr) minmax(160px, 1.2fr) minmax(100px, 0.7fr) minmax(160px, 1fr); gap: 8px; align-items: center; padding: 0 10px; font-size: 12px; }
.table-head { position: sticky; top: 0; background: var(--panel-bg, #fff); z-index: 2; border: 1px solid var(--panel-border, #e2e5ea); border-bottom: 0; border-radius: 8px 8px 0 0; padding: 8px 10px; font-weight: 600; color: var(--text-muted); }
.scroller { flex: 1; min-height: 140px; height: auto; border: 1px solid var(--panel-border, #e2e5ea); border-radius: 0 0 8px 8px; background: var(--panel-bg, #fff); scrollbar-width: thin; scrollbar-color: var(--control-border-strong) var(--control-bg); }
.scroller::-webkit-scrollbar { width: 10px; height: 10px; }
.scroller::-webkit-scrollbar-track { background: var(--control-bg); }
.scroller::-webkit-scrollbar-thumb { border: 2px solid var(--panel-bg); border-radius: 999px; background: var(--control-border-strong); }
.scroller::-webkit-scrollbar-thumb:hover { background: var(--text-muted); }
.rules-card::-webkit-scrollbar { width: 10px; height: 10px; }
.rules-card::-webkit-scrollbar-track { background: var(--control-bg); }
.rules-card::-webkit-scrollbar-thumb { border: 2px solid var(--panel-bg); border-radius: 999px; background: var(--control-border-strong); }
.rules-card::-webkit-scrollbar-thumb:hover { background: var(--text-muted); }
.row { height: 44px; border-bottom: 1px solid var(--panel-border, #eceef2); box-sizing: border-box; }
.row:hover { background: rgba(0,0,0,0.02); }
.name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.folder { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--text-muted); }
.reason { color: var(--text-muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.diff-old { background: #fde3df; color: #a33a2b; text-decoration: line-through; border-radius: 2px; }
.diff-new { background: #e2f3e8; color: #1f6a41; border-radius: 2px; }
.badge { display: inline-flex; padding: 2px 8px; border-radius: 999px; font-size: 11px; font-weight: 600; background: #eef1f5; color: #555; white-space: nowrap; margin-right: 4px; }
.badge.willChange { background: #e7f5ec; color: #1f6a41; }
.badge.unchanged { background: #f2f3f5; color: #666; }
.badge.conflict, .badge.problem, .badge.danger { background: #fdeceb; color: #a33a2b; }
.badge.ok { background: #e7f5ec; color: #1f6a41; }
.badge.muted-badge { background: #f2f3f5; color: #666; }
.banner { padding: 10px 12px; border-radius: 8px; font-size: 13px; margin: 8px 0; }
.banner.error { background: #fdeceb; color: #8a2f24; border: 1px solid #f2cfc9; }
.banner.info { background: #eef5ff; color: #244f8f; border: 1px solid #d6e6ff; }
.result-box, .recovery-box { border: 1px solid var(--panel-border, #d9dce2); border-radius: 10px; padding: 12px; margin: 10px 0; background: var(--panel-bg, #fafafa); }
.recovery-box { border-color: #e0b8a8; background: #fffaf8; }
:global(.dark) .recovery-box { background: #2b1f1d; border-color: #7a4a40; }
.result-head, .recovery-head, .recovery-item-main, .history-main { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
.recovery-item { padding: 10px 0; border-top: 1px solid var(--panel-border, #eadad5); }
.recovery-item:first-of-type { border-top: 0; }
.recovery-detail { margin: 4px 0; font-size: 12px; color: var(--text-muted); word-break: break-word; }
.recovery-actions { display: flex; gap: 8px; margin-top: 8px; flex-wrap: wrap; }
.failures { margin-top: 10px; }
.failure-row { display: grid; grid-template-columns: auto minmax(120px, 220px) 1fr; gap: 8px; align-items: start; padding: 6px 0; font-size: 12px; }
.failure-row.compact { grid-template-columns: minmax(120px, 220px) 1fr; }
.failure-reason { color: #a33a2b; word-break: break-word; }
.failure-path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.history-row { padding: 10px 0; border-bottom: 1px solid var(--panel-border, #e6e8ec); }
.history-head { display: flex; justify-content: space-between; gap: 10px; align-items: flex-start; margin-bottom: 8px; }
.history-path { color: var(--text-muted); font-size: 11px; }
.leftovers { margin-top: 10px; padding-top: 10px; border-top: 1px solid var(--panel-border, #eadad5); }
.leftover-row { display: flex; justify-content: space-between; gap: 10px; align-items: flex-start; padding: 8px 0; border-bottom: 1px dashed var(--panel-border, #eadad5); }
.leftover-main { min-width: 0; }
.leftover-path { display: block; font-size: 11px; word-break: break-all; white-space: pre-wrap; }
.leftover-meta { display: block; font-size: 12px; color: var(--text-muted); margin-top: 4px; }
.leftovers-title { font-weight: 600; margin: 0 0 4px; }
.leftovers-note { font-size: 12px; color: var(--text-muted); margin: 0 0 8px; }
.modal-backdrop { position: fixed; inset: 0; background: rgba(0,0,0,0.35); display: flex; align-items: center; justify-content: center; padding: 20px; z-index: 100; }
.modal { background: var(--panel-bg, #fff); color: var(--text); border-radius: 12px; padding: 20px; max-width: 560px; width: 100%; box-shadow: 0 20px 60px rgba(0,0,0,0.2); }
.modal h3 { margin: 0 0 10px; }
.confirm-list { margin: 10px 0; padding-left: 20px; }
.confirm-list li { margin: 6px 0; }
.modal-actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 16px; }
.btn { font: inherit; font-size: 12px; padding: 7px 12px; border-radius: 6px; border: 1px solid var(--panel-border, #cfd5de); background: var(--panel-bg, #fff); color: var(--text); cursor: pointer; }
.btn:disabled { opacity: 0.5; cursor: default; }
.btn.primary { background: var(--accent, #2f6feb); color: #fff; border-color: var(--accent, #2f6feb); }
.btn.danger-btn { background: #b83d2f; color: #fff; border-color: #b83d2f; }
.btn.small { padding: 4px 8px; }
.empty { flex: 1; min-height: 140px; display: grid; place-items: center; border: 1px solid var(--panel-border); border-radius: 0 0 8px 8px; background: var(--panel-bg); text-align: center; }
.empty-icon { display: flex; justify-content: center; align-items: center; gap: 10px; color: var(--text-muted); margin-bottom: 10px; }
.empty-icon span { display: grid; width: 34px; height: 40px; place-items: center; border: 1px solid var(--panel-border); border-radius: 5px; background: var(--control-bg); font-size: 16px; }
.empty-icon b { color: var(--accent); font-size: 18px; }
.empty h3 { margin: 0; font-size: 15px; }
.empty p { margin: 4px 0 0; color: var(--text-muted); font-size: 12px; }
.low { color: #a36a00; font-weight: 600; }
@media (max-width: 1100px) {
  .rename-panel { grid-template-columns: minmax(0, 1fr) 360px; }
  .rules-card { width: 360px; }
  .table-head, .row { grid-template-columns: 44px 90px minmax(120px,1fr) minmax(120px,1fr); }
  .col-folder, .col-reason { display: none; }
}
@media (max-width: 820px) {
  .rename-panel { flex: none; min-height: auto; grid-template-columns: 1fr; grid-template-rows: auto; align-items: start; }
  .folders-card, .preview-card, .rules-card { position: static; grid-column: 1; grid-row: auto; width: auto; height: auto; }
  .rules-card { max-height: none; }
  .preview-card { display: block; grid-row: auto; }
  .preview { display: block; }
  .history { overflow-y: visible; }
  .scroller { height: 330px; }
  .empty { min-height: 330px; }
  .preview-filters .search input { min-width: 0; width: 180px; }
}
</style>

