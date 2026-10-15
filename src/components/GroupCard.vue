<script setup lang="ts">
import { computed } from 'vue'
import type { Group } from '../types'
import { badgesFor } from '../lib/badge'
import { formatDate } from '../lib/format'
import FileRow from './FileRow.vue'

const props = withDefaults(
  defineProps<{
    group: Group
    busy: boolean
    /** Batch mode: mark which side each file came from. */
    showSource?: boolean
    /** Batch mode: this group's newest file came from the new batch. */
    batchNewer?: boolean
    /** Batch mode: paired only by a fuzzy match. */
    possible?: boolean
  }>(),
  { showSource: false, batchNewer: false, possible: false },
)

/** Decided once for the whole group rather than per row, and by the group's
 *  dates rather than the file's own flag, so a file sharing the top date is not
 *  badged as the newest. */
const badges = computed(() => badgesFor(props.group.files))

/** One muted line naming the newest file, so the header carries the conclusion
 *  and the rows carry the detail. */
const newestSummary = computed(() => {
  const newest = props.group.files[0]
  if (!newest) return ''
  const shared = badges.value.get(newest.path) === 'same-date'
  const when = formatDate(newest.modifiedIso)
  return shared
    ? `Newest date shared by ${props.group.files.length} files — ${newest.name} · ${when}`
    : `Newest: ${newest.name} · ${when}`
})

const emit = defineEmits<{
  (e: 'open', path: string): void
  (e: 'reveal', path: string): void
  (e: 'copied'): void
  (e: 'copy-failed'): void
}>()
</script>

<template>
  <section class="card" :aria-label="`Group ${group.displayName}`">
    <header class="head">
      <div class="head-main">
        <h3 class="title">{{ group.displayName }}</h3>
        <span class="count">{{ group.files.length }} files</span>
        <span
          v-if="possible"
          class="badge possible"
          title="Paired with a main name by a near-match, not an exact duplicate"
        >
          Possible match
        </span>
        <span
          v-if="batchNewer"
          class="badge newer"
          title="The newest file here is the new batch copy"
        >
          Newer in batch
        </span>
        <span v-if="group.lowConfidence" class="badge low" title="Only one name token was recognised">
          Low confidence
        </span>
      </div>
      <p v-if="newestSummary" class="head-summary">{{ newestSummary }}</p>
    </header>

    <FileRow
      v-for="file in group.files"
      :key="file.path"
      :file="file"
      :busy="busy"
      :show-source="showSource"
      :badge="badges.get(file.path) ?? null"
      @open="emit('open', $event)"
      @reveal="emit('reveal', $event)"
      @copied="emit('copied')"
      @copy-failed="emit('copy-failed')"
    />
  </section>
</template>

<style scoped>
.card {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  overflow: hidden;
}

.head {
  display: flex;
  flex-direction: column;
  gap: var(--sp-1);
  padding: var(--sp-3) var(--sp-4);
  background: var(--surface);
}

.head-main {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-2);
}

.title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}

.count {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.badge {
  font-size: 11px;
  font-weight: 600;
  padding: 2px 7px;
  border-radius: var(--radius-pill);
  white-space: nowrap;
}

.badge.low {
  background: var(--badge-low-bg);
  color: var(--badge-low-fg);
}

.badge.possible {
  background: var(--badge-possible-bg);
  color: var(--badge-possible-fg);
}

.badge.newer {
  background: var(--badge-newer-bg);
  color: var(--badge-newer-fg);
}

.head-summary {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
