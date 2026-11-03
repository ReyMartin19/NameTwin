import { expect, test, type Page } from '@playwright/test'
import { resolve } from 'node:path'
import { baseSettings, folders, mainFolder } from './fixtures'
import { installTauriMock } from './mockTauri'

type BatchResultSpec = {
  matchGroups: number
  possibleGroups: number
  notInMain: number
  unparsedBatch: number
  fuzzy?: boolean
}

type DuplicateResultSpec = {
  exactGroups: number
  possibleGroups: number
  unparsed: number
  fuzzy?: boolean
}

function file(name: string, folder: string, kind: 'excel' | 'word', source?: 'main' | 'batch' | null) {
  return {
    name,
    path: `${folder}\\${name}`,
    folder,
    ext: kind === 'excel' ? 'xlsx' : 'docx',
    kind,
    modifiedIso: '2026-10-01T00:00:00Z',
    sizeBytes: 1000,
    isNewest: true,
    source: source ?? null,
  }
}

function duplicateGroup(name: string, count: number) {
  const files = Array.from({ length: count }, (_, i) =>
    file(`${name} ${i + 1}.xlsx`, `C:\\Test\\${i % 2 === 0 ? 'A' : 'B'}`, 'excel'),
  )
  return {
    displayName: name,
    key: name.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim(),
    lowConfidence: false,
    files,
  }
}

function batchGroup(name: string, count: number, newer = false) {
  const files = Array.from({ length: count }, (_, i) =>
    file(
      `${name} ${i + 1}.xlsx`,
      i === 0 ? 'C:\\Main\\Docs' : 'C:\\Batch\\Docs',
      'excel',
      i === 0 ? 'main' : 'batch',
    ),
  )
  return {
    displayName: name,
    key: name.toLowerCase().replace(/[^a-z0-9]+/g, ' ').trim(),
    lowConfidence: false,
    batchNewer: newer,
    files,
  }
}

function duplicateResult({ exactGroups, possibleGroups, unparsed, fuzzy = true }: DuplicateResultSpec) {
  const exact = Array.from({ length: exactGroups }, (_, i) => duplicateGroup(`Smith ${i + 1}`, 2))
  const possible = Array.from({ length: possibleGroups }, (_, i) => duplicateGroup(`Possible ${i + 1}`, 2))
  const entries = Array.from({ length: unparsed }, (_, i) => ({
    name: `Unparsed ${i + 1}.xlsx`,
    path: `C:\\Test\\Unparsed\\Unparsed ${i + 1}.xlsx`,
    folder: 'C:\\Test\\Unparsed',
    ext: 'xlsx',
    kind: 'excel',
    modifiedIso: '2026-10-01T00:00:00Z',
    sizeBytes: 1000,
  }))

  return {
    totalFiles: exactGroups * 2 + possibleGroups * 2 + unparsed,
    skippedItems: 1,
    exactGroups: exact,
    possibleGroups: fuzzy ? possible : [],
    unparsed: entries,
  }
}

function batchResult({ matchGroups, possibleGroups, notInMain, unparsedBatch, fuzzy = true }: BatchResultSpec) {
  const matches = Array.from({ length: matchGroups }, (_, i) => batchGroup(`Match ${i + 1}`, 2, true))
  const possibles = Array.from({ length: possibleGroups }, (_, i) => batchGroup(`Possible batch ${i + 1}`, 2, false))
  const notMain = Array.from({ length: notInMain }, (_, i) => batchGroup(`Not in main ${i + 1}`, 1, i % 2 === 0))
  const unparsed = Array.from({ length: unparsedBatch }, (_, i) => ({
    name: `Batch unparsed ${i + 1}.xlsx`,
    path: `C:\\Batch\\Unparsed\\Batch unparsed ${i + 1}.xlsx`,
    folder: 'C:\\Batch\\Unparsed',
    ext: 'xlsx',
    kind: 'excel',
    modifiedIso: '2026-10-01T00:00:00Z',
    sizeBytes: 1000,
  }))

  return {
    totalMainFiles: 200,
    totalBatchFiles: 200,
    skippedItems: 1,
    matchGroups: matches,
    possibleGroups: fuzzy ? possibles : [],
    notInMain: notMain,
    unparsedBatch: unparsed,
    counts: {
      batchMatched: matches.length,
      batchNotInMain: notMain.length,
      batchUnparsed: unparsed.length,
    },
  }
}

async function openDuplicateScenario(page: Page, result: unknown, theme: 'light' | 'dark', width: number, height: number) {
  await page.setViewportSize({ width, height })
  await installTauriMock(page, {
    settings: { ...baseSettings, folders, fuzzy: true, theme },
    duplicateScan: { mode: 'resolve', result },
    batchCheck: { mode: 'resolve', result: batchResult({ matchGroups: 1, possibleGroups: 1, notInMain: 1, unparsedBatch: 1 }) },
  })
  await page.goto('/')
  await page.waitForFunction(() => (window as any).__NAMETWIN_MOCK__?.loaded === true)
  await page.locator('.primary-action').click()
  await expect(page.locator('.toolbar-row')).toBeVisible()
}

async function openBatchScenario(page: Page, result: unknown, theme: 'light' | 'dark', width: number, height: number) {
  await page.setViewportSize({ width, height })
  await installTauriMock(page, {
    settings: { ...baseSettings, mainFolder, fuzzy: true, theme },
    pickMain: mainFolder,
    pickFolders: ['C:\\Batch\\A', 'C:\\Batch\\B'],
    duplicateScan: { mode: 'resolve', result: duplicateResult({ exactGroups: 1, possibleGroups: 1, unparsed: 1 }) },
    batchCheck: { mode: 'resolve', result },
  })
  await page.goto('/')
  await page.waitForFunction(() => (window as any).__NAMETWIN_MOCK__?.loaded === true)
  await page.getByRole('button', { name: 'Batch', exact: true }).click()
  await page.getByRole('button', { name: /Add batch folder/ }).click()
  await page.locator('.primary-action').click()
  await expect(page.locator('.toolbar-row')).toBeVisible()
}

test('duplicate tabs switch, counts update, and unparsed is reachable', async ({ page }, testInfo) => {
  await openDuplicateScenario(
    page,
    duplicateResult({ exactGroups: 2, possibleGroups: 1, unparsed: 2, fuzzy: true }),
    'dark',
    1920,
    1080,
  )

  await expect(page.getByRole('tab', { name: /Duplicate groups/ })).toHaveAttribute('aria-selected', 'true')
  await expect(page.getByRole('tab', { name: /Possible groups/ })).toContainText('(1)')
  await expect(page.getByRole('tab', { name: /Unparsed names/ })).toContainText('(2)')

  await page.getByRole('tab', { name: /Possible groups/ }).click()
  await expect(page.locator('.card')).toHaveCount(1)
  await expect(page.getByRole('heading', { name: 'Possible 1' })).toBeVisible()

  await page.getByRole('tab', { name: /Unparsed names/ }).click()
  await expect(page.locator('.unparsed-toggle')).toContainText('Unparsed names (2)')

  await page.getByRole('searchbox', { name: 'Search groups' }).fill('smith 1')
  await expect(page.getByRole('tab', { name: /Duplicate groups/ })).toContainText('(1)')
  await expect(page.getByRole('tab', { name: /Possible groups/ })).toContainText('(0)')

  await page.screenshot({ path: resolve('shots', `${testInfo.title.replace(/\s+/g, '-')}.png`), animations: 'disabled' })
})

test('duplicate tabs keep scroll per section on a large virtual list at narrow width', async ({ page }, testInfo) => {
  await openDuplicateScenario(
    page,
    duplicateResult({ exactGroups: 351, possibleGroups: 3, unparsed: 2, fuzzy: true }),
    'light',
    700,
    900,
  )

  const exactScroller = page.locator('.group-list .scroller').first()
  await page.waitForFunction(() => document.querySelector('.group-list .scroller') !== null)
  await exactScroller.evaluate((el) => {
    const target = el as HTMLElement
    target.scrollTop = target.scrollHeight
  })
  await expect(page.locator('.card').last()).toBeVisible()

  await page.getByRole('tab', { name: /Possible groups/ }).click()
  await expect(page.getByRole('tab', { name: /Possible groups/ })).toHaveAttribute('aria-selected', 'true')
  await page.getByRole('tab', { name: /Duplicate groups/ }).click()
  await expect(page.getByRole('tab', { name: /Duplicate groups/ })).toHaveAttribute('aria-selected', 'true')
  await page.waitForFunction(() => document.querySelector('.group-list .scroller') !== null)
  const exactScrollAfter = await page.locator('.group-list .scroller').first().evaluate((el) => (el as HTMLElement).scrollTop)
  expect(exactScrollAfter).toBeGreaterThan(0)
  await page.locator('.card').last().scrollIntoViewIfNeeded()
  await expect(page.locator('.card').last()).toBeVisible()

  await page.screenshot({ path: resolve('shots', `${testInfo.title.replace(/\s+/g, '-')}.png`), animations: 'disabled' })
})

test('duplicate tabs hide possible when fuzzy is off and empty-state appears when filters hide all results', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await installTauriMock(page, {
    settings: { ...baseSettings, folders, fuzzy: false, theme: 'dark' },
    duplicateScan: { mode: 'resolve', result: duplicateResult({ exactGroups: 2, possibleGroups: 0, unparsed: 0, fuzzy: false }) },
    batchCheck: { mode: 'resolve', result: batchResult({ matchGroups: 1, possibleGroups: 1, notInMain: 1, unparsedBatch: 1 }) },
  })
  await page.goto('/')
  await page.waitForFunction(() => (window as any).__NAMETWIN_MOCK__?.loaded === true)
  await page.locator('.primary-action').click()
  await expect(page.locator('.toolbar-row')).toBeVisible()
  await expect(page.getByRole('tab', { name: /Possible groups/ })).toHaveCount(0)

  await page.getByRole('searchbox', { name: 'Search groups' }).fill('zzz-no-match')
  await expect(page.getByRole('tab', { name: /Duplicate groups/ })).toContainText('(0)')
  await expect(page.getByText('No duplicate groups match the current filters.')).toBeVisible()

  await page.screenshot({ path: resolve('shots', `${testInfo.title.replace(/\s+/g, '-')}.png`), animations: 'disabled' })
})

test('batch tabs switch, stay scoped to the active section, and respect the newer-only filter', async ({ page }, testInfo) => {
  await openBatchScenario(
    page,
    batchResult({ matchGroups: 2, possibleGroups: 1, notInMain: 2, unparsedBatch: 2, fuzzy: true }),
    'dark',
    1280,
    720,
  )

  await expect(page.getByRole('tab', { name: /Matches in main/ })).toHaveAttribute('aria-selected', 'true')
  await page.getByRole('tab', { name: /Possible matches/ }).click()
  await expect(page.locator('.card')).toHaveCount(1)

  await page.getByRole('tab', { name: /Not in main/ }).click()
  await expect(page.locator('.card')).toHaveCount(2)

  await page.getByLabel('Only where batch is newer').check()
  await expect(page.getByRole('tab', { name: /Not in main/ })).toContainText('(1)')
  await expect(page.locator('.card')).toHaveCount(1)

  await page.getByRole('tab', { name: /Unparsed \(batch\)/ }).click()
  await expect(page.locator('.unparsed-toggle')).toContainText('Unparsed names (2)')

  await page.screenshot({ path: resolve('shots', `${testInfo.title.replace(/\s+/g, '-')}.png`), animations: 'disabled' })
})

test('batch tabs keep a large virtual list reachable on a narrow light theme', async ({ page }, testInfo) => {
  await openBatchScenario(
    page,
    batchResult({ matchGroups: 351, possibleGroups: 0, notInMain: 8, unparsedBatch: 2, fuzzy: false }),
    'light',
    700,
    900,
  )

  const matchScroller = page.locator('.group-list .scroller').first()
  await page.waitForFunction(() => document.querySelector('.group-list .scroller') !== null)
  await matchScroller.evaluate((el) => {
    const target = el as HTMLElement
    target.scrollTop = target.scrollHeight
  })
  await expect(page.locator('.card').last()).toBeVisible()

  await page.getByRole('tab', { name: /Not in main/ }).click()
  await expect(page.getByRole('tab', { name: /Not in main/ })).toHaveAttribute('aria-selected', 'true')
  await page.waitForFunction(() => document.querySelector('.group-list .scroller') !== null)
  const notInMainScroller = page.locator('.group-list .scroller').first()
  await notInMainScroller.evaluate((el) => {
    const target = el as HTMLElement
    target.scrollTop = target.scrollHeight
  })
  await page.locator('.card').last().scrollIntoViewIfNeeded()
  await expect(page.locator('.card').last()).toBeVisible()

  await page.screenshot({ path: resolve('shots', `${testInfo.title.replace(/\s+/g, '-')}.png`), animations: 'disabled' })
})
