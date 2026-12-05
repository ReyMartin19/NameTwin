<script setup lang="ts">
import { ref } from 'vue'
import StatChip from './StatChip.vue'
import { formatCount } from '../lib/format'

type TypeFilter = 'all' | 'excel' | 'word'
type SortMode = 'name' | 'size'

export interface ResultTabSpec {
  id: string
  label: string
  count: number
  total: number
  title?: string
  visible?: boolean
}

/** One stat chip, as passed in by the host view. */
interface StatChipSpec {
  label: string
  value: string | number
  title?: string
  muted?: boolean
}

const props = withDefaults(
  defineProps<{
    tabs?: ResultTabSpec[]
    activeTab?: string
    stats: StatChipSpec[]
    search: string
    typeFilter: TypeFilter
    sortMode: SortMode
    /** Batch mode only: show the "only where batch is newer" checkbox. */
    showOnlyNewerControl: boolean
    showOnlyNewer: boolean
    canExport: boolean
    exporting: boolean
    busy: boolean
    /** "showing X of Y" line when a filter is active. */
    filteredNote?: string
  }>(),
  {
    tabs: () => [],
    activeTab: '',
  },
)

const emit = defineEmits<{
  (e: 'update:search', value: string): void
  (e: 'update:typeFilter', value: TypeFilter): void
  (e: 'update:sortMode', value: SortMode): void
  (e: 'update:showOnlyNewer', value: boolean): void
  (e: 'update:activeTab', value: string): void
  (e: 'export'): void
}>()

const TYPES: { value: TypeFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'excel', label: 'Excel' },
  { value: 'word', label: 'Word' },
]

const tabButtons = ref<Array<HTMLButtonElement | null>>([])

function moveFocus(index: number) {
  const button = tabButtons.value[index]
  if (button) button.focus()
}

function onTabKeydown(event: KeyboardEvent, index: number) {
  const tabs = tabButtons.value.filter(Boolean) as HTMLButtonElement[]
  if (tabs.length === 0) return

  switch (event.key) {
    case 'ArrowRight':
    case 'ArrowDown':
      event.preventDefault()
      moveFocus((index + 1) % tabs.length)
      break
    case 'ArrowLeft':
    case 'ArrowUp':
      event.preventDefault()
      moveFocus((index - 1 + tabs.length) % tabs.length)
      break
    case 'Home':
      event.preventDefault()
      moveFocus(0)
      break
    case 'End':
      event.preventDefault()
      moveFocus(tabs.length - 1)
      break
  }
}

function tabTooltip(tab: ResultTabSpec): string | undefined {
  if (tab.total === tab.count) return undefined
  return `Filtered: ${formatCount(tab.count)} • Total: ${formatCount(tab.total)}`
}
</script>

<template>
  <div
    class="toolbar"
    :class="{ duplicates: !showOnlyNewerControl, batches: showOnlyNewerControl }"
    role="toolbar"
    aria-label="Result filters and export"
  >
    <div v-if="stats.length" class="stats-row">
      <div class="stats">
        <StatChip
          v-for="(stat, i) in stats"
          :key="i"
          :label="stat.label"
          :value="stat.value"
          :title="stat.title"
          :muted="stat.muted"
        />
        <span v-if="filteredNote" class="filtered-note">{{ filteredNote }}</span>
      </div>
    </div>

    <div class="tab-controls-row">
      <div v-if="props.tabs.length" class="tab-row" aria-live="polite">
        <div class="tablist" role="tablist" aria-label="Results sections">
          <button
            v-for="(tab, index) in props.tabs"
            :key="tab.id"
            :ref="(el) => (tabButtons[index] = el as HTMLButtonElement | null)"
            type="button"
            role="tab"
            :id="`results-tab-${tab.id}`"
            :aria-selected="activeTab === tab.id"
            :aria-controls="`results-panel-${tab.id}`"
            :tabindex="activeTab === tab.id ? 0 : -1"
            class="tab"
            :class="{ active: activeTab === tab.id }"
            :title="tabTooltip(tab)"
            @click="emit('update:activeTab', tab.id)"
            @keydown="onTabKeydown($event, index)"
          >
            <span class="tab-label">{{ tab.label }}</span>
            <span class="tab-badge">{{ formatCount(tab.count) }}</span>
          </button>
        </div>
        <span v-if="filteredNote && !stats.length" class="filtered-note">{{ filteredNote }}</span>
      </div>

      <div class="controls-row">
        <div class="controls">
          <label class="search-control">
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <circle cx="7" cy="7" r="4.3" />
              <path d="m10.2 10.2 3.2 3.2" />
            </svg>
            <input
              :value="search"
              type="search"
              class="input search"
              :placeholder="showOnlyNewerControl ? 'Search groups or file names' : 'Search names or files'"
              aria-label="Search groups"
              @input="emit('update:search', ($event.target as HTMLInputElement).value)"
            />
          </label>

          <div class="segmented" role="group" aria-label="File type filter">
            <button
              v-for="option in TYPES"
              :key="option.value"
              type="button"
              class="seg"
              :class="{ active: typeFilter === option.value }"
              :aria-pressed="typeFilter === option.value"
              @click="emit('update:typeFilter', option.value)"
            >
              {{ option.label }}
            </button>
          </div>

          <label v-if="showOnlyNewerControl" class="only-newer">
            <input
              type="checkbox"
              :checked="showOnlyNewer"
              :disabled="busy"
              @change="emit('update:showOnlyNewer', ($event.target as HTMLInputElement).checked)"
            />
            <span class="label-long">Only where batch is newer</span>
            <span class="label-short">Batch newer</span>
          </label>

          <label class="sort">
            <span class="sr-only">Sort groups by</span>
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M3 4.5h10M5 8h6M7 11.5h2" />
              <path d="m2.8 2.5 1.4 1.4-1.4 1.4M13.2 10.7l-1.4 1.4 1.4 1.4" />
            </svg>
            <select
              :value="sortMode"
              @change="emit('update:sortMode', ($event.target as HTMLSelectElement).value as SortMode)"
            >
              <option value="name">{{ showOnlyNewerControl ? 'Sort by name' : 'Name' }}</option>
              <option value="size">{{ showOnlyNewerControl ? 'Sort by group size' : 'Group size' }}</option>
            </select>
          </label>

          <button
            type="button"
            class="btn secondary export"
            :disabled="!canExport || exporting"
            :title="canExport ? 'Export the full result to CSV' : 'Nothing to export yet'"
            @click="emit('export')"
          >
            <svg viewBox="0 0 16 16" aria-hidden="true">
              <path d="M8 2.5v7m0 0 2.5-2.5M8 9.5 5.5 7M3 11v2h10v-2" />
            </svg>
            {{ exporting ? 'Exporting…' : 'Export to CSV' }}
          </button>
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.toolbar {
  display: flex;
  flex-direction: column;
  gap: var(--sp-2);
}

.duplicates,
.batches {
  gap: 8px;
}

.duplicates .tab-controls-row,
.batches .tab-controls-row {
  flex-direction: column;
  align-items: stretch;
  gap: 0;
}

.duplicates .tab-row,
.duplicates .controls-row,
.duplicates .controls,
.batches .tab-row,
.batches .controls-row,
.batches .controls {
  width: 100%;
}

.duplicates .tab-row,
.batches .tab-row {
  flex: none;
  justify-content: space-between;
}

.duplicates .controls-row,
.batches .controls-row {
  justify-content: stretch;
  padding-top: 6px;
}

.duplicates .controls,
.batches .controls {
  justify-content: flex-start;
  flex-wrap: nowrap;
  gap: 8px;
}

.stats-row {
  display: flex;
  align-items: center;
  justify-content: flex-start;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-3);
}

.tab-controls-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-3);
}

.tab-row {
  display: flex;
  align-items: center;
  min-width: 0;
  flex: 1 1 auto;
}

.controls-row {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-3);
  flex: 0 1 auto;
}

.tablist {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-3);
  min-width: 0;
}

.tab {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-1);
  min-height: var(--control-h);
  padding: 5px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  background: var(--surface);
  color: var(--text-muted);
  font: inherit;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
  transition: border-color 0.12s ease, background 0.12s ease, color 0.12s ease,
    box-shadow 0.12s ease;
}

.batches .tab,
.duplicates .tab {
  min-height: 34px;
  padding: 5px 0;
  border: 0;
  border-bottom: 2px solid transparent;
  border-radius: 0;
  background: transparent;
}

.tab:hover:not(.active) {
  border-color: var(--control-border-strong);
  color: var(--text);
}

.tab.active {
  background: var(--mode-active-bg);
  border-color: var(--accent);
  color: var(--mode-active-fg);
  box-shadow: inset 0 0 0 1px rgb(47 111 235 / 0.08);
}

.duplicates .tab.active,
.batches .tab.active {
  border-color: transparent;
  border-bottom-color: var(--accent);
  background: transparent;
  color: var(--mode-active-fg);
  box-shadow: none;
}

.tab-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 18px;
  padding: 0 6px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  color: inherit;
  font-size: 10px;
  font-weight: 700;
  line-height: 1;
}

.duplicates .tab-badge,
.batches .tab-badge {
  min-width: 20px;
  height: 17px;
  padding: 0 5px;
  border-radius: 5px;
  background: var(--chip-bg);
}

.tab.active .tab-badge {
  background: rgba(255, 255, 255, 0.2);
}

.duplicates .tab.active .tab-badge,
.batches .tab.active .tab-badge {
  background: var(--mode-active-bg);
}

.tab:focus-visible,
.seg:focus-visible,
.search:focus-visible,
select:focus-visible,
.export:focus-visible {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.stats {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-2);
  min-width: 0;
}

.filtered-note {
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
}

.controls {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: var(--sp-2);
  min-width: 0;
}

.search-control {
  position: relative;
  display: inline-flex;
  align-items: center;
  flex: none;
}

.search-control svg {
  position: absolute;
  left: 10px;
  z-index: 1;
  width: 14px;
  height: 14px;
  fill: none;
  stroke: var(--text-muted);
  stroke-width: 1.5;
  stroke-linecap: round;
  pointer-events: none;
}

.search {
  width: 200px;
  max-width: 100%;
}

.duplicates .search-control,
.batches .search-control {
  flex: 1 1 300px;
  min-width: 140px;
}

.duplicates .search,
.batches .search {
  width: 100%;
  padding-left: 32px;
}

.segmented {
  display: inline-flex;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  overflow: hidden;
  flex: none;
}

.seg {
  height: var(--control-h);
  padding: 0 var(--sp-2);
  border: none;
  border-radius: 0;
  background: var(--surface);
  color: var(--text-muted);
  font: inherit;
  font-size: 12px;
  cursor: pointer;
}

.seg + .seg {
  border-left: 1px solid var(--border);
}

.seg.active {
  background: var(--accent);
  color: var(--on-accent);
}

.only-newer {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-1);
  font-size: 12px;
  color: var(--text);
  cursor: pointer;
  white-space: nowrap;
}

.label-short {
  display: none;
}

.sort select {
  cursor: pointer;
}

.duplicates .sort,
.batches .sort {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: var(--control-h);
  padding: 0 8px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  color: var(--text-muted);
}

.duplicates .sort svg,
.batches .sort svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.3;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.duplicates .sort select,
.batches .sort select {
  height: 100%;
  padding: 0 2px;
  border: 0;
  background: transparent;
  font-size: 12px;
}

.export {
  flex: none;
}

.duplicates .export,
.batches .export {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  height: var(--control-h);
  padding: 0 10px;
  font-size: 12px;
}

.duplicates .export svg,
.batches .export svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.4;
  stroke-linecap: round;
  stroke-linejoin: round;
}

@media (max-width: 860px) {
  .stats-row {
    gap: var(--sp-2);
  }

  .stats {
    display: contents;
  }

  .duplicates .controls,
  .batches .controls {
    flex-wrap: wrap;
  }

  .duplicates .search-control,
  .batches .search-control {
    flex: 1 1 100%;
  }

  .search {
    width: 140px;
  }

  .duplicates .search,
  .batches .search {
    width: 100%;
  }

  .label-long {
    display: none;
  }

  .label-short {
    display: inline;
  }

  :deep(.stat) {
    padding: 0 6px;
    font-size: 11px;
  }
}

@media (max-width: 700px) {
  .stats-row,
  .controls-row {
    width: 100%;
  }

  .tab-row {
    flex-basis: 100%;
    margin-inline: -4px;
  }

  .tablist {
    flex-wrap: nowrap;
    overflow-x: auto;
    scrollbar-width: thin;
    scrollbar-gutter: stable;
    padding: 0 4px 2px;
    margin: 0 -4px;
    scroll-padding-inline: 4px;
  }

  .tab {
    flex: 0 0 auto;
  }

  .duplicates .controls,
  .batches .controls {
    flex-wrap: wrap;
  }

  .duplicates .search-control,
  .batches .search-control {
    flex-basis: 100%;
  }
}
</style>
