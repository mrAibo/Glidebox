import { expect, test } from '@playwright/test';
import { desktopFixture, nativeCalls, openSettings } from './desktop-fixture';
import { INITIAL_UPDATE_CHECK_DELAY_MS, UPDATE_RECHECK_INTERVAL_MS } from '../../src/services/updatePolicy';

const RELEASES = 'https://github.com/mrAibo/Telegram-Drive/releases/latest';

test('a newer release never produces an update banner or an automatic check', async ({ page }) => {
  await page.clock.install();
  await desktopFixture(page, { update: true });
  await page.goto('/');
  await expect(page.getByText('Holiday folder photo.jpg', { exact: true })).toBeVisible({ timeout: 30_000 });
  await page.clock.fastForward(INITIAL_UPDATE_CHECK_DELAY_MS + UPDATE_RECHECK_INTERVAL_MS + 1_000);
  await expect(page.getByText('A new version (3.9.6) is available!', { exact: true })).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'Update & Restart', exact: true })).toHaveCount(0);
  expect(await nativeCalls(page, 'plugin:updater|check')).toHaveLength(0);
});

test('Settings check for updates opens the releases page instead of updating in place', async ({ page }) => {
  await desktopFixture(page, { update: true });
  await page.goto('/');
  await expect(page.getByText('Holiday folder photo.jpg', { exact: true })).toBeVisible({ timeout: 30_000 });
  await openSettings(page);
  const settings = page.getByRole('dialog').filter({ has: page.getByRole('heading', { name: 'Settings', exact: true }) });
  await settings.getByRole('button', { name: 'Check Now', exact: true }).click();
  await expect.poll(async () => (await nativeCalls(page, 'plugin:opener|open_url')).length).toBe(1);
  expect((await nativeCalls(page, 'plugin:opener|open_url'))[0].args.url).toBe(RELEASES);
  expect(await nativeCalls(page, 'plugin:updater|check')).toHaveLength(0);
  expect(await nativeCalls(page, 'plugin:updater|download')).toHaveLength(0);
  expect(await nativeCalls(page, 'plugin:updater|install')).toHaveLength(0);
  await expect(page.getByRole('button', { name: 'Update & Restart', exact: true })).toHaveCount(0);
});
