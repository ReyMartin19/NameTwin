<script setup lang="ts">
import { computed } from 'vue'
import type { ThemeChoice } from '../types'

const props = defineProps<{
  theme: ThemeChoice
}>()

const emit = defineEmits<{
  (e: 'change', value: ThemeChoice): void
}>()

/** Cycles rather than opening a menu, to keep the header to a single line. */
const next: Record<ThemeChoice, ThemeChoice> = {
  system: 'light',
  light: 'dark',
  dark: 'system',
}

const label = computed(() => {
  if (props.theme === 'system') return 'Theme: follow system'
  if (props.theme === 'light') return 'Theme: light'
  return 'Theme: dark'
})

const action = computed(() => {
  if (props.theme === 'system') return 'Switch to light'
  if (props.theme === 'light') return 'Switch to dark'
  return 'Follow system theme'
})

const description = computed(() => `${label.value} — ${action.value}`)
</script>

<template>
  <button
    type="button"
    class="icon-btn theme-btn"
    :title="description"
    :aria-label="description"
    @click="emit('change', next[theme])"
  >
    <svg v-if="theme === 'light'" viewBox="0 0 16 16" width="16" height="16" fill="none"
      stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true">
      <circle cx="8" cy="8" r="3.1" />
      <path d="M8 1.4v1.5M8 13.1v1.5M1.4 8h1.5M13.1 8h1.5M3.3 3.3l1.1 1.1M11.6 11.6l1.1 1.1M12.7 3.3l-1.1 1.1M4.4 11.6l-1.1 1.1" />
    </svg>
    <svg v-else-if="theme === 'dark'" viewBox="0 0 16 16" width="16" height="16" fill="none"
      stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <path d="M13.2 9.4A5.6 5.6 0 0 1 6.6 2.8a5.6 5.6 0 1 0 6.6 6.6z" />
    </svg>
    <svg v-else viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor"
      stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <rect x="1.7" y="2.6" width="12.6" height="8.6" rx="1.2" />
      <path d="M5.4 13.4h5.2" />
    </svg>
  </button>
</template>

<style scoped>
.theme-btn {
  flex: none;
  width: 36px;
  height: 36px;
  border: 1px solid var(--control-border);
  border-radius: 8px;
  background: var(--control-bg);
  color: var(--text-secondary);
}

.theme-btn:hover:not(:disabled) {
  border-color: var(--control-border-strong);
  background: var(--control-bg-alt);
  color: var(--text);
}

.theme-btn:active:not(:disabled) {
  background: var(--control-border);
}
</style>
