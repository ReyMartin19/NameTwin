<script setup lang="ts">
import { truncateMiddle } from '../lib/format'

defineProps<{
  error: string
  notice: string
  exportedPath: string
}>()

const emit = defineEmits<{
  (e: 'dismiss-error'): void
  (e: 'dismiss-notice'): void
  (e: 'clear-export'): void
  (e: 'reveal', path: string): void
}>()
</script>

<template>
  <div v-if="error || notice || exportedPath" class="banners">
    <div v-if="error" class="banner error" role="alert">
      <span class="banner-text">{{ error }}</span>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="emit('dismiss-error')">
        ×
      </button>
    </div>

    <div v-if="notice" class="banner notice" role="status">
      <span class="banner-text">{{ notice }}</span>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="emit('dismiss-notice')">
        ×
      </button>
    </div>

    <div v-if="exportedPath" class="banner success" role="status">
      <span class="banner-text">
        Saved to <span class="path" :title="exportedPath">{{ truncateMiddle(exportedPath, 80) }}</span>
      </span>
      <button type="button" class="btn small" @click="emit('reveal', exportedPath)">Open folder</button>
      <button type="button" class="banner-close" aria-label="Dismiss" @click="emit('clear-export')">
        ×
      </button>
    </div>
  </div>
</template>

<style scoped>
.banners {
  display: flex;
  flex: none;
  flex-direction: column;
  gap: 8px;
  margin: 10px 20px 0;
}

.banner {
  display: flex;
  align-items: center;
  gap: 12px;
  min-width: 0;
  padding: 8px 12px;
  border: 1px solid var(--panel-border);
  border-radius: 10px;
  background: var(--control-bg);
  color: var(--text);
  font-size: 13px;
}

.banner-text {
  flex: 1;
  min-width: 0;
}

.banner.error {
  border-color: var(--badge-low-bg);
  background: var(--badge-low-bg);
  color: var(--badge-low-fg);
}

.banner.notice {
  color: var(--text-muted);
}

.banner.success {
  border-color: var(--badge-newest-bg);
  background: var(--badge-newest-bg);
  color: var(--badge-newest-fg);
}

.banner .path {
  font-family: Consolas, 'Cascadia Mono', monospace;
  font-size: 12px;
  overflow-wrap: anywhere;
}

.banner-close {
  flex: none;
  padding: 0 4px;
  border: 0;
  background: none;
  color: inherit;
  font-size: 16px;
  line-height: 1;
  cursor: pointer;
  opacity: 0.75;
}

.banner-close:hover {
  opacity: 1;
}
</style>
