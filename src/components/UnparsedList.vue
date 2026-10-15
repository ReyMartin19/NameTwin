<script setup lang="ts">
import { computed, ref } from 'vue'
import { DynamicScroller, DynamicScrollerItem } from 'vue-virtual-scroller'
import type { UnparsedFile } from '../types'
import { displayPath } from '../lib/displayPath'
import { formatCount, truncateMiddle } from '../lib/format'

const props = defineProps<{
  files: UnparsedFile[]
}>()

/**
 * Collapsed by default, as requested. A scan can leave a very large number of
 * unparsed names, so the expanded list is virtualized as well; rendering them
 * as plain rows would stall the UI on big trees.
 */
const open = ref(false)

const PLAIN_RENDER_LIMIT = 200

const usePlainRendering = computed(() => props.files.length <= PLAIN_RENDER_LIMIT)
</script>

<template>
  <section class="unparsed">
    <button
      type="button"
      class="unparsed-toggle"
      :aria-expanded="open"
      @click="open = !open"
    >
      <span class="chevron" :class="{ open }" aria-hidden="true">▶</span>
      Unparsed names ({{ formatCount(files.length) }})
    </button>

    <template v-if="open">
      <ul v-if="usePlainRendering" class="unparsed-list">
        <li v-for="file in files" :key="file.path" :title="displayPath(file.folder)">
          <span class="unparsed-name">{{ file.name }}</span>
          <span class="unparsed-folder">{{ displayPath(file.folder) }}</span>
        </li>
      </ul>

      <DynamicScroller
        v-else
        class="unparsed-scroller"
        :items="files"
        :min-item-size="22"
        key-field="path"
        :buffer="300"
      >
        <template #default="{ item, active }">
          <DynamicScrollerItem
            :item="item"
            :active="active"
            :size-dependencies="[item.name, item.folder]"
          >
            <div class="unparsed-row" :title="displayPath(item.folder)">
              <span class="unparsed-name">{{ item.name }}</span>
              <span class="unparsed-folder">{{ truncateMiddle(displayPath(item.folder), 90) }}</span>
            </div>
          </DynamicScrollerItem>
        </template>
      </DynamicScroller>
    </template>
  </section>
</template>

<style scoped>
.unparsed {
  border-top: 1px solid var(--border);
  padding-top: 12px;
}

.unparsed-toggle {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  background: none;
  border: none;
  padding: 4px 0;
  font: inherit;
  font-size: 13px;
  color: var(--text);
  cursor: pointer;
}

.chevron {
  display: inline-block;
  transition: transform 0.15s ease;
  font-size: 10px;
  color: var(--text-muted);
}

.chevron.open {
  transform: rotate(90deg);
}

.unparsed-list {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  max-height: 320px;
  overflow-y: auto;
}

.unparsed-list li,
.unparsed-row {
  display: flex;
  gap: 12px;
  font-size: 12px;
  padding: 1px 0;
}

.unparsed-scroller {
  height: 320px;
  margin-top: 8px;
}

.unparsed-name {
  font-weight: 500;
  min-width: 0;
  max-width: 45%;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.unparsed-folder {
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  flex: 1;
}
</style>
