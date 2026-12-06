<script setup lang="ts">
import { computed } from 'vue'
import { lastSegment } from '../lib/format'
import type { AppMode } from '../types'

const props = withDefaults(
  defineProps<{
    mode: AppMode
    /** Directories scanned in duplicate mode. */
    folders?: string[]
    /** The cleaned folder the batch check compares against. */
    mainFolder?: string | null
    /** New batch folders in batch mode. */
    batchFolders?: string[]
    /** Phase text shown while a scan runs. */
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
  }>(),
  {
    folders: () => [],
    mainFolder: null,
    batchFolders: () => [],
  },
)

const emit = defineEmits<{
  (e: 'add-folder'): void
  (e: 'remove-folder', path: string): void
  (e: 'add-batch'): void
  (e: 'remove-batch', path: string): void
  (e: 'choose-main'): void
  (e: 'start'): void
  (e: 'cancel'): void
  (e: 'update:fuzzy', value: boolean): void
  (e: 'open-noise'): void
}>()

const isBatch = computed(() => props.mode === 'batch')

/** The ready line under the primary action, phrased for the active mode. */
const readyText = computed(() => {
  if (isBatch.value) {
    const count = props.batchFolders.length
    return `Ready · main + ${count} ${count === 1 ? 'batch folder' : 'batch folders'}`
  }
  const count = props.folders.length
  return `Ready · ${count} ${count === 1 ? 'folder' : 'folders'} chosen`
})

/** Folder count shown as a compact icon + number beside the primary action. */
const readyCount = computed(() =>
  isBatch.value ? props.batchFolders.length + (props.mainFolder ? 1 : 0) : props.folders.length,
)

/** What is still missing when the primary action is disabled. */
const missingHint = computed(() => {
  if (isBatch.value) {
    if (!props.mainFolder) return 'Choose a main folder to start'
    if (props.batchFolders.length === 0) return 'Add a batch folder to start'
    return 'Ready'
  }
  if (props.folders.length === 0) return 'Add a folder to start'
  return 'Ready'
})

const fuzzyHint = computed(() =>
  props.busy
    ? 'Fuzzy matching is unavailable while a scan is running'
    : 'Fuzzy matching also reports near-misses, such as extra words or small edits, not just exact names',
)
</script>

<template>
  <section
    class="sources"
    :class="{ duplicates: !isBatch, 'batch-source': isBatch }"
    aria-label="Sources and matching options"
  >
    <div class="sources-left">
      <div v-if="!isBatch" class="sources-area">
        <div class="duplicate-source-heading">
          <div class="duplicate-source-label">
            <span>FOLDERS TO SCAN</span>
          </div>
        </div>
        <div class="source-row">
          <button type="button" class="source-btn" :disabled="busy" @click="emit('add-folder')">
            + Add folder
          </button>
          <span v-for="folder in folders" :key="folder" class="chip" :title="folder">
            <span class="chip-name">{{ lastSegment(folder) }}</span>
            <button
              type="button"
              class="chip-remove"
              :aria-label="`Remove ${lastSegment(folder)}`"
              :disabled="busy"
              @click="emit('remove-folder', folder)"
            >
              <svg
                viewBox="0 0 12 12"
                width="12"
                height="12"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                aria-hidden="true"
              >
                <path d="M3 3l6 6M9 3l-6 6" />
              </svg>
            </button>
          </span>
        </div>
      </div>

      <div v-else class="batch-sources">
        <div class="batch-col">
          <span class="section-label">Main folder</span>
          <div class="source-row">
            <button
              type="button"
              class="source-btn"
              :disabled="busy"
              @click="emit('choose-main')"
            >
              {{ mainFolder ? 'Change' : 'Choose' }}
            </button>
            <span v-if="mainFolder" class="chip no-remove" :title="mainFolder">
              <span class="chip-name">{{ lastSegment(mainFolder) }}</span>
            </span>
            <span v-else class="main-empty">No main folder</span>
          </div>
        </div>

        <div class="batch-divider" aria-hidden="true"></div>

        <div class="batch-col">
          <span class="section-label">New batch</span>
          <div class="source-row">
            <button type="button" class="source-btn" :disabled="busy" @click="emit('add-batch')">
              + Add
            </button>
            <span v-for="folder in batchFolders" :key="folder" class="chip" :title="folder">
              <span class="chip-name">{{ lastSegment(folder) }}</span>
              <button
                type="button"
                class="chip-remove"
                :aria-label="`Remove ${lastSegment(folder)}`"
                :disabled="busy"
                @click="emit('remove-batch', folder)"
              >
                <svg
                  viewBox="0 0 12 12"
                  width="12"
                  height="12"
                  fill="none"
                  stroke="currentColor"
                  stroke-width="1.5"
                  stroke-linecap="round"
                  aria-hidden="true"
                >
                  <path d="M3 3l6 6M9 3l-6 6" />
                </svg>
              </button>
            </span>
          </div>
        </div>
      </div>

      <div class="matching-strip">
        <span class="fuzzy-control">
          <span id="fuzzy-label" class="fuzzy-label">Fuzzy</span>
          <button
            type="button"
            class="switch"
            role="switch"
            :aria-checked="fuzzy"
            aria-labelledby="fuzzy-label"
            :disabled="busy"
            @click="emit('update:fuzzy', !fuzzy)"
          >
            <span class="switch-track" aria-hidden="true"><span class="switch-thumb"></span></span>
          </button>
          <span class="fuzzy-info">
            <button
              type="button"
              class="info-btn"
              aria-label="About fuzzy matching"
              aria-describedby="fuzzy-help"
            >
              ?
            </button>
            <span id="fuzzy-help" class="info-pop" role="tooltip">{{ fuzzyHint }}</span>
          </span>
        </span>
        <span class="matching-divider" aria-hidden="true"></span>
        <button
          type="button"
          class="source-btn noise-btn"
          :disabled="busy"
          title="Words stripped from file names before comparing them"
          @click="emit('open-noise')"
        >
          <svg class="noise-icon" viewBox="0 0 16 16" aria-hidden="true">
            <path d="M2 3h12l-4.7 5.2v4.3l-2.6 1V8.2z" />
          </svg>
          Noise words
          <span class="count-badge">{{ noiseWordCount }}</span>
        </button>
        <span class="spacer" aria-hidden="true"></span>

        <div class="primary-zone">
          <p v-if="scanning" class="status running" role="status" aria-live="polite">
            <span class="status-phase">{{ progressText }}</span>
            <span v-if="progressCounts" class="status-counts">{{ progressCounts }}</span>
          </p>
          <p v-else-if="canStart && isBatch" class="status ready" :title="readyText" role="status" aria-live="polite">
            <span class="status-folder" aria-hidden="true">
              <svg
                viewBox="0 0 16 16"
                width="14"
                height="14"
                fill="none"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linejoin="round"
              >
                <path d="M2 4.6A1.6 1.6 0 0 1 3.6 3h2.9l1.6 1.9h4.3A1.6 1.6 0 0 1 14 6.5v5.9A1.6 1.6 0 0 1 12.4 14H3.6A1.6 1.6 0 0 1 2 12.4z" />
              </svg>
            </span>
            <span class="ready-count" aria-hidden="true">{{ readyCount }}</span>
            <span class="sr-only">{{ readyText }}</span>
          </p>
          <p v-else-if="!canStart" class="status hint" role="status" aria-live="polite">
            {{ missingHint }}
          </p>

          <button
            v-if="scanning"
            type="button"
            class="primary-action cancel"
            @click="emit('cancel')"
          >
            Cancel
          </button>
          <button
            v-else
            type="button"
            class="primary-action"
            :disabled="!canStart"
            @click="emit('start')"
          >
            <svg v-if="!isBatch" viewBox="0 0 16 16" aria-hidden="true">
              <path d="M2.5 5.2V2.8h2.4M11.1 2.8h2.4v2.4M13.5 10.8v2.4h-2.4M4.9 13.2H2.5v-2.4" />
              <path d="M5.2 8h5.6" />
            </svg>
            {{ primaryLabel }}
          </button>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.sources {
  display: flex;
  flex-direction: column;
  align-items: stretch;
  gap: 8px;
  flex: none;
  min-width: 0;
  margin: 8px 20px 0;
  padding: 10px 16px;
  background: var(--panel-bg);
  border: 1px solid var(--panel-border);
  border-radius: 14px;
}

/* Keep the source panels content-sized on wide layouts. */
@media (min-width: 1024px) {
  .sources {
   min-height: 0;
  }

  .sources-left {
   justify-content: flex-start;
  }

  .sources.duplicates {
   min-height: 0;
  }
}

.sources-left {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}

/* Keep both modes aligned while preserving their mode-specific source layouts. */
.sources.duplicates {
  margin: 16px 0 0;
  padding: 0;
  gap: 0;
}

.sources.batch-source {
  margin: 16px 0 0;
  padding: 0;
  gap: 0;
}

.sources.duplicates .sources-left {
  flex: none;
  gap: 0;
  padding: 8px 14px 9px;
}

.sources.batch-source .sources-left {
  flex: none;
  gap: 0;
  padding: 8px 14px 9px;
}

.sources.duplicates .matching-strip {
  gap: 10px;
  min-height: 52px;
  padding: 8px 0;
}

.sources.batch-source .matching-strip {
  gap: 10px;
  min-height: 52px;
  padding: 8px 0;
}

.sources.duplicates .primary-zone {
  width: auto;
  gap: 10px;
}

.sources.duplicates .primary-action {
  width: 140px;
  height: 38px;
  border-radius: 8px;
  font-size: 13px;
  font-weight: 600;
}

.sources.duplicates .status {
  max-width: 140px;
}

.duplicate-source-heading {
  display: flex;
  align-items: center;
}

.duplicate-source-label {
  display: inline-flex;
  align-items: center;
  color: var(--text-muted);
  font-size: 12px;
  font-weight: 600;
}

.noise-icon {
  width: 15px;
  height: 15px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.sources.duplicates .sources-area {
  gap: 8px;
  padding-bottom: 8px;
}

.sources.duplicates .source-row {
  min-height: 18px;
}

.sources.duplicates .source-btn {
  height: 32px;
  border-color: var(--control-border);
  border-radius: 7px;
  font-size: 12px;
}

.sources.batch-source .batch-sources {
  min-height: 66px;
}

.sources.batch-source .batch-col {
  gap: 8px;
}

.sources.batch-source .source-btn {
  height: 32px;
}

.sources .noise-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 32px;
  border-color: var(--control-border);
  border-radius: 7px;
  font-size: 12px;
}

.noise-icon {
  width: 13px;
  height: 13px;
}

.sources.duplicates .primary-action {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  width: auto;
  min-width: 106px;
  height: 38px;
  padding: 0 13px;
  border-radius: 8px;
}

.sources.duplicates .primary-action svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.5;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.sources.duplicates .primary-zone {
  gap: 12px;
}

.sources.duplicates .status.hint {
  max-width: none;
  font-size: 11px;
}

.sources-area,
.batch-col {
  display: flex;
  flex-direction: column;
  gap: 6px;
  min-width: 0;
}

.section-label {
  font-size: 11px;
  font-weight: 600;
  line-height: 1.2;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-muted);
}

.source-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}

.batch-sources {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 1px minmax(0, 1fr);
  gap: 16px;
  min-width: 0;
}

.batch-divider {
  width: 1px;
  background: var(--divider);
}

.chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  height: 30px;
  max-width: min(320px, 100%);
  min-width: 0;
  padding: 0 6px 0 11px;
  border: 1px solid var(--control-border-strong);
  border-radius: 8px;
  background: var(--control-bg-alt);
  color: var(--text);
  font-size: 13px;
  font-weight: 500;
}

.chip.no-remove {
  padding-right: 12px;
}

.chip-name {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chip-remove {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 22px;
  height: 22px;
  padding: 0;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text-secondary);
  cursor: pointer;
}

.chip-remove:hover:not(:disabled) {
  background: var(--control-bg);
  color: var(--text);
}

.chip-remove:active:not(:disabled) {
  background: var(--control-border);
}

.chip-remove:disabled {
  opacity: 0.45;
  cursor: default;
}

.main-empty {
  display: inline-flex;
  align-items: center;
  height: 30px;
  padding: 0 12px;
  border: 1px dashed var(--control-border-strong);
  border-radius: 8px;
  color: var(--text-muted);
  font-size: 13px;
  white-space: nowrap;
}

.source-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  height: 30px;
  padding: 0 12px;
  border: 1px solid var(--control-border-soft);
  border-radius: 8px;
  background: transparent;
  color: var(--text);
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  cursor: pointer;
}

.source-btn:hover:not(:disabled) {
  border-color: var(--control-border-strong);
  background: var(--control-bg);
}

.source-btn:active:not(:disabled) {
  background: var(--control-bg-alt);
}

.source-btn:disabled {
  opacity: 0.45;
  cursor: default;
}

.matching-strip {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
  padding-top: 6px;
  border-top: 1px solid var(--divider);
}

.matching-divider {
  flex: none;
  width: 1px;
  height: 20px;
  background: var(--divider);
}

.spacer {
  flex: 1 1 auto;
  min-width: 0;
}

.fuzzy-label {
  min-width: 0;
  color: var(--text);
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
}

/* Switch and help share one compact capsule, so they read as a single
   control and leave room for the noise-words button beside them. */
.fuzzy-control {
  display: inline-flex;
  align-items: center;
  flex: none;
  gap: 6px;
  padding: 4px 8px 4px 10px;
  border: 1px solid var(--control-border-soft);
  border-radius: 8px;
  background: transparent;
}

.fuzzy-info {
  position: relative;
  display: inline-flex;
  flex: none;
}

.info-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  padding: 0;
  border: 1px solid var(--control-border-soft);
  border-radius: 50%;
  background: transparent;
  color: var(--text-secondary);
  font: inherit;
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
  cursor: pointer;
}

.info-btn:hover,
.info-btn:active {
  border-color: var(--control-border-strong);
  background: var(--control-bg);
  color: var(--text);
}

.info-pop {
  position: absolute;
  bottom: calc(100% + 8px);
  left: -8px;
  z-index: 5;
  width: max-content;
  max-width: min(280px, calc(100vw - 48px));
  padding: 9px 11px;
  border: 1px solid var(--control-border-strong);
  border-radius: 8px;
  background: var(--control-bg);
  box-shadow: 0 8px 20px var(--toolbar-shadow);
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 400;
  line-height: 1.4;
  opacity: 0;
  visibility: hidden;
  transform: translateY(2px);
  transition: opacity 0.12s ease, transform 0.12s ease, visibility 0.12s;
  pointer-events: none;
}

.fuzzy-info:hover .info-pop,
.fuzzy-info:focus-within .info-pop {
  opacity: 1;
  visibility: visible;
  transform: none;
}

.noise-btn {
  flex: none;
}

.count-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 14px;
  height: 14px;
  margin-left: 4px;
  padding: 0 5px;
  border-radius: 999px;
  background: var(--badge-bg);
  color: var(--text-secondary);
  font-size: 10px;
  font-weight: 600;
  line-height: 1;
  font-variant-numeric: tabular-nums;
}

.switch {
  display: inline-flex;
  flex: none;
  padding: 0;
  border: 0;
  background: none;
  cursor: pointer;
}

.switch-track {
  position: relative;
  display: block;
  width: 32px;
  height: 18px;
  border: 1px solid var(--switch-off-border);
  border-radius: 9px;
  background: var(--switch-off-bg);
  transition: background 0.12s ease, border-color 0.12s ease;
}

.switch-thumb {
  position: absolute;
  top: 2px;
  left: 2px;
  width: 12px;
  height: 12px;
  border-radius: 50%;
  background: var(--switch-off-knob);
  transition: transform 0.12s ease, background 0.12s ease;
}

.switch[aria-checked='true'] .switch-track {
  border-color: var(--accent);
  background: var(--accent);
}

.switch[aria-checked='true'] .switch-thumb {
  transform: translateX(14px);
  background: var(--switch-on-knob);
}

.switch:hover:not(:disabled) .switch-track {
  filter: brightness(1.06);
}

.switch:active:not(:disabled) .switch-track {
  filter: brightness(0.96);
}

.switch:disabled {
  opacity: 0.5;
  cursor: default;
}

.primary-zone {
  display: flex;
  flex: none;
  flex-direction: row;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 8px 12px;
  min-width: 0;
  margin-left: auto;
  text-align: right;
}

.primary-action {
  width: 140px;
  height: 38px;
  padding: 0 12px;
  border: 1px solid var(--accent);
  border-radius: 8px;
  background: var(--accent);
  color: var(--on-accent);
  font: inherit;
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
  transition: background 0.12s ease, border-color 0.12s ease;
}

.primary-action:hover:not(:disabled) {
  border-color: var(--accent-hover);
  background: var(--accent-hover);
}

.primary-action:active:not(:disabled) {
  border-color: var(--accent-active);
  background: var(--accent-active);
}

.primary-action:disabled {
  border-color: var(--primary-disabled-border);
  background: var(--primary-disabled-bg);
  color: var(--primary-disabled-fg);
  cursor: not-allowed;
}

.status {
  max-width: 170px;
  margin: 0;
  color: var(--text-muted);
  font-size: 12px;
  line-height: 1.35;
  overflow-wrap: anywhere;
}

.status.hint {
  color: var(--text-muted);
}

/* Ready state: just a folder glyph and the folder count. The full sentence is
   kept for screen readers and as the hover title. */
.status.ready {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-muted);
}

.status-folder {
  display: inline-flex;
  flex: none;
}

.ready-count {
  color: var(--text);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.status-phase,
.status-counts {
  display: block;
}

.status-counts {
  font-variant-numeric: tabular-nums;
}

@media (max-width: 900px) {
  .sources {
    gap: 12px;
  }

  .sources-left {
    gap: 10px;
  }

  .primary-action {
    width: min(200px, 100%);
  }

  .sources.duplicates .primary-action {
    width: min(160px, 100%);
  }

  .status {
    max-width: 100%;
  }
}

@media (prefers-reduced-motion: reduce) {
  .switch-track,
  .switch-thumb,
  .primary-action,
  .info-pop {
    transition: none;
  }
}
</style>
