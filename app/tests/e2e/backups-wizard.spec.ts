import { expect, test, type Page } from '@playwright/test';
import { desktopFixture, nativeCalls } from './desktop-fixture';

// The native planner is replaced by the fixture's stand-in plan; this journey
// covers the wizard controls and the exact Folder Sync commands they send.
async function openWizard(page: Page) {
  await page.getByRole('button', { name: /^Backups/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Backups' });
  await expect(dialog.getByText('A backup keeps a copy of a folder', { exact: false })).toBeVisible();
  await dialog.getByRole('button', { name: 'Add backup' }).click();
  return dialog;
}

test('the Backups wizard creates an upload-only mapping with deletions off and turns Folder Sync on', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/');
  const dialog = await openWizard(page);

  await expect(dialog.getByRole('button', { name: 'Next' })).toBeDisabled();
  await dialog.getByRole('button', { name: 'Select a local folder' }).click();
  await expect(dialog.getByText('/synthetic/Library')).toBeVisible();
  await dialog.getByRole('button', { name: 'Next' }).click();
  await dialog.getByLabel('Select Telegram channel').selectOption({ label: 'Photos' });
  await dialog.getByRole('button', { name: 'Next' }).click();

  // Upload only is the default and deletions stay off.
  await expect(dialog.getByRole('radio', { name: /Upload only \(backup\)/ })).toBeChecked();
  await expect(dialog.getByText('Download only')).toBeVisible();
  await expect(dialog.getByText('Both ways')).toBeVisible();
  await expect(dialog.getByRole('checkbox', { name: /Also delete Telegram copies/ })).not.toBeChecked();
  await expect(dialog.getByText('Planned changes')).toBeVisible();
  await dialog.getByRole('button', { name: 'Start backup' }).click();

  await expect(page.getByText('Backup started')).toBeVisible();
  const added = await nativeCalls(page, 'cmd_add_sync_pair');
  expect(added).toHaveLength(1);
  expect(added[0].args).toMatchObject({ localPath: '/synthetic/Library', channelId: 9, label: 'Photos', syncDirection: 'upload_only', previewToken: 'fixture-review-token', isActive: true });
  expect(added[0].args.preferences.propagateDeletions).toBe(false);
  expect((await nativeCalls(page, 'cmd_toggle_sync')).map(call => call.args.enabled)).toEqual([true]);
  await expect(dialog.getByText('Photos', { exact: true })).toBeVisible();
});

test('cancelling the Backups wizard changes nothing', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/');
  const dialog = await openWizard(page);
  await dialog.getByRole('button', { name: 'Select a local folder' }).click();
  await dialog.getByRole('button', { name: 'Next' }).click();
  await dialog.getByLabel('Select Telegram channel').selectOption({ label: 'Photos' });
  await dialog.getByRole('button', { name: 'Next' }).click();
  await expect(dialog.getByText('Planned changes')).toBeVisible();
  await dialog.getByRole('button', { name: 'Cancel' }).click();

  await expect(dialog.getByRole('button', { name: 'Add backup' })).toBeVisible();
  for (const command of ['cmd_add_sync_pair', 'cmd_toggle_sync', 'cmd_update_sync_pair']) expect(await nativeCalls(page, command)).toHaveLength(0);
});

test('the sidebar offers Backups and Free up space, and every storage insight is still reachable', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/');
  const nav = page.getByRole('complementary');
  for (const name of ['Recents', 'Favorites', 'Offline files']) await expect(nav.getByRole('button', { name, exact: true })).toBeVisible();
  await expect(nav.getByRole('button', { name: /^Backups/ })).toBeVisible();
  await expect(nav.getByRole('button', { name: 'Large files', exact: true })).toHaveCount(0);

  await nav.getByRole('button', { name: 'Free up space', exact: true }).click();
  for (const name of ['Large files', 'Old files', 'Duplicates']) {
    await nav.getByRole('button', { name, exact: true }).click();
    await expect(nav.getByRole('button', { name, exact: true })).toHaveAttribute('aria-current', 'page');
  }

  // Pinned stays reachable from Favorites.
  await nav.getByRole('button', { name: 'Favorites', exact: true }).click();
  await nav.getByRole('button', { name: 'Pinned', exact: true }).click();
  await expect(nav.getByRole('button', { name: 'Pinned', exact: true })).toHaveAttribute('aria-pressed', 'true');
});

test('a backup is restored on a new computer, checked, and then continued from there', async ({ page }) => {
  await desktopFixture(page, { syncStatus: { enabled: true, running: false, activePairs: 1, pendingOps: 0, conflicts: 0, lastError: null, pairs: [{ pairId: 1, phase: 'ready', pendingOps: 0, conflicts: 0, lastError: null, lastCheckedAt: null }] } });
  await page.goto('/');
  await page.getByRole('button', { name: /^Backups/ }).click();
  const dialog = page.getByRole('dialog', { name: 'Backups' });
  await dialog.getByRole('button', { name: 'Restore from Telegram' }).click();
  await expect(dialog.getByText('Use an empty folder.', { exact: false })).toBeVisible();
  await dialog.getByRole('button', { name: 'Select a local folder' }).click();
  await dialog.getByRole('button', { name: 'Next' }).click();
  await expect(dialog.getByRole('button', { name: 'Create Folder' })).toHaveCount(0);
  await dialog.getByLabel('Select Telegram channel').selectOption({ label: 'Photos' });
  await dialog.getByRole('button', { name: 'Next' }).click();
  // The direction is not a choice here.
  await expect(dialog.getByText('Planned changes')).toBeVisible();
  await expect(dialog.getByRole('radio')).toHaveCount(0);
  await dialog.getByRole('button', { name: 'Restore from Telegram' }).click();
  await expect(page.getByText('Restore started')).toBeVisible();
  const added = await nativeCalls(page, 'cmd_add_sync_pair');
  expect(added[0].args).toMatchObject({ syncDirection: 'download_only', isActive: true });
  expect(added[0].args.preferences.propagateDeletions).toBe(false);

  await dialog.getByRole('button', { name: 'Check', exact: true }).click();
  await expect(dialog.getByText('Matching files: 3')).toBeVisible();
  await dialog.getByText('Only in Telegram: 1').click();
  await expect(dialog.getByText('photos/lost.jpg')).toBeVisible();

  await dialog.getByRole('button', { name: 'Back up from this computer' }).click();
  await expect(page.getByText('This folder is now backed up from this computer')).toBeVisible();
  const updated = await nativeCalls(page, 'cmd_update_sync_pair');
  expect(updated[0].args.request).toMatchObject({ pairId: 1, syncDirection: 'upload_only', preferences: { propagateDeletions: false } });
  await expect(dialog.getByRole('button', { name: 'Back up from this computer' })).toHaveCount(0);
});

test('backups can be limited to certain hours and to a speed', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/');
  await page.getByRole('button', { name: /^Backups/ }).click();
  await page.getByRole('dialog', { name: 'Backups' }).getByRole('button', { name: 'More options' }).click();
  const form = page.locator('form').filter({ hasText: 'Work only at certain hours' });
  const save = form.getByRole('button', { name: 'Save' });
  await expect(save).toBeDisabled();
  await form.getByRole('checkbox', { name: 'Work only at certain hours' }).check();
  await form.getByLabel('Start time').fill('23:30');
  await form.getByLabel('End time').fill('23:30');
  await expect(save).toBeDisabled();
  await form.getByLabel('End time').fill('05:15');
  await form.getByLabel(/^Speed limit for backups/).fill('512');
  await save.click();
  await expect(page.getByText('Settings saved')).toBeVisible();
  expect((await nativeCalls(page, 'cmd_set_sync_limits')).map(call => call.args.limits)).toEqual([{ window: { startMinute: 1410, endMinute: 315 }, speedLimitKbs: 512 }]);
  await expect(save).toBeDisabled();
});
