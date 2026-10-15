<script setup lang="ts">
defineProps<{
  label: string
  value: string | number
  /** Optional hover explanation, e.g. what a "skipped" count means. */
  title?: string
  /** Muted styling for secondary counts. */
  muted?: boolean
}>()
</script>

<template>
  <span class="stat" :class="{ muted }" :title="title">
    <span class="stat-value">{{ value }}</span>
    <span class="stat-label">{{ label }}</span>
  </span>
</template>

<style scoped>
.stat {
  display: inline-flex;
  align-items: baseline;
  gap: var(--sp-1);
  padding: 3px var(--sp-2);
  background: var(--chip-bg);
  border: 1px solid var(--border);
  border-radius: var(--radius-pill);
  white-space: nowrap;
}

.stat-value {
  font-size: 12px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
  color: var(--text);
}

.stat-label {
  font-size: 11px;
  color: var(--text-muted);
}

.stat.muted .stat-value {
  color: var(--text-muted);
  font-weight: 600;
}
</style>
