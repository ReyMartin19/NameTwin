<script setup lang="ts">
import StatChip from './StatChip.vue'

type TypeFilter = 'all' | 'excel' | 'word'
type SortMode = 'name' | 'size'

/** One stat chip, as passed in by the host view. */
interface StatChipSpec {
  label: string
  value: string | number
  title?: string
  muted?: boolean
}

defineProps<{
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
}>()

const emit = defineEmits<{
  (e: 'update:search', value: string): void
  (e: 'update:typeFilter', value: TypeFilter): void
  (e: 'update:sortMode', value: SortMode): void
  (e: 'update:showOnlyNewer', value: boolean): void
  (e: 'export'): void
}>()

const TYPES: { value: TypeFilter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'excel', label: 'Excel' },
  { value: 'word', label: 'Word' },
]
</script>

<template>
  <div class="toolbar" role="toolbar" aria-label="Result filters and export">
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

    <div class="controls">
      <input
        :value="search"
        type="search"
        class="input search"
        placeholder="Search groups or file names"
        aria-label="Search groups"
        @input="emit('update:search', ($event.target as HTMLInputElement).value)"
      />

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
        <select
          :value="sortMode"
          @change="emit('update:sortMode', ($event.target as HTMLSelectElement).value as SortMode)"
        >
          <option value="name">Sort by name</option>
          <option value="size">Sort by group size</option>
        </select>
      </label>

      <button
        type="button"
        class="btn secondary export"
        :disabled="!canExport || exporting"
        :title="canExport ? 'Export the full result to CSV' : 'Nothing to export yet'"
        @click="emit('export')"
      >
        {{ exporting ? 'Exporting…' : 'Export to CSV' }}
      </button>
    </div>
  </div>
</template>

<style scoped>
.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--sp-2) var(--sp-3);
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
  flex-wrap: wrap;
  gap: var(--sp-2);
  min-width: 0;
}

.search {
  width: 200px;
  max-width: 100%;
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

.export {
  flex: none;
}

/* Narrow windows: let the chips and the controls share wrapping lines instead
   of claiming one line each, so the toolbar stays two lines tall. */
@media (max-width: 860px) {
  .toolbar {
    gap: var(--sp-2);
  }

  .stats,
  .controls {
    display: contents;
  }

  .search {
    width: 140px;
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
</style>
