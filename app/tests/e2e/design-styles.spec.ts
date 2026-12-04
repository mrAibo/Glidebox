import { expect, test, type Page } from '@playwright/test';
import { desktopFixture, openSettings } from './desktop-413-fixture';

// Real App/providers/settings UI with only native/service boundaries controlled.
// Covers style selection, persistence, OS-follow and legacy-theme preservation; not real-device rendering.
const styles = [
  ['warm', 'Warm', '#0f6446', false], ['light', 'Light', '#175cab', false], ['dark', 'Dark', '#3d9bff', true],
  ['graphite', 'Graphite', '#0a0a0a', false], ['midnight', 'Midnight', '#6f9bff', true], ['pastel', 'Pastel', '#a03415', false],
] as const;
const settings = (page: Page) => page.getByRole('dialog', { name: 'Settings', exact: true });
const html = (page: Page) => page.locator('html');
async function themesTab(page: Page) {
  await openSettings(page);
  await settings(page).getByRole('button', { name: 'Themes', exact: true }).click();
  await expect(settings(page).getByRole('radiogroup', { name: 'Appearance' })).toBeVisible();
}
const token = (page: Page, name: string) => page.evaluate(n => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name);

test('first run uses the Warm style', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'dark' });
  await desktopFixture(page); await page.goto('/');
  await expect(html(page)).toHaveAttribute('data-style', 'warm');
  await expect(html(page)).toHaveClass(/(^| )light( |$)/);
  await expect.poll(() => token(page, '--color-app-accent')).toBe('#0f6446');
  expect(await token(page, '--radius-container')).toBe('18px');
});

test('each style applies its palette and shape, and persists across reload', async ({ page }) => {
  test.slow();
  await desktopFixture(page); await page.goto('/'); await themesTab(page);
  for (const [id, name, accent, isDark] of styles) {
    await settings(page).getByRole('radio', { name, exact: true }).click();
    await expect(html(page)).toHaveAttribute('data-style', id);
    await expect(html(page)).toHaveClass(new RegExp(`(^| )${isDark ? 'dark' : 'light'}( |$)`));
    expect(await token(page, '--color-app-accent')).toBe(accent);
    await expect.poll(() => page.evaluate(() => localStorage.getItem('app-style'))).toBe(id);
    await page.reload(); await expect(html(page)).toHaveAttribute('data-style', id);
    await expect.poll(() => token(page, '--color-app-accent')).toBe(accent);
    await themesTab(page);
    await expect(settings(page).getByRole('radio', { name, exact: true })).toBeChecked();
  }
  // Graphite is compact, Pastel has pill search fields.
  await settings(page).getByRole('radio', { name: 'Graphite', exact: true }).click();
  expect(await token(page, '--metric-list-row')).toBe('2rem');
  await settings(page).getByRole('radio', { name: 'Pastel', exact: true }).click();
  expect(await token(page, '--radius-container')).toBe('22px');
});

test('style cards are a keyboard-operable radio group', async ({ page }) => {
  await desktopFixture(page); await page.goto('/'); await themesTab(page);
  await settings(page).getByRole('radio', { name: 'Warm', exact: true }).focus();
  await page.keyboard.press('ArrowRight');
  await expect(html(page)).toHaveAttribute('data-style', 'light');
  await expect(settings(page).getByRole('radio', { name: 'Light', exact: true })).toBeFocused();
});

test('System follows the device appearance with a configurable pair', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await desktopFixture(page); await page.goto('/'); await themesTab(page);
  await settings(page).getByRole('radio', { name: 'System', exact: true }).click();
  await expect(html(page)).toHaveAttribute('data-style', 'warm');
  await page.emulateMedia({ colorScheme: 'dark' });
  await expect(html(page)).toHaveAttribute('data-style', 'dark');
  await settings(page).getByLabel('Style when the device is dark').selectOption('midnight');
  await expect(html(page)).toHaveAttribute('data-style', 'midnight');
  await page.reload();
  await expect(html(page)).toHaveAttribute('data-style', 'midnight');
  await page.emulateMedia({ colorScheme: 'light' });
  await expect(html(page)).toHaveAttribute('data-style', 'warm');
});

test('a previously saved legacy theme keeps applying untouched', async ({ page }) => {
  await page.emulateMedia({ colorScheme: 'light' });
  await page.addInitScript(() => {
    if (localStorage.getItem('legacy-seeded')) return;
    localStorage.setItem('legacy-seeded', '1');
    localStorage.setItem('theme-preference', 'dark');
    localStorage.setItem('active-custom-theme-id', 'nord');
  });
  await desktopFixture(page); await page.goto('/');
  await expect(html(page)).not.toHaveAttribute('data-style', /.*/);
  await expect(html(page)).toHaveClass(/(^| )dark( |$)/);
  await expect.poll(() => token(page, '--color-app-accent')).toBe('#88c0d0');
  await page.reload();
  await expect.poll(() => token(page, '--color-app-accent')).toBe('#88c0d0');
  await themesTab(page);
  await expect(settings(page).getByRole('button', { name: 'Nord', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await settings(page).getByRole('radio', { name: 'Pastel', exact: true }).click();
  await expect(html(page)).toHaveAttribute('data-style', 'pastel');
});

test('the top bar menu cycles the style', async ({ page }) => {
  await desktopFixture(page); await page.goto('/');
  await page.getByRole('button', { name: 'Preferences', exact: true }).click();
  await page.getByRole('button', { name: 'Style: Warm' }).click();
  await expect(html(page)).toHaveAttribute('data-style', 'light');
});

test('the style default view applies only until the user picks a view', async ({ page }) => {
  await page.addInitScript(() => { if (!localStorage.getItem('seeded')) { localStorage.setItem('seeded', '1'); localStorage.setItem('app-style', 'graphite'); } });
  // A true first run: the fixture would otherwise save a viewMode, which now counts as a choice.
  await desktopFixture(page, { settings: { viewMode: undefined } }); await page.goto('/');
  const list = page.getByRole('button', { name: 'Switch to List', exact: true });
  const grid = page.getByRole('button', { name: 'Switch to Grid', exact: true });
  await expect(html(page)).toHaveAttribute('data-style', 'graphite');
  await expect(list).toHaveAttribute('aria-pressed', 'true');
  await grid.click();
  await expect(grid).toHaveAttribute('aria-pressed', 'true');
  await page.reload();
  await expect(grid).toHaveAttribute('aria-pressed', 'true');
});

test('a first-run Warm user sees the grid', async ({ page }) => {
  await desktopFixture(page, { settings: { viewMode: 'grid' } }); await page.goto('/');
  await expect(html(page)).toHaveAttribute('data-style', 'warm');
  await expect(page.getByRole('button', { name: 'Switch to Grid', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.file-card-container').first()).toBeVisible();
});

test('a view saved before the style default existed stays when a list-default style is chosen', async ({ page }) => {
  await desktopFixture(page, { settings: { viewMode: 'grid' } }); await page.goto('/');
  await themesTab(page);
  await settings(page).getByRole('radio', { name: 'Dark', exact: true }).click();
  await expect(html(page)).toHaveAttribute('data-style', 'dark');
  await page.keyboard.press('Escape');
  await expect(settings(page)).toBeHidden();
  await expect(page.getByRole('button', { name: 'Switch to Grid', exact: true })).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('.file-card-container').first()).toBeVisible();
});
