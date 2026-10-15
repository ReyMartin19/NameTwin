<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{
  /** Phase text shown next to the button while a scan runs. */
  scanning: boolean
  /** e.g. "Scanning main folder…" */
  progressText: string
  /** Files seen / folders visited, or empty. */
  progressCounts: string
  /** Label for the single primary button, e.g. "Scan" or "Check batch". */
  primaryLabel: string
  /** Whether the primary action is currently allowed. */
  canStart: boolean
  fuzzy: boolean
  noiseWordCount: number
  busy: boolean
}>()

const emit = defineEmits<{
  (e: 'add'): void
  (e: 'start'): void
  (e: 'cancel'): void
  (e: 'update:fuzzy', value: boolean): void
  (e: 'open-noise'): void
}>()

/** The fuzzy switch needs a real checkbox for keyboard and screen readers. */
const fuzzyId = computed(() => 'fuzzy-toggle')
</script>

<template>
  <section class="sources" aria-label="Sources and matching options">
    <div class="sources-top">
      <!-- Mode-specific source slots go here. -->
      <div class="slots">
        <slot />
      </div>

      <div class="primary-zone">
        <p v-if="scanning" class="progress" role="status" aria-live="polite">
          <span class="progress-bar" aria-hidden="true"><span class="progress-fill"></span></span>
          <span class="progress-text">{{ progressText }}</span>
          <span v-if="progressCounts" class="progress-counts">{{ progressCounts }}</span>
        </p>
        <button v-if="scanning" type="button" class="btn danger" @click="emit('cancel')">
          Cancel
        </button>
        <button
          v-else
          type="button"
          class="btn primary"
          :disabled="!canStart"
          @click="emit('start')"
        >
          {{ primaryLabel }}
        </button>
      </div>
    </div>

    <div class="sources-foot">
      <span class="foot-label">Matching</span>
      <label
        class="switch"
        :for="fuzzyId"
        :title="
          busy
            ? 'Fuzzy matching is unavailable while a scan is running'
            : 'Fuzzy matching also reports near-misses, such as extra words or small edits, not just exact names'
        "
      >
        <input
          :id="fuzzyId"
          type="checkbox"
          :checked="fuzzy"
          :disabled="busy"
          @change="emit('update:fuzzy', ($event.target as HTMLInputElement).checked)"
        />
        <span class="switch-track" aria-hidden="true"><span class="switch-thumb"></span></span>
        <span class="switch-label">Fuzzy matching <span class="switch-sub">(find possible matches)</span></span>
      </label>
      <button
        type="button"
        class="btn small noise"
        :disabled="busy"
        title="Words stripped from file names before comparing them"
        @click="emit('open-noise')"
      >
        Noise words
        <span class="count-badge">{{ noiseWordCount }}</span>
      </button>
    </div>
  </section>
</template>

<style scoped>
.sources {
  background: var(--panel-bg);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg);
  padding: var(--sp-3);
  display: flex;
  flex-direction: column;
  gap: var(--sp-3);
}

.sources-top {
  display: flex;
  align-items: flex-start;
  gap: var(--sp-3);
}

.slots {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  gap: var(--sp-3);
  align-items: flex-start;
}

.primary-zone {
  display: flex;
  align-items: center;
  gap: var(--sp-3);
  flex: none;
}

.progress {
  display: flex;
  align-items: center;
  gap: var(--sp-2);
  margin: 0;
  min-width: 0;
}

.progress-bar {
  display: block;
  width: 90px;
  height: 4px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  overflow: hidden;
  flex: none;
}

.progress-fill {
  display: block;
  width: 35%;
  height: 100%;
  border-radius: var(--radius-pill);
  background: var(--accent);
  animation: slide 1.1s ease-in-out infinite;
}

@keyframes slide {
  0% { transform: translateX(-100%); }
  100% { transform: translateX(320%); }
}

.progress-text {
  font-size: 12px;
  color: var(--text-muted);
  white-space: nowrap;
}

.progress-counts {
  font-size: 12px;
  color: var(--text-muted);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.sources-foot {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: var(--sp-3);
  padding-top: var(--sp-1);
}

.foot-label {
  font-size: 11px;
  font-weight: 650;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-muted);
}

.switch {
  display: inline-flex;
  align-items: center;
  gap: var(--sp-2);
  font-size: 13px;
  cursor: pointer;
}

.switch input {
  position: absolute;
  opacity: 0;
  width: 0;
  height: 0;
}

.switch-track {
  display: inline-flex;
  align-items: center;
  width: 30px;
  height: 17px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  border: 1px solid var(--border);
  transition: background 0.12s ease;
  flex: none;
}

.switch-thumb {
  width: 11px;
  height: 11px;
  border-radius: 50%;
  background: var(--text-muted);
  transition: transform 0.12s ease, background 0.12s ease;
}

.switch input:checked + .switch-track {
  background: var(--accent);
  border-color: var(--accent);
}

.switch input:checked + .switch-track .switch-thumb {
  transform: translateX(13px);
  background: #fff;
}

.switch input:focus-visible + .switch-track {
  outline: 2px solid var(--focus);
  outline-offset: 2px;
}

.switch input:disabled ~ * {
  opacity: 0.6;
}

.switch-label {
  user-select: none;
}

.switch-sub {
  color: var(--text-muted);
}

.noise {
  gap: var(--sp-1);
}

.count-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 18px;
  height: 16px;
  padding: 0 5px;
  border-radius: var(--radius-pill);
  background: var(--chip-bg);
  color: var(--text-muted);
  font-size: 11px;
  font-weight: 650;
  font-variant-numeric: tabular-nums;
}

@media (prefers-reduced-motion: reduce) {
  .progress-fill {
    animation: none;
    width: 100%;
  }

  .switch-track,
  .switch-thumb {
    transition: none;
  }
}
</style>
