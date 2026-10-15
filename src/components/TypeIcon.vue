<script setup lang="ts">
import type { FileKind } from '../types'

const props = defineProps<{
  kind: FileKind
  /** Shown in the tooltip and read out, so the colour is never the only cue. */
  ext?: string
}>()
</script>

<template>
  <span
    class="type-icon"
    :class="props.kind"
    :title="`${props.kind === 'excel' ? 'Excel' : 'Word'} file${props.ext ? ` (${props.ext})` : ''}`"
    aria-hidden="true"
  >
    {{ props.kind === 'excel' ? 'X' : 'W' }}
  </span>
</template>

<style scoped>
.type-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: var(--radius);
  font-size: 11px;
  font-weight: 700;
  color: #fff;
  flex: none;
}

.type-icon.excel {
  background: var(--accent-excel);
}

.type-icon.word {
  background: var(--accent-word);
}
</style>
