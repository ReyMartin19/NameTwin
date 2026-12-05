<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { DynamicScroller, DynamicScrollerItem } from 'vue-virtual-scroller'
import type { Group } from '../types'
import GroupCard from './GroupCard.vue'
import { formatCount } from '../lib/format'

/** A section heading, or a group. One flat list so a single scroller covers
 *  both the exact and possible sections. */
type ListItem =
  | { kind: 'header'; id: string; title: string; count: number; hint?: string }
  | { kind: 'group'; id: string; group: Group; section: 'exact' | 'possible' }

const props = withDefaults(
  defineProps<{
    exactGroups: Group[]
    possibleGroups: Group[]
    busy: boolean
    section?: 'exact' | 'possible' | 'all'
    scrollTop?: number
  }>(),
  {
    section: 'all',
    scrollTop: 0,
  },
)

const emit = defineEmits<{
  (e: 'update:scrollTop', value: number): void
  (e: 'open', path: string): void
  (e: 'reveal', path: string): void
  (e: 'copied'): void
  (e: 'copy-failed'): void
}>()

/**
 * Below this many groups the list is rendered as plain cards. The scroller
 * works at any size, but skipping it keeps small results dead simple and free
 * of scrollbar and measurement quirks.
 */
const PLAIN_RENDER_LIMIT = 300

const items = computed<ListItem[]>(() => {
  const rows: ListItem[] = []

if (props.section === 'all' || props.section === 'exact') {
  if (props.exactGroups.length > 0) {
    rows.push({
      kind: 'header',
      id: 'header-exact',
      title: 'Duplicate groups',
      count: props.exactGroups.length,
      hint: 'Names that appear more than once after cleaning.',
    })
    for (const group of props.exactGroups) {
      rows.push({ kind: 'group', id: `exact-${group.key}`, group, section: 'exact' })
    }
  }
}

if (props.section === 'all' || props.section === 'possible') {
  if (props.possibleGroups.length > 0) {
    rows.push({
      kind: 'header',
      id: 'header-possible',
      title: 'Possible matches',
      count: props.possibleGroups.length,
      hint: 'Similar names that are not exact duplicates. Fuzzy clustering compares each name against the first name in its group, so chains of near-matches are not merged together.',
    })
    for (const group of props.possibleGroups) {
      rows.push({ kind: 'group', id: `possible-${group.key}`, group, section: 'possible' })
    }
  }
}

return rows
})

const usePlainRendering = computed(() => items.value.length <= PLAIN_RENDER_LIMIT)

/** Cards are variable height (a card is as tall as its file list), so the
 *  scroller needs a starting estimate and then measures each one. */
const minItemSize = computed(() => (props.exactGroups.length ? 132 : 108))

/** Only the method we call is typed; `DynamicScroller` is generic, so
 *  `InstanceType` cannot be used here. */
const scroller = ref<{ scrollToItem: (index: number) => void } | null>(null)

/** When the result set changes, start from the top rather than keeping a
 *  scroll offset that may no longer exist. */
const listWidth = ref(0)
let widthObserver: ResizeObserver | null = null
const listElement = ref<HTMLElement | null>(null)

onMounted(() => {
  const element = listElement.value
  if (!element) return
  widthObserver = new ResizeObserver((entries) => {
    const entry = entries[0]
    if (entry) listWidth.value = Math.round(entry.contentRect.width)
  })
  widthObserver.observe(element)
})

onBeforeUnmount(() => {
  widthObserver?.disconnect()
  widthObserver = null
})

function syncScrollPosition() {
  if (!scroller.value) return
  const target = (scroller.value as { $el?: { scrollTop?: number } } | null)?.$el
  if (target && typeof props.scrollTop === 'number') {
    target.scrollTop = props.scrollTop
  }
}

watch(
  () => [props.exactGroups, props.possibleGroups],
  async () => {
    await nextTick()
    syncScrollPosition()
    if (props.scrollTop === 0) scroller.value?.scrollToItem(0)
  },
)

watch(
  () => props.scrollTop,
  async () => {
    await nextTick()
    syncScrollPosition()
  },
)
</script>

<template>
  <div class="group-list" ref="listElement">
    <!-- Small result sets: plain stacked cards, no scroller. -->
    <div v-if="usePlainRendering" class="stack">
      <template v-for="item in items" :key="item.id">
        <div v-if="item.kind === 'header'" class="section">
          <div class="section-heading">
            <h2 class="section-title">{{ item.title }}</h2>
            <span v-if="item.title !== 'Duplicate groups'" class="section-count">{{ formatCount(item.count) }}</span>
          </div>
          <p v-if="item.hint" class="section-hint">{{ item.hint }}</p>
        </div>
        <GroupCard
          v-else
          :group="item.group"
          :busy="busy"
          @open="emit('open', $event)"
          @reveal="emit('reveal', $event)"
          @copied="emit('copied')"
          @copy-failed="emit('copy-failed')"
        />
      </template>
    </div>

    <!-- Large result sets: one variable-height virtual list. -->
    <DynamicScroller
      v-else
      ref="scroller"
      class="scroller"
      :items="items"
      :min-item-size="minItemSize"
      key-field="id"
      :buffer="600"
      @scroll="emit('update:scrollTop', ($event.target as HTMLElement).scrollTop)"
    >
      <template #default="{ item, active }">
        <DynamicScrollerItem
          :item="item"
          :active="active"
          :size-dependencies="[item.kind === 'group' ? item.group.files.length : 0, item.kind, listWidth]"
        >
          <div :class="{ 'card-wrap': item.kind === 'group' }">
            <div v-if="item.kind === 'header'" class="section">
              <div class="section-heading">
                <h2 class="section-title">{{ item.title }}</h2>
                <span v-if="item.title !== 'Duplicate groups'" class="section-count">{{ formatCount(item.count) }}</span>
              </div>
              <p v-if="item.hint" class="section-hint">{{ item.hint }}</p>
            </div>
            <GroupCard
              v-else
              :group="item.group"
              :busy="busy"
              @open="emit('open', $event)"
              @reveal="emit('reveal', $event)"
              @copied="emit('copied')"
              @copy-failed="emit('copy-failed')"
            />
          </div>
        </DynamicScrollerItem>
      </template>
    </DynamicScroller>
  </div>
</template>

<style scoped>
.group-list {
  min-height: 0;
  height: 100%;
}

.stack {
  display: flex;
  flex-direction: column;
  gap: 12px;
  /* The plain path has no virtual scroller to give it a scrollbar, so it has to
     be the scroll container itself. Without this the stack lays out at its full
     natural height, .group-list is squeezed to the space left over, and the
     overflow is clipped by .app's `overflow: hidden` with nothing to scroll to
     reach the last cards. */
  height: 100%;
  min-height: 0;
  overflow-y: auto;
}

/* Flex items shrink by default. Left alone, that squeezes every card to fit the
   scroll box instead of letting the stack overflow and scroll, which hides the
   file rows inside each card. Cards and headings keep their natural height. */
.stack > * {
  flex: none;
}

.scroller {
  height: 100%;
}

.card-wrap {
  padding-bottom: 12px;
}

.section {
  padding: 2px 0 8px;
}

.section-heading {
  display: flex;
  align-items: baseline;
  gap: 8px;
}

/* Headings and descriptions wrap freely at any window width: no fixed height,
   no single line, no ellipsis and nothing hidden. They must stay unconstrained
   so the text is fully readable rather than truncated. */
.section-title {
  margin: 0;
  font-size: 14px;
  font-weight: 650;
  color: var(--text);
  height: auto;
  white-space: normal;
  overflow: visible;
}

.section-count {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
}

.section-hint {
  margin: 0;
  font-size: 11px;
  color: var(--text-muted);
  max-width: 70ch;
  height: auto;
  white-space: normal;
  overflow: visible;
}
</style>
