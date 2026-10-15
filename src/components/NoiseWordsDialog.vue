<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'

const props = defineProps<{
  open: boolean
  words: string[]
  defaults: string[]
}>()

const emit = defineEmits<{
  (e: 'close'): void
  (e: 'save', words: string[]): void
}>()

const draft = ref<string[]>([])
const input = ref('')
const inputEl = ref<HTMLInputElement | null>(null)
const error = ref('')

watch(
  () => props.open,
  async (isOpen) => {
    if (!isOpen) return
    draft.value = [...props.words]
    input.value = ''
    error.value = ''
    await nextTick()
    inputEl.value?.focus()
  },
)

const normalised = computed(() =>
  draft.value
    .map((w) => w.trim().toLowerCase())
    .filter((w) => w.length > 0),
)

const isDefault = computed(
  () =>
    normalised.value.length === props.defaults.length &&
    [...normalised.value].sort().join('|') === [...props.defaults].sort().join('|'),
)

function addWord() {
  const word = input.value.trim()
  if (!word) return
  if (normalised.value.includes(word.toLowerCase())) {
    error.value = `"${word}" is already in the list.`
    return
  }
  draft.value.push(word)
  input.value = ''
  error.value = ''
}

function removeWord(index: number) {
  draft.value.splice(index, 1)
}

function resetToDefaults() {
  draft.value = [...props.defaults]
  error.value = ''
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === 'Enter') {
    event.preventDefault()
    addWord()
  } else if (event.key === 'Escape') {
    event.preventDefault()
    emit('close')
  }
}
</script>

<template>
  <div v-if="open" class="overlay" @click.self="emit('close')">
    <div
      class="dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="noise-title"
      @keydown="onKeydown"
    >
      <h2 id="noise-title" class="dialog-title">Noise words</h2>
      <p class="hint">
        Words removed from file names before grouping. Years, pure numbers,
        single-letter initials and suffixes (jr, sr, ii, iii, iv) are always
        removed regardless of this list.
      </p>

      <div class="tags">
        <span v-for="(word, index) in draft" :key="`${word}-${index}`" class="tag">
          {{ word }}
          <button
            type="button"
            class="remove"
            :aria-label="`Remove ${word}`"
            @click="removeWord(index)"
          >
            ×
          </button>
        </span>
        <span v-if="draft.length === 0" class="empty">No noise words.</span>
      </div>

      <div class="add-row">
        <input
          ref="inputEl"
          v-model="input"
          type="text"
          class="input"
          placeholder="Add a word"
          aria-label="Add a noise word"
        />
        <button type="button" class="btn secondary" @click="addWord">Add</button>
      </div>
      <p v-if="error" class="error" role="alert">{{ error }}</p>

      <footer class="footer">
        <button
          type="button"
          class="btn secondary"
          :disabled="isDefault"
          @click="resetToDefaults"
        >
          Reset to default
        </button>
        <div class="spacer"></div>
        <button type="button" class="btn secondary" @click="emit('close')">Cancel</button>
        <button
          type="button"
          class="btn primary"
          @click="emit('save', normalised)"
        >
          Save
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  z-index: 20;
}

.dialog {
  background: var(--surface);
  border: 1px solid var(--border);
  border-radius: 10px;
  padding: 20px;
  width: min(560px, 100%);
  max-height: 100%;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.dialog-title {
  margin: 0;
  font-size: 16px;
}

.hint {
  margin: 0;
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.5;
}

.tags {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  padding: 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  min-height: 72px;
  align-content: flex-start;
  overflow-y: auto;
  max-height: 200px;
}

.tag {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  background: var(--chip-bg);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 2px 4px 2px 10px;
  font-size: 12px;
}

.remove {
  background: none;
  border: none;
  color: var(--text-muted);
  cursor: pointer;
  font-size: 14px;
  line-height: 1;
  padding: 0 4px;
  border-radius: 999px;
}

.remove:hover {
  color: var(--danger);
}

.empty {
  font-size: 12px;
  color: var(--text-muted);
}

.add-row {
  display: flex;
  gap: 8px;
}

.input {
  flex: 1;
  padding: 6px 10px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--input-bg);
  color: var(--text);
  font: inherit;
  font-size: 13px;
}

.error {
  margin: 0;
  font-size: 12px;
  color: var(--danger);
}

.footer {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 4px;
}

.spacer {
  flex: 1;
}
</style>
