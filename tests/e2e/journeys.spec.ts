import { expect, test, type Page } from '@playwright/test';

const browserErrors = new WeakMap<Page, string[]>();

test.beforeEach(({ page }) => {
  const errors: string[] = [];
  browserErrors.set(page, errors);
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(`console: ${message.text()}`);
  });
  page.on('pageerror', (error) => errors.push(`page: ${error.message}`));
  page.on('requestfailed', (request) => {
    errors.push(`request: ${request.method()} ${request.url()} ${request.failure()?.errorText ?? 'failed'}`);
  });
  page.on('response', (response) => {
    if (response.status() >= 400) errors.push(`response: ${response.status()} ${response.url()}`);
  });
});

test.afterEach(({ page }) => {
  expect(browserErrors.get(page) ?? []).toEqual([]);
});

async function openReady(page: Page): Promise<void> {
  await page.goto('./');
  await expect(page.locator('#runtime-status')).toHaveClass(/ready/);
  await expect(page.getByText('Gentler supported route')).toBeVisible();
}

test('production happy path renders the enterprise integration surface', async ({ page }, testInfo) => {
  await openReady(page);
  await expect(page.getByText('Supported in this sample')).toBeVisible();
  await expect(page.locator('#receipt')).not.toHaveText('pending');
  await expect(page.locator('#deckgl-overlay')).toBeVisible();
  await expect(page.locator('.maplibregl-canvas')).toBeVisible();
  await expect(page.getByText('noise', { exact: true })).toBeVisible();
  await expect(page.getByText('heat', { exact: true })).toBeVisible();
  await expect(page.getByText('crowd', { exact: true })).toBeVisible();
  await page.getByLabel('H3 support cells').uncheck();
  await page.getByLabel('H3 support cells').check();
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  if (testInfo.project.name === 'desktop') await page.screenshot({ path: 'docs/screenshots/desktop.png', fullPage: true });
  if (testInfo.project.name === 'mobile') await page.screenshot({ path: 'docs/screenshots/mobile.png', fullPage: true });
});

test('invalid input preserves the last accepted route and receipt', async ({ page }) => {
  await openReady(page);
  const receipt = await page.locator('#receipt').textContent();
  await page.locator('#seed').fill('10000000');
  await page.getByRole('button', { name: 'Plan my gentler route' }).click();
  await expect(page.getByText('New input rejected')).toBeVisible();
  await expect(page.getByText(/Last accepted route remains/)).toBeVisible();
  await expect(page.locator('#receipt')).toHaveText(receipt ?? '');
  await expect(page.locator('#deckgl-overlay')).toBeVisible();
});

test('valid abstention preserves the previously accepted receipt and map', async ({ page }) => {
  await openReady(page);
  const receipt = await page.locator('#receipt').textContent();
  await page.locator('#noise').fill('10');
  await page.locator('#heat').fill('10');
  await page.locator('#crowd').fill('10');
  await page.getByRole('button', { name: 'Plan my gentler route' }).click();
  await expect(page.getByRole('heading', { name: 'No supported route' })).toBeVisible();
  await expect(page.getByText(/previous accepted route remains unchanged/i)).toBeVisible();
  await expect(page.locator('#receipt')).toHaveText(receipt ?? '');
  await expect(page.locator('#deckgl-overlay')).toBeVisible();
});

test('restart restores only a receipt that Rust reproduces', async ({ page }) => {
  await openReady(page);
  const receipt = await page.locator('#receipt').textContent();
  await page.reload();
  await expect(page.locator('#runtime-status')).toHaveClass(/ready/);
  await expect(page.locator('#receipt')).toHaveText(receipt ?? '');
  await expect(page.locator('#map-callout')).toContainText('Restored and revalidated receipt');

  await page.evaluate(() => {
    const key = 'shadebound.accepted.v1';
    const stored = JSON.parse(localStorage.getItem(key) ?? '{}') as { request?: unknown; receipt?: string };
    localStorage.setItem(key, JSON.stringify({ ...stored, receipt: 'tampered-receipt' }));
  });
  await page.reload();
  await expect(page.locator('#runtime-status')).toHaveClass(/ready/);
  await expect(page.locator('#receipt')).toHaveText(receipt ?? '');
  await expect(page.locator('#map-callout')).toContainText('Stored receipt mismatch; recomputed and revalidated receipt');
});

test('loading and empty states recover when the Rust WASM becomes ready', async ({ page }) => {
  await page.route('**/*shadebound_bg*.wasm', async (route) => {
    await new Promise((resolve) => setTimeout(resolve, 500));
    await route.continue();
  });
  await page.goto('./');
  await expect(page.locator('#runtime-status')).toContainText('Loading Rust route core');
  await expect(page.getByText('Waiting for the local route core.')).toBeVisible();
  await expect(page.locator('#runtime-status')).toHaveClass(/ready/);
  await expect(page.getByText('Gentler supported route')).toBeVisible();
});

test('keyboard activation and reduced motion remain usable', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await openReady(page);
  await page.locator('#seed').fill('77');
  const submit = page.getByRole('button', { name: 'Plan my gentler route' });
  await submit.focus();
  await expect(submit).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(page.locator('#receipt')).not.toHaveText('pending');
  await expect.poll(() => page.evaluate(() => matchMedia('(prefers-reduced-motion: reduce)').matches)).toBe(true);
});
