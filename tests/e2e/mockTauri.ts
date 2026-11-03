import type { Page } from '@playwright/test'

export interface MockSettings {
  folders: string[]
  noiseWords: string[]
  fuzzy: boolean
  theme: 'system' | 'light' | 'dark'
  mainFolder: string | null
}

export interface MockScan {
  /** `pending` keeps the scan running until the test resolves it. */
  mode: 'resolve' | 'pending'
  result?: unknown
}

export interface MockTauriConfig {
  settings: MockSettings
  duplicateScan?: MockScan
  batchCheck?: MockScan
  /** Paths returned by the directory picker for "add folder" buttons. */
  pickFolders?: string[]
  /** Path returned by the directory picker for "choose main folder". */
  pickMain?: string | null
}

/**
 * Installs a small Tauri v2 IPC stand-in before the app boots. It implements the
 * handful of commands NameTwin uses, plus the event plugin enough for the scan
 * progress listener.
 */
export async function installTauriMock(page: Page, config: MockTauriConfig) {
  await page.addInitScript((cfg: MockTauriConfig) => {
    type Callback = (response: unknown) => void
    const callbacks = new Map<number, { cb: Callback; once: boolean }>()
    const listeners = new Map<string, { handlerId: number; eventId: number }>()
    let callbackId = 1
    let eventId = 1
    let pendingResolve: ((value: unknown) => void) | null = null

    const state = {
      settings: JSON.parse(JSON.stringify(cfg.settings)) as MockSettings,
      loaded: false,
      calls: [] as { cmd: string; args: Record<string, unknown> }[],
    }

    const emit = (event: string, payload: unknown) => {
      const listener = listeners.get(event)
      if (!listener) return
      callbacks.get(listener.handlerId)?.cb({ event, id: listener.eventId, payload })
    }

    const mock = {
      get loaded() {
        return state.loaded
      },
      get settings() {
        return state.settings
      },
      get calls() {
        return state.calls
      },
      emit,
      resolveScan(result: unknown) {
        pendingResolve?.(result)
        pendingResolve = null
      },
    }
    ;(window as unknown as Record<string, unknown>).__NAMETWIN_MOCK__ = mock

    ;(window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => undefined,
    }

    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      transformCallback(callback: Callback, once = false) {
        const id = callbackId++
        callbacks.set(id, { cb: callback, once })
        ;(window as unknown as Record<string, unknown>)[`_${id}`] = callback
        return id
      },
      unregisterCallback(id: number) {
        callbacks.delete(id)
        delete (window as unknown as Record<string, unknown>)[`_${id}`]
      },
      convertFileSrc(path: string) {
        return path
      },
      async invoke(cmd: string, args: Record<string, unknown> = {}) {
        state.calls.push({ cmd, args })

        switch (cmd) {
          case 'load_settings': {
            state.loaded = true
            return JSON.parse(JSON.stringify(state.settings))
          }
          case 'save_settings': {
            state.settings = JSON.parse(
              JSON.stringify((args.settings as MockSettings | undefined) ?? state.settings),
            )
            return null
          }
          case 'plugin:event|listen': {
            const id = eventId++
            listeners.set(String(args.event), {
              handlerId: Number(args.handler),
              eventId: id,
            })
            return id
          }
          case 'plugin:event|unlisten': {
            listeners.delete(String(args.event))
            return null
          }
          case 'plugin:dialog|open': {
            const options = (args.options ?? {}) as { title?: string; multiple?: boolean }
            if ((options.title ?? '').toLowerCase().includes('main')) {
              return cfg.pickMain ?? null
            }
            return options.multiple ? [...(cfg.pickFolders ?? [])] : (cfg.pickFolders?.[0] ?? null)
          }
          case 'plugin:dialog|save':
            return null
          case 'scan_folders': {
            const scan = cfg.duplicateScan ?? { mode: 'resolve', result: emptyScan() }
            if (scan.mode === 'pending') {
              return new Promise((resolve) => {
                pendingResolve = resolve
              })
            }
            return scan.result
          }
          case 'check_batch': {
            const check = cfg.batchCheck ?? { mode: 'resolve', result: emptyBatch() }
            if (check.mode === 'pending') {
              return new Promise((resolve) => {
                pendingResolve = resolve
              })
            }
            return check.result
          }
          case 'cancel_scan':
            pendingResolve?.(emptyScan())
            pendingResolve = null
            return true
          case 'open_file':
          case 'show_in_folder':
          case 'export_csv':
          case 'export_batch_csv':
            return null
          default:
            return null
        }
      },
    }

    function emptyScan() {
      return {
        totalFiles: 0,
        skippedItems: 0,
        exactGroups: [],
        possibleGroups: [],
        unparsed: [],
      }
    }

    function emptyBatch() {
      return {
        totalMainFiles: 0,
        totalBatchFiles: 0,
        skippedItems: 0,
        matchGroups: [],
        possibleGroups: [],
        notInMain: [],
        unparsedBatch: [],
        counts: { batchMatched: 0, batchNotInMain: 0, batchUnparsed: 0 },
      }
    }
  }, config)
}
