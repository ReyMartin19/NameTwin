import { expect, test, type Page } from '@playwright/test'
import { mkdirSync } from 'node:fs'
import { resolve } from 'node:path'
import {
  baseSettings,
  batchFolders,
  batchResult,
  duplicateResult,
  folders,
  mainFolder,
  manyFolders,
} from './fixtures'
import { installTauriMock, type MockSettings, type MockTauriConfig } from './mockTauri'

type Mode = 'duplicates' | 'batch'
type Action = 'none' | 'run' | 'finish'

interface Scenario {
  name: string
  width: number
  height: number
  theme: 'light' | 'dark'
  mode: Mode
  settings?: Partial<MockSettings>
  foldersPicked?: string[]
  scan?: 'resolve' | 'pending'
  action?: Action
  phase?: 'main' | 'batch'
}

const shotDir = resolve('shots')
mkdirSync(shotDir, { recursive: true })

const scenarios: Scenario[] = [
  {
    name: 'duplicates-dark-1920-empty',
    width: 1920,
    height: 1080,
    theme: 'dark',
    mode: 'duplicates',
  },
  {
    name: 'duplicates-light-1280-ready',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'duplicates',
    settings: { folders },
  },
  {
    name: 'duplicates-dark-1280-many-long-names',
    width: 1280,
    height: 720,
    theme: 'dark',
    mode: 'duplicates',
    settings: { folders: manyFolders },
  },
  {
    name: 'duplicates-light-700-many-long-names',
    width: 700,
    height: 900,
    theme: 'light',
    mode: 'duplicates',
    settings: { folders: manyFolders },
  },
  {
    name: 'duplicates-dark-700-empty',
    width: 700,
    height: 900,
    theme: 'dark',
    mode: 'duplicates',
  },
  {
    name: 'duplicates-light-1280-running',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'duplicates',
    settings: { folders },
    scan: 'pending',
    action: 'run',
    phase: 'main',
  },
  {
    name: 'duplicates-dark-1280-finished',
    width: 1280,
    height: 720,
    theme: 'dark',
    mode: 'duplicates',
    settings: { folders, fuzzy: true },
    scan: 'resolve',
    action: 'finish',
  },
  {
    name: 'duplicates-light-1920-finished',
    width: 1920,
    height: 1080,
    theme: 'light',
    mode: 'duplicates',
    settings: { folders, fuzzy: true },
    scan: 'resolve',
    action: 'finish',
  },
  {
    name: 'batch-dark-1280-empty',
    width: 1280,
    height: 720,
    theme: 'dark',
    mode: 'batch',
  },
  {
    name: 'batch-dark-1920-ready',
    width: 1920,
    height: 1080,
    theme: 'dark',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: batchFolders,
  },
  {
    name: 'batch-light-1280-ready',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: [batchFolders[0]],
  },
  {
    name: 'batch-dark-700-ready-long-names',
    width: 700,
    height: 900,
    theme: 'dark',
    mode: 'batch',
    settings: { mainFolder: manyFolders[2] },
    foldersPicked: manyFolders,
  },
  {
    name: 'batch-light-700-ready',
    width: 700,
    height: 900,
    theme: 'light',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: batchFolders,
  },
  {
    name: 'batch-light-1280-main-missing',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'batch',
    foldersPicked: batchFolders,
  },
  {
    name: 'batch-dark-700-main-missing',
    width: 700,
    height: 900,
    theme: 'dark',
    mode: 'batch',
    foldersPicked: batchFolders,
  },
  {
    name: 'batch-light-1280-running-main-phase',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: [batchFolders[0]],
    scan: 'pending',
    action: 'run',
    phase: 'main',
  },
  {
    name: 'batch-dark-1280-running-batch-phase',
    width: 1280,
    height: 720,
    theme: 'dark',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: batchFolders,
    scan: 'pending',
    action: 'run',
    phase: 'batch',
  },
  {
    name: 'batch-light-1280-finished',
    width: 1280,
    height: 720,
    theme: 'light',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: batchFolders,
    scan: 'resolve',
    action: 'finish',
  },
  {
    name: 'batch-dark-1920-finished',
    width: 1920,
    height: 1080,
    theme: 'dark',
    mode: 'batch',
    settings: { mainFolder },
    foldersPicked: batchFolders,
    scan: 'resolve',
    action: 'finish',
  },
]

function configFor(scenario: Scenario): MockTauriConfig {
  const settings: MockSettings = {
    ...baseSettings,
    ...scenario.settings,
    theme: scenario.theme,
  }
  const scanMode = scenario.scan ?? 'resolve'
  return {
    settings,
    pickFolders: scenario.foldersPicked,
    pickMain: settings.mainFolder ? undefined : mainFolder,
    duplicateScan: {
      mode: scanMode,
      result: duplicateResult,
    },
    batchCheck: {
      mode: scanMode,
      result: batchResult,
    },
  }
}

async function openScenario(page: Page, scenario: Scenario) {
  await page.setViewportSize({ width: scenario.width, height: scenario.height })
  await installTauriMock(page, configFor(scenario))
  await page.goto('/')
  await page.waitForFunction(() => {
    const mock = (window as unknown as { __NAMETWIN_MOCK__?: { loaded: boolean } })
      .__NAMETWIN_MOCK__
    return mock?.loaded === true
  })
  await page.waitForFunction(
    (theme) => document.documentElement.dataset.theme === theme,
    scenario.theme,
  )

  if (scenario.mode === 'batch') {
    await page.getByRole('button', { name: 'Batch', exact: true }).click()
    await expect(page.getByText('Main folder', { exact: true })).toBeVisible()

    if (scenario.foldersPicked?.length) {
      await page.getByRole('button', { name: /Add batch folder/ }).click()
      const mainChip = (scenario.settings?.mainFolder ?? baseSettings.mainFolder) ? 1 : 0
      await expect(page.locator('.sources .chip')).toHaveCount(
        scenario.foldersPicked.length + mainChip,
      )
    }
  } else {
    const expectedChips = scenario.settings?.folders?.length ?? 0
    await expect(page.locator('.sources .chip')).toHaveCount(expectedChips)
  }

  if (scenario.action === 'run' || scenario.action === 'finish') {
    await page.locator('.primary-action').click()
  }

  if (scenario.action === 'run') {
    await expect(page.getByRole('button', { name: 'Cancel' })).toBeVisible()
    await page.evaluate(
      (phase) => {
        const mock = (
          window as unknown as {
            __NAMETWIN_MOCK__: { emit: (event: string, payload: unknown) => void }
          }
        ).__NAMETWIN_MOCK__
        mock.emit('scan-progress', {
          filesSeen: 1240,
          foldersVisited: 32,
          phase,
        })
      },
      scenario.phase ?? 'main',
    )
    await expect(page.locator('.status')).toContainText('Scanning')
  }

  if (scenario.action === 'finish') {
    await expect(page.locator('.toolbar-row')).toBeVisible()
    await expect(page.locator('.results')).toBeVisible()
  }

  await page.waitForTimeout(120)
}

async function assertTopArea(page: Page, scenario: Scenario) {
  const result = await page.evaluate(() => {
    const mode = document.querySelector('.mode-switch')?.getBoundingClientRect()
    const header = document.querySelector('.topbar')?.getBoundingClientRect()
    const sources = document.querySelector('.sources')?.getBoundingClientRect()
    const matching = document.querySelector('.matching-strip')?.getBoundingClientRect()
    const primaryZone = document.querySelector('.primary-zone')?.getBoundingClientRect()
    const primary = document.querySelector('.primary-zone .primary-action')?.getBoundingClientRect()
    const noise = document.querySelector('.noise-btn')?.getBoundingClientRect()
    const toolbar = document.querySelector('.toolbar-row')
    const toolbarRect = toolbar?.getBoundingClientRect()
    const toolbarStyle = toolbar ? getComputedStyle(toolbar) : null
    const brand = document.querySelector('.brand-zone')?.getBoundingClientRect()
    const actions = document.querySelector('.actions-zone')?.getBoundingClientRect()
    return {
      innerWidth: window.innerWidth,
      docWidth: document.documentElement.scrollWidth,
      bodyWidth: document.body.scrollWidth,
      mode: mode && { left: mode.left, width: mode.width, right: mode.right },
      headerHeight: header?.height ?? 0,
      sourcesBottom: sources?.bottom ?? 0,
      sourcesLeft: sources?.left ?? 0,
      sourcesRight: sources?.right ?? 0,
      matchingTop: matching?.top ?? 0,
      matchingBottom: matching?.bottom ?? 0,
      primaryZoneTop: primaryZone?.top ?? 0,
      primaryZoneBottom: primaryZone?.bottom ?? 0,
      noiseTop: noise?.top ?? 0,
      primaryRight: primary?.right ?? 0,
      toolbarLeft: toolbarRect?.left ?? null,
      toolbarRight: toolbarRect?.right ?? null,
      toolbarTop: toolbarRect?.top ?? null,
      toolbarPadding: toolbarStyle?.padding ?? '',
      toolbarRadius: toolbarStyle?.borderRadius ?? '',
      hasBanners: Boolean(document.querySelector('.banners')),
      brandRight: brand?.right ?? 0,
      actionsLeft: actions?.left ?? 0,
      modeLeft: mode?.left ?? 0,
      modeRight: mode?.right ?? 0,
    }
  })

  expect(result.docWidth, 'document must not overflow horizontally').toBeLessThanOrEqual(
    result.innerWidth + 1,
  )
  expect(result.bodyWidth, 'body must not overflow horizontally').toBeLessThanOrEqual(
    result.innerWidth + 1,
  )
  expect(result.headerHeight, 'header is 52px tall').toBeCloseTo(52, 0)

  expect(
    result.modeLeft - result.brandRight,
    'the mode switch must sit beside the logo',
  ).toBeGreaterThanOrEqual(0)
  expect(
    result.modeLeft - result.brandRight,
    'the mode switch must sit close to the logo',
  ).toBeLessThanOrEqual(32)

  expect(result.brandRight, 'brand must not overlap the mode switch').toBeLessThanOrEqual(
    result.modeLeft + 1,
  )
  expect(result.modeRight, 'mode switch must not overlap the actions').toBeLessThanOrEqual(
    result.actionsLeft + 1,
  )

  expect(
    result.primaryZoneTop,
    'the scan/check controls must sit inside the matching row',
  ).toBeGreaterThanOrEqual(result.matchingTop - 1)
  expect(
    result.primaryZoneBottom,
    'the scan/check controls must sit inside the matching row',
  ).toBeLessThanOrEqual(result.matchingBottom + 1)
  if (scenario.width >= 1024) {
    expect(
      Math.abs(result.primaryZoneTop - result.noiseTop),
      'the scan/check controls must share the matching row with Noise words',
    ).toBeLessThanOrEqual(8)
  }
  expect(
    result.sourcesRight - result.primaryRight,
    'the primary action must hug the right edge of the panel',
  ).toBeLessThanOrEqual(24)
  expect(result.sourcesRight - result.primaryRight).toBeGreaterThanOrEqual(0)

  if (scenario.width === 1280) {
    expect(
      result.sourcesBottom,
      `top area ends at ${result.sourcesBottom}px, expected to stay compact`,
    ).toBeLessThanOrEqual(290)
  }

  if (result.toolbarLeft !== null && result.toolbarRight !== null && result.toolbarTop !== null) {
    expect(result.toolbarLeft, 'toolbar aligns with the panel left edge').toBeCloseTo(
      result.sourcesLeft,
      0,
    )
    expect(result.toolbarRight, 'toolbar aligns with the panel right edge').toBeCloseTo(
      result.sourcesRight,
      0,
    )
    expect(result.toolbarPadding, 'toolbar has consistent inner padding').toBe('10px 14px')
    expect(result.toolbarRadius).toBe('12px')
    if (!result.hasBanners) {
      expect(
        result.toolbarTop - result.sourcesBottom,
        'toolbar keeps a 10px gap below the panel',
      ).toBeCloseTo(10, 0)
    }
  }

  const clipped = await page.evaluate(() => {
    const selectors = [
      '.mode',
      '.source-btn',
      '.primary-action',
      '.status',
      '.section-label',
      '.read-only-text',
      '.count-badge',
    ]
    const problems: { selector: string; text: string; scrollWidth: number; clientWidth: number }[] = []
    for (const selector of selectors) {
      for (const element of document.querySelectorAll<HTMLElement>(selector)) {
        const style = getComputedStyle(element)
        if (style.display === 'none' || style.visibility === 'hidden') continue
        if (element.getBoundingClientRect().width === 0) continue
        if (element.scrollWidth > element.clientWidth + 1) {
          problems.push({
            selector,
            text: (element.textContent ?? '').trim().slice(0, 60),
            scrollWidth: element.scrollWidth,
            clientWidth: element.clientWidth,
          })
        }
      }
    }
    return problems
  })
  expect(clipped, 'visible control labels must not be clipped').toEqual([])

  const chipProblems = await page.evaluate(() =>
    [...document.querySelectorAll<HTMLElement>('.sources .chip')].flatMap((chip) => {
      const name = chip.querySelector<HTMLElement>('.chip-name')
      const problems: string[] = []
      if (!chip.title) problems.push(`chip missing full-path title: ${chip.textContent}`)
      if (!name) problems.push(`chip missing name: ${chip.textContent}`)
      else if (getComputedStyle(name).textOverflow !== 'ellipsis') {
        problems.push(`chip name does not truncate with ellipsis: ${name.textContent}`)
      }
      const remove = chip.querySelector<HTMLButtonElement>('.chip-remove')
      if (remove && !remove.getAttribute('aria-label')?.startsWith('Remove ')) {
        problems.push(`remove button lacks a Remove label: ${chip.textContent}`)
      }
      return problems
    }),
  )
  expect(chipProblems, 'folder chips must expose the full path and safe truncation').toEqual([])
}

for (const scenario of scenarios) {
  test(`${scenario.name} (${scenario.width}x${scenario.height})`, async ({ page }) => {
    await openScenario(page, scenario)
    await assertTopArea(page, scenario)
    await page.screenshot({
      path: resolve(shotDir, `${scenario.name}.png`),
      animations: 'disabled',
    })
  })
}

test('accessible controls and theme cycling', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await installTauriMock(page, {
    ...configFor({
      name: 'a11y',
      width: 1280,
      height: 720,
      theme: 'dark',
      mode: 'duplicates',
      settings: { folders },
    }),
  })
  await page.goto('/')
  await page.waitForFunction(() => {
    const mock = (window as unknown as { __NAMETWIN_MOCK__?: { loaded: boolean } })
      .__NAMETWIN_MOCK__
    return mock?.loaded === true
  })

  await expect(page.getByRole('button', { name: 'Duplicates', exact: true })).toHaveAttribute(
    'aria-pressed',
    'true',
  )
  await expect(page.getByRole('button', { name: 'Batch', exact: true })).toHaveAttribute(
    'aria-pressed',
    'false',
  )
  const ready = page.locator('.status.ready')
  await expect(ready).toBeVisible()
  await expect(ready.locator('.status-folder svg')).toBeVisible()
  await expect(ready.locator('.ready-count')).toHaveText('2')
  await expect(ready).toHaveAttribute('title', 'Ready · 2 folders chosen')

  const fuzzySwitch = page.getByRole('switch', { name: 'Fuzzy matching' })
  await expect(fuzzySwitch).toHaveAttribute('aria-checked', 'false')
  await fuzzySwitch.click()
  await expect(fuzzySwitch).toHaveAttribute('aria-checked', 'true')

  const infoButton = page.getByRole('button', { name: 'About fuzzy matching' })
  const infoPop = page.locator('#fuzzy-help')
  await expect(infoPop).toHaveCSS('visibility', 'hidden')
  await infoButton.hover()
  await expect(infoPop).toHaveCSS('visibility', 'visible')
  await expect(infoPop).toContainText('near-misses')
  await page.mouse.move(0, 0)
  await expect(infoPop).toHaveCSS('visibility', 'hidden')
  await infoButton.click()
  await expect(infoPop).toHaveCSS('visibility', 'visible')
  await expect(fuzzySwitch).toHaveAttribute('aria-checked', 'true')

  const divider = page.locator('.matching-divider')
  const fuzzyControl = page.locator('.fuzzy-control')
  const noiseButton = page.getByRole('button', { name: /Noise words/ })
  await expect(divider).toBeVisible()
  const dividerBox = await divider.boundingBox()
  const fuzzyBox = await fuzzyControl.boundingBox()
  const noiseBox = await noiseButton.boundingBox()
  expect(dividerBox && fuzzyBox && noiseBox).toBeTruthy()
  if (dividerBox && fuzzyBox && noiseBox) {
    expect(dividerBox.x).toBeGreaterThanOrEqual(fuzzyBox.x + fuzzyBox.width)
    expect(noiseBox.x).toBeGreaterThanOrEqual(dividerBox.x + dividerBox.width)
  }

  const themeButton = page.getByRole('button', { name: /Theme: dark/ })
  await expect(themeButton).toHaveAttribute('title', /Theme: dark — Follow system theme/)
  await themeButton.click()
  await expect(page.getByRole('button', { name: /Theme: follow system/ })).toBeVisible()

  for (const button of await page.locator('.chip-remove').all()) {
    await expect(button).toHaveAttribute('aria-label', /^Remove /)
  }
})

test('Duplicates How button spotlights each step in the scan workflow', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await installTauriMock(page, {
    ...configFor({
      name: 'duplicates-tour',
      width: 1280,
      height: 720,
      theme: 'dark',
      mode: 'duplicates',
    }),
  })
  await page.goto('/')
  await page.waitForFunction(() => {
    const mock = (window as unknown as { __NAMETWIN_MOCK__?: { loaded: boolean } })
      .__NAMETWIN_MOCK__
    return mock?.loaded === true
  })

  const trigger = page.getByRole('button', { name: 'Take the Duplicates guided tour' })
  await trigger.click()
  const tour = page.getByRole('region', { name: 'Duplicates guided tour' })
  const spotlight = page.locator('.tour-spotlight')
  const firstTarget = page.locator('.sources.duplicates .sources-area .source-btn')
  await expect(tour.getByRole('heading', { name: 'Choose folders' })).toBeVisible()
  await expect(tour.getByText('Step 1 of 4')).toBeVisible()
  await expect(spotlight).toBeVisible()
  const spotlightBox = await spotlight.boundingBox()
  const targetBox = await firstTarget.boundingBox()
  expect(spotlightBox && targetBox).toBeTruthy()
  if (spotlightBox && targetBox) {
    expect(spotlightBox.x).toBeLessThan(targetBox.x)
    expect(spotlightBox.y).toBeLessThan(targetBox.y)
    expect(spotlightBox.width).toBeGreaterThan(targetBox.width)
  }
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Choose how names are compared' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Start the scan' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Review your results' })).toBeVisible()
  await tour.getByRole('button', { name: 'Done' }).click()
  await expect(tour).toHaveCount(0)
  await expect(trigger).toBeFocused()
})

test('Batch heading guide spotlights its setup and results steps', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await installTauriMock(page, {
    ...configFor({
      name: 'batch-tour',
      width: 1280,
      height: 720,
      theme: 'dark',
      mode: 'batch',
    }),
  })
  await page.goto('/')
  await page.waitForFunction(() => {
    const mock = (window as unknown as { __NAMETWIN_MOCK__?: { loaded: boolean } })
      .__NAMETWIN_MOCK__
    return mock?.loaded === true
  })
  await page.getByRole('button', { name: 'Batch', exact: true }).click()

  const trigger = page.getByRole('button', { name: 'Take the Batch guided tour' })
  await trigger.click()
  const tour = page.getByRole('region', { name: 'Batch guided tour' })
  const spotlight = page.locator('.tour-spotlight')
  await expect(tour.getByRole('heading', { name: 'Choose the main folder' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Add batch folders' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Choose matching options' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Check the batch' })).toBeVisible()
  await tour.getByRole('button', { name: 'Next' }).click()
  await expect(tour.getByRole('heading', { name: 'Review your results' })).toBeVisible()
  await expect(spotlight).toBeVisible()
  await tour.getByRole('button', { name: 'Done' }).click()
  await expect(tour).toHaveCount(0)
  await expect(trigger).toBeFocused()
})

test('Rename sections open their own guided spotlights', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 720 })
  await installTauriMock(page, {
    ...configFor({
      name: 'rename-section-guides',
      width: 1280,
      height: 720,
      theme: 'dark',
      mode: 'duplicates',
    }),
  })
  await page.goto('/')
  await page.waitForFunction(() => {
    const mock = (window as unknown as { __NAMETWIN_MOCK__?: { loaded: boolean } })
      .__NAMETWIN_MOCK__
    return mock?.loaded === true
  })
  await page.getByRole('button', { name: 'Rename', exact: true }).click()

  const guides = [
    { button: 'Setup guide', name: 'Rename guided tour', title: 'Choose file types', steps: 3 },
    { button: 'Rules guide', name: 'Rename guided tour', title: 'Enable a rule', steps: 3 },
    { button: 'Preview guide', name: 'Rename guided tour', title: 'Preview or history', steps: 3 },
  ]

  for (const guide of guides) {
    await page.getByRole('button', { name: guide.button }).click()
    const tour = page.getByRole('region', { name: guide.name })
    await expect(tour.getByRole('heading', { name: guide.title })).toBeVisible()
    await expect(tour.getByText(`Step 1 of ${guide.steps}`)).toBeVisible()
    await expect(page.locator('.tour-spotlight')).toBeVisible()
    for (let step = 1; step < guide.steps; step++) {
      await tour.getByRole('button', { name: 'Next' }).click()
      await expect(tour.getByText(`Step ${step + 1} of ${guide.steps}`)).toBeVisible()
    }
    await tour.getByRole('button', { name: 'Done' }).click()
    await expect(tour).toHaveCount(0)
  }
})

for (const theme of ['light', 'dark'] as const) {
  test(`top-area metrics match the mockup in the ${theme} theme`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 720 })
    await installTauriMock(page, {
      ...configFor({
        name: `metrics-${theme}`,
        width: 1280,
        height: 720,
        theme,
        mode: 'duplicates',
        settings: { folders },
      }),
    })
    await page.goto('/')
    await page.waitForFunction(
      (expected) => document.documentElement.dataset.theme === expected,
      theme,
    )

    const styles = await page.evaluate(() => {
      const read = (selector: string) => {
        const element = document.querySelector<HTMLElement>(selector)
        if (!element) throw new Error(`missing ${selector}`)
        const style = getComputedStyle(element)
        return {
          background: style.backgroundColor,
          border: style.borderColor,
          borderTop: style.borderTopColor,
          borderBottom: style.borderBottomColor,
          color: style.color,
          height: style.height,
          width: style.width,
          padding: style.padding,
          radius: style.borderRadius,
          gap: style.gap,
          fontSize: style.fontSize,
          fontWeight: style.fontWeight,
        }
      }
      return {
        page: read('body'),
        header: read('.topbar'),
        modeSwitch: read('.mode-switch'),
        modeActive: read('.mode.active'),
        modeInactive: read('.mode:not(.active)'),
        panel: read('.sources'),
        matching: read('.matching-strip'),
        chip: read('.chip'),
        addButton: read('.source-btn'),
        primary: read('.primary-action'),
        track: read('.switch-track'),
      }
    })

    const expected =
      theme === 'dark'
        ? {
            page: 'rgb(16, 18, 22)',
            panelBg: 'rgb(23, 26, 31)',
            panelBorder: 'rgb(35, 38, 45)',
            modeActiveFg: 'rgb(255, 255, 255)',
            inactive: 'rgb(169, 176, 188)',
            accent: 'rgb(107, 151, 255)',
            onAccent: 'rgb(8, 16, 31)',
            chipBg: 'rgb(29, 33, 40)',
            chipBorder: 'rgb(47, 52, 64)',
            divider: 'rgb(38, 42, 50)',
          }
        : {
            page: 'rgb(243, 245, 248)',
            panelBg: 'rgb(255, 255, 255)',
            panelBorder: 'rgb(221, 226, 233)',
            modeActiveFg: 'rgb(23, 58, 120)',
            inactive: 'rgb(79, 89, 102)',
            accent: 'rgb(47, 111, 235)',
            onAccent: 'rgb(255, 255, 255)',
            chipBg: 'rgb(232, 236, 242)',
            chipBorder: 'rgb(198, 206, 217)',
            divider: 'rgb(227, 231, 237)',
          }

    expect(styles.page.background).toBe(expected.page)
    expect(styles.header.height).toBe('52px')
    expect(styles.header.padding).toBe('0px 20px')
    expect(styles.header.borderBottom).toBe(expected.panelBorder)

    expect(styles.panel.background).toBe(expected.panelBg)
    expect(styles.panel.border).toBe(expected.panelBorder)
    expect(styles.panel.padding).toBe('12px 16px')
    expect(styles.panel.radius).toBe('14px')
    expect(styles.panel.gap).toBe('12px')

    expect(styles.modeSwitch.background).toBe('rgba(0, 0, 0, 0)')
    expect(styles.modeSwitch.padding).toBe('0px')
    expect(styles.modeSwitch.radius).toBe('0px')
    expect(styles.modeSwitch.gap).toBe('20px')
    expect(styles.modeActive.background).toBe('rgba(0, 0, 0, 0)')
    expect(styles.modeActive.color).toBe(expected.modeActiveFg)
    expect(styles.modeInactive.color).toBe(expected.inactive)

    expect(styles.chip.height).toBe('32px')
    expect(styles.chip.radius).toBe('8px')
    expect(styles.chip.background).toBe(expected.chipBg)
    expect(styles.chip.border).toBe(expected.chipBorder)
    expect(styles.addButton.height).toBe('32px')
    expect(styles.addButton.padding).toBe('0px 12px')

    expect(styles.matching.borderTop).toBe(expected.divider)
    expect(styles.matching.padding).toBe('10px 0px 0px')
    expect(styles.matching.gap).toBe('12px')

    expect(styles.primary.height).toBe('38px')
    expect(styles.primary.radius).toBe('8px')
    expect(styles.primary.background).toBe(expected.accent)
    expect(styles.primary.color).toBe(expected.onAccent)
    expect(styles.primary.fontSize).toBe('13px')
    expect(styles.primary.fontWeight).toBe('600')

    expect(styles.track.width).toBe('40px')
    expect(styles.track.height).toBe('22px')
  })
}

for (const theme of ['light', 'dark'] as const) {
  test(`key top-area text meets 4.5:1 contrast in the ${theme} theme`, async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 720 })
    await installTauriMock(page, {
      ...configFor({
        name: `contrast-${theme}`,
        width: 1280,
        height: 720,
        theme,
        mode: 'duplicates',
        settings: { folders },
      }),
    })
    await page.goto('/')
    await page.waitForFunction(
      (expected) => document.documentElement.dataset.theme === expected,
      theme,
    )

    const failures = await page.evaluate(() => {
      type Rgba = [number, number, number, number]

      function parse(value: string): Rgba {
        const numbers = value.match(/[\d.]+/g)?.map(Number) ?? [0, 0, 0, 1]
        return [numbers[0], numbers[1], numbers[2], numbers[3] ?? 1]
      }

      function composite(src: Rgba, dst: Rgba): Rgba {
        const alpha = src[3]
        return [
          src[0] * alpha + dst[0] * (1 - alpha),
          src[1] * alpha + dst[1] * (1 - alpha),
          src[2] * alpha + dst[2] * (1 - alpha),
          1,
        ]
      }

      function luminance([r, g, b]: Rgba): number {
        const channels = [r, g, b].map((channel) => {
          const c = channel / 255
          return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
        })
        return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2]
      }

      function backdrop(element: Element): Rgba {
        const layers: Rgba[] = []
        for (let node: Element | null = element; node; node = node.parentElement) {
          const background = parse(getComputedStyle(node).backgroundColor)
          if (background[3] > 0) layers.unshift(background)
        }
        return layers.reduce<Rgba>(
          (result, layer) => composite(layer, result),
          [255, 255, 255, 1],
        )
      }

      function ratio(element: Element): number {
        const foreground = parse(getComputedStyle(element).color)
        const background = backdrop(element)
        const fg = composite(foreground, background)
        const light = Math.max(luminance(fg), luminance(background))
        const dark = Math.min(luminance(fg), luminance(background))
        return (light + 0.05) / (dark + 0.05)
      }

      const selectors = [
        '.read-only-text',
        '.mode.active',
        '.mode:not(.active)',
        '.section-label',
        '.chip-name',
        '.source-btn:not(:disabled)',
        '.fuzzy-label',
        '.info-btn',
        '.status',
        '.count-badge',
        '.primary-action:not(:disabled)',
      ]

      return selectors.flatMap((selector) =>
        [...document.querySelectorAll<HTMLElement>(selector)].flatMap((element) => {
          if (element.getBoundingClientRect().width === 0) return []
          const contrast = ratio(element)
          return contrast >= 4.5
            ? []
            : [`${selector} "${(element.textContent ?? '').trim().slice(0, 40)}" = ${contrast.toFixed(2)}:1`]
        }),
      )
    })

    expect(failures, 'top-area text must meet WCAG AA contrast').toEqual([])
  })
}
