<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue'
import type { FileEntry } from '../types'
import type { FileBadge } from '../lib/badge'
import { copyText } from '../lib/clipboard'
import { displayPath } from '../lib/displayPath'
import { formatDate, formatRelative, formatSize, truncateMiddle } from '../lib/format'
import TypeIcon from './TypeIcon.vue'

const props = withDefaults(
  defineProps<{
    file: FileEntry
    busy: boolean
    /** Batch mode: mark which side each file came from with a left edge.
     *  Off in the duplicate finder, where every file is on the same footing. */
    showSource?: boolean
    /** Decided by the group, not the file: a row only claims to be the newest
     *  when it holds the top date on its own. */
    badge?: FileBadge
  }>(),
  { showSource: false, badge: null },
)

const emit = defineEmits<{
  (e: 'open', path: string): void
  (e: 'reveal', path: string): void
  (e: 'copied'): void
  (e: 'copy-failed'): void
}>()

const isBatch = computed(() => props.file.source === 'batch')

/** Only ever shown for display. Open file, Show in folder and the CSV all use
 *  the path the filesystem reported. */
const folderHint = computed(() => truncateMiddle(displayPath(props.file.folder), 64))

const relativeHint = computed(() => formatRelative(props.file.modifiedIso))
const kindLabel = computed(() => (props.file.kind === 'excel' ? 'Excel' : 'Word'))
const sourceLabel = computed(() => (props.file.source === 'batch' ? 'Batch' : 'Main'))

const badgeLabel = computed(() => (props.badge === 'same-date' ? 'Same date' : 'Newest'))
const badgeTitle = computed(() =>
  props.badge === 'same-date'
    ? 'Shares the newest date in this group, so no file here is the newest'
    : 'Strictly the newest file in this group',
)

const justCopied = ref(false)
let resetTimer: number | undefined

async function onCopyPath() {
  // Copy the normalised path so it pastes cleanly into Explorer. Open file,
  // Show in folder and the CSV keep the raw path the filesystem reported.
  if (await copyText(displayPath(props.file.path))) {
    justCopied.value = true
    emit('copied')
    window.clearTimeout(resetTimer)
    resetTimer = window.setTimeout(() => {
      justCopied.value = false
    }, 1500)
  } else {
    emit('copy-failed')
  }
}

onBeforeUnmount(() => window.clearTimeout(resetTimer))
</script>

<template>
  <div
    class="row"
    :class="{
      'with-source': showSource,
      'duplicate-row': !showSource,
      'newest-row': badge === 'newest',
      'batch-edge': showSource && isBatch,
    }"
  >
    <TypeIcon class="icon-cell" :kind="file.kind" :ext="file.ext" />

    <div class="name-cell">
      <span class="name" :title="file.name">{{ file.name }}</span>
      <span class="file-meta">
        <span class="file-kind">{{ kindLabel }}</span>
        <span
          v-if="showSource"
          class="source-label"
          :class="file.source === 'batch' ? 'batch' : 'main'"
        >
          {{ sourceLabel }}
        </span>
      </span>
    </div>

    <div class="folder-cell" :title="displayPath(file.folder)">
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d="M1.8 4.5a1 1 0 0 1 1-1h3.1l1.5 1.7h5.8a1 1 0 0 1 1 1v5.3a1 1 0 0 1-1 1H2.8a1 1 0 0 1-1-1z" />
      </svg>
      <span>{{ folderHint }}</span>
    </div>

    <div class="date-cell">
      <span class="date">{{ formatDate(file.modifiedIso) }}</span>
      <span v-if="relativeHint" class="relative">{{ relativeHint }}</span>
    </div>

    <span class="size">{{ formatSize(file.sizeBytes) }}</span>

    <!-- Badges sit right beside the date and size, not floating on their own,
         and the slot is always present so every row lines up. -->
    <span class="badge-slot">
      <span v-if="badge" class="badge" :class="badge" :title="badgeTitle">
        {{ badgeLabel }}
      </span>
    </span>

    <div class="actions">
      <button
        type="button"
        class="btn small open"
        :disabled="busy"
        aria-label="Open file"
        title="Open file"
        @click="emit('open', file.path)"
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path d="M9 2.5h4.5V7M13.2 2.8 7.5 8.5" />
          <path d="M11.5 8.5v4a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h4" />
        </svg>
      </button>
      <button
        type="button"
        class="icon-btn"
        :disabled="busy"
        title="Show in folder"
        aria-label="Show in folder"
        @click="emit('reveal', file.path)"
      >
        <svg viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor"
          stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M1.8 4.2a1 1 0 0 1 1-1h3.1l1.4 1.6h6a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H2.8a1 1 0 0 1-1-1z" />
        </svg>
      </button>
      <button
        type="button"
        class="icon-btn"
        :class="{ done: justCopied }"
        :disabled="busy"
        :title="justCopied ? 'Copied' : 'Copy path'"
        :aria-label="justCopied ? 'Copied' : 'Copy path'"
        @click="onCopyPath"
      >
        <svg v-if="!justCopied" viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor"
          stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <rect x="5.4" y="5.4" width="8.2" height="8.2" rx="1.2" />
          <path d="M10.6 5.4V3.6a1.2 1.2 0 0 0-1.2-1.2H3.6a1.2 1.2 0 0 0-1.2 1.2v5.8a1.2 1.2 0 0 0 1.2 1.2h1.8" />
        </svg>
        <svg v-else viewBox="0 0 16 16" width="15" height="15" fill="none" stroke="currentColor"
          stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M3 8.4 6.3 11.7 13 5" />
        </svg>
      </button>
    </div>
  </div>
</template>

<style scoped>
/* One grid for every row, in every card, so the columns line up across the
   whole list. Source is shown as a left edge rather than a column. */
.row {
  display: grid;
  grid-template-columns: 22px minmax(0, 1fr) 128px 68px 84px auto;
  align-items: center;
  gap: var(--sp-3);
  padding: var(--sp-2) var(--sp-4);
  border-top: 1px solid var(--border-subtle);
  border-left: 3px solid transparent;
}

.row.duplicate-row,
.row.with-source {
  grid-template-columns: 22px minmax(150px, 1.45fr) minmax(110px, 1fr) 168px 54px 70px auto;
  gap: 8px;
  padding: 6px 12px;
}

.row.duplicate-row {
  border-left: 0;
}

.row.with-source.batch-edge {
  border-left-color: var(--edge-batch);
}

.row.with-source:not(.batch-edge) {
  border-left-color: var(--edge-main);
}

/* The newest row gets a faint wash as well as its badge, so it reads at a
   glance without depending on the badge alone. */
.row.newest-row {
  background: var(--row-newest-bg);
}

.row:hover {
  background: var(--surface-hover);
}

.icon-cell {
  align-self: start;
  margin-top: 1px;
}

.name-cell {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.name {
  font-weight: 500;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-meta {
  display: flex;
  align-items: center;
  gap: 6px;
}

.source-label {
  padding: 1px 5px;
  border-radius: 4px;
  font-size: 9px;
  line-height: 1.4;
}

.source-label.main {
  background: var(--source-main-bg);
  color: var(--source-main-fg);
}

.source-label.batch {
  background: var(--source-batch-bg);
  color: var(--source-batch-fg);
}

.file-kind {
  color: var(--text-muted);
  font-size: 10px;
  line-height: 1.25;
}

.folder-cell {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  color: var(--text-muted);
  font-size: 11px;
}

.folder-cell svg {
  width: 13px;
  height: 13px;
  flex: none;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.3;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.folder-cell span {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.date-cell {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.date {
  font-size: 12px;
  color: var(--text);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.relative {
  font-size: 11px;
  color: var(--text-muted);
  white-space: nowrap;
}

.size {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
  text-align: right;
  white-space: nowrap;
}

.badge-slot {
  display: flex;
  align-items: center;
}

.badge {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: var(--radius-pill);
  white-space: nowrap;
}

.badge.newest {
  background: var(--badge-newest-bg);
  color: var(--badge-newest-fg);
}

/* Neutral: the file shares the group's top date, so it is not the newest. */
.badge.same-date {
  background: var(--badge-same-bg);
  color: var(--badge-same-fg);
}

.actions {
  display: flex;
  align-items: center;
  gap: var(--sp-1);
  justify-content: flex-end;
}

.row .name {
  font-size: 11px;
  font-weight: 550;
}

.row .date {
  font-size: 11px;
}

.row .relative,
.row .size,
.row .badge {
  font-size: 10px;
}

.row .open {
  width: 28px;
  height: 28px;
  padding: 0;
  border-radius: 6px;
}

.row .open svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.3;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.row .icon-btn {
  width: 28px;
  height: 28px;
  border-radius: 6px;
}

@media (max-width: 1050px) {
  .row.duplicate-row,
  .row.with-source {
    grid-template-columns: 22px minmax(120px, 1.4fr) minmax(90px, 1fr) 150px 48px 66px auto;
    gap: 6px;
    padding-right: 8px;
    padding-left: 8px;
  }
}

@media (max-width: 800px) {
  .row.duplicate-row,
  .row.with-source {
    grid-template-columns: 22px minmax(120px, 1fr) 150px 48px 66px auto;
  }

  .row .folder-cell {
    display: none;
  }
}
</style>
