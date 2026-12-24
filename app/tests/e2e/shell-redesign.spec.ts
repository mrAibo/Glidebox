import { expect, test } from '@playwright/test';
import { desktopFixture as transferFixture, openSettings } from './desktop-413-fixture';
import { desktopFixture, expandTransfers } from './desktop-fixture';

// Friendlier shell journeys. Telegram and OS IPC are controlled by the fixtures.
const job = (id: string, status: string, extra: Record<string, unknown> = {}) => ({
  id, direction: 'upload', kind: 'local_upload', status, folderId: 9, path: `/fixtures/${id}.zip`, filename: `${id}.zip`,
  progress: 62, transferredBytes: 620, totalBytes: 1000, queuePosition: 0, revision: 1, createdAt: 1, updatedAt: 1, ...extra,
});

test('sign-in explains the two steps and offers an inline credentials guide', async ({ page }) => {
  await desktopFixture(page, { signedOut: true });
  await page.goto('/');
  await expect(page.getByText('Welcome to Glidebox', { exact: true })).toBeVisible();
  const credentials = page.getByTestId('auth-step-credentials');
  await expect(credentials).toContainText('Step 1 of 2');
  await expect(credentials.getByLabel('API ID', { exact: true })).toBeVisible();
  await expect(credentials.getByLabel('API Hash', { exact: true })).toBeVisible();
  await expect(page.getByTestId('auth-step-qr')).toContainText('Step 2 of 2');
  const guide = page.getByTestId('auth-credentials-guide');
  await expect(guide.getByRole('listitem')).toHaveCount(3);
  await expect(guide.getByRole('button', { name: 'my.telegram.org', exact: true })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Continue to QR sign in', exact: true })).toBeVisible();
  await page.screenshot({ path: '/tmp/claude-0/shots/shell-auth.png' });
});

test('transfers sit in a pill, expand on click and flag failures', async ({ page }) => {
  await transferFixture(page, { transfers: [job('first', 'uploading'), job('second', 'uploading', { progress: 62 })] });
  await page.goto('/');
  const pill = page.getByTestId('transfer-pill');
  await expect(pill).toContainText('Uploading: 2 files · 62%');
  await expect(pill).toHaveAttribute('data-attention', 'false');
  await expect(page.locator('[data-testid^="transfer-row-"]')).toHaveCount(0);
  await page.screenshot({ path: '/tmp/claude-0/shots/shell-pill.png' });
  await pill.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByTestId('transfer-row-first')).toBeVisible();
  await expect(pill).toHaveCount(0);
  await page.getByTestId('transfer-center').getByRole('button', { name: 'Close Transfers', exact: true }).click();
  await expect(page.getByTestId('transfer-row-first')).toHaveCount(0);
  await expect(page.getByTestId('transfer-pill')).toBeVisible();
});

test('a failed transfer gives the pill an attention state', async ({ page }) => {
  await transferFixture(page, { transfers: [job('broken', 'failed', { error: 'Connection interrupted' })] });
  await page.goto('/');
  const pill = page.getByTestId('transfer-pill');
  await expect(pill).toHaveAttribute('data-attention', 'true');
  await expect(pill).toContainText('Needs attention: 1');
  await expandTransfers(page);
  await expect(page.getByTestId('transfer-row-broken')).toContainText('Failed');
});

test('settings are organised into five groups and every former tab stays reachable', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/');
  await expect(page.getByText('Holiday folder photo.jpg', { exact: true })).toBeVisible({ timeout: 30_000 });
  await openSettings(page);
  const dialog = page.getByRole('dialog', { name: 'Settings', exact: true });
  const groups = dialog.getByTestId('settings-group');
  await expect(groups).toHaveCount(5);
  const expected: Record<string, string[]> = {
    General: ['General'],
    Appearance: ['Themes'],
    'Security & Privacy': ['Privacy', 'Encryption'],
    Connections: ['Folder Sync', 'Sharing', 'Advanced'],
    About: ['About'],
  };
  for (const [group, tabs] of Object.entries(expected)) {
    for (const tab of tabs) await expect(dialog.getByRole('group', { name: group, exact: true }).getByRole('button', { name: tab, exact: true })).toBeVisible();
  }
  await page.screenshot({ path: '/tmp/claude-0/shots/shell-settings.png' });
  // Local API, proxy, VPN and WebDAV live behind Connections > Advanced.
  await dialog.getByRole('button', { name: 'Advanced', exact: true }).click();
  for (const section of ['REST API', 'Proxy', 'VPN & network', 'WebDAV']) {
    await expect(dialog.getByRole('button', { name: new RegExp(`^${section}`) })).toBeVisible();
  }
  // Language and desktop behaviour remain under General.
  await dialog.getByRole('button', { name: 'General', exact: true }).click();
  await expect(dialog.getByRole('combobox', { name: 'Application Language', exact: true })).toBeVisible();
});

test('top bar controls do not overlap at a 400px window', async ({ page }) => {
  await page.setViewportSize({ width: 400, height: 800 });
  await desktopFixture(page);
  await page.goto('/');
  await expect(page.getByText('Holiday folder photo.jpg', { exact: true })).toBeVisible({ timeout: 30_000 });
  const header = page.locator('header.quiet-toolbar');
  const targets = {
    breadcrumb: header.getByText('Files', { exact: true }),
    filter: header.getByRole('button', { name: 'Search filters', exact: true }),
    upload: header.getByRole('button', { name: /^Upload( to [^.]+)?$/ }).first(),
    more: header.getByRole('button', { name: 'Preferences', exact: true }),
  };
  const boxes: Record<string, { x: number; y: number; width: number; height: number }> = {};
  for (const [name, locator] of Object.entries(targets)) {
    await expect(locator).toBeVisible();
    boxes[name] = (await locator.boundingBox())!;
    expect(boxes[name].x + boxes[name].width, `${name} stays inside the window`).toBeLessThanOrEqual(400);
  }
  const names = Object.keys(boxes);
  for (let i = 0; i < names.length; i++) for (let j = i + 1; j < names.length; j++) {
    const a = boxes[names[i]], b = boxes[names[j]];
    const overlap = a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
    expect(overlap, `${names[i]} overlaps ${names[j]}`).toBe(false);
  }
  await page.screenshot({ path: '/tmp/claude-0/shots/shell-narrow.png' });
});
