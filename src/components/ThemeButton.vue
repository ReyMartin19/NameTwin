<script setup lang="ts">
import { computed } from 'vue'
import type { ThemeChoice } from '../types'

const props = defineProps<{
  theme: ThemeChoice
}>()

const emit = defineEmits<{
  (e: 'change', value: ThemeChoice): void
}>()

const isDark = computed(() => props.theme === 'dark')
const nextTheme = computed(() => (isDark.value ? 'light' : 'dark'))
const label = computed(() => (isDark.value ? 'Dark mode' : 'Light mode'))
const action = computed(() => `Switch to ${nextTheme.value} mode`)
const description = computed(() => `${label.value} — ${action.value}`)
</script>

<template>
  <button
    type="button"
    class="theme-switch"
    :class="{ dark: isDark }"
    :title="description"
    :aria-label="description"
    :aria-pressed="isDark"
    @click="emit('change', nextTheme)"
  >
    <span class="switch-track" aria-hidden="true">
      <span class="switch-thumb">
        <svg v-if="isDark" viewBox="0 0 16 16" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
          <path d="M13.2 9.4A5.6 5.6 0 0 1 6.6 2.8a5.6 5.6 0 1 0 6.6 6.6z" />
        </svg>
        <svg v-else viewBox="0 0 16 16" width="10" height="10" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" aria-hidden="true">
          <circle cx="8" cy="8" r="3.1" />
          <path d="M8 1.4v1.5M8 13.1v1.5M1.4 8h1.5M13.1 8h1.5M3.3 3.3l1.1 1.1M11.6 11.6l1.1 1.1M12.7 3.3l-1.1 1.1M4.4 11.6l-1.1 1.1" />
        </svg>
      </span>
    </span>
  </button>
</template>

<style scoped>
.theme-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 54px;
  height: 28px;
  padding: 4px;
  border: 1px solid var(--control-border-soft);
  border-radius: 999px;
  background: var(--control-bg);
  color: var(--text-secondary);
  cursor: pointer;
  transition: background 0.12s ease, border-color 0.12s ease, color 0.12s ease;
}

.theme-switch:hover:not(:disabled) {
  border-color: var(--control-border-strong);
  background: var(--control-bg-alt);
  color: var(--text);
}

.switch-track {
  position: relative;
  display: inline-flex;
  align-items: center;
  width: 38px;
  height: 20px;
  padding: 2px;
  border-radius: 999px;
  background: rgba(148, 163, 184, 0.28);
  transition: background 0.12s ease;
}

.switch-thumb {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: var(--surface);
  color: var(--text);
  box-shadow: 0 1px 3px rgb(15 23 42 / 0.28);
  transform: translateX(0);
  transition: transform 0.12s ease, background 0.12s ease;
}

.theme-switch.dark .switch-track {
  background: rgba(96, 165, 250, 0.28);
}

.theme-switch.dark .switch-thumb {
  transform: translateX(18px);
  background: var(--accent);
  color: var(--on-accent);
}

</style>
