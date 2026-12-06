import { expect, test } from '@playwright/test';
import { desktopFixture, nativeCalls, openSettings } from './desktop-fixture';

// The OS login entry itself is outside the browser; the native command and a real
// login on Windows/macOS remain a manual release check.
test('Start at login follows the OS state and survives a failed change', async ({ page }) => {
  await desktopFixture(page);
  await page.goto('/'); await openSettings(page);
  const toggle = page.getByRole('dialog').getByRole('switch', { name: 'Start at login', exact: true });
  await expect(toggle).toHaveAttribute('aria-checked', 'false');

  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-checked', 'true');
  expect((await nativeCalls(page, 'cmd_set_launch_at_login')).at(-1)?.args).toEqual({ enabled: true });

  // A refused change keeps the state the OS reported and tells the user.
  await page.evaluate(() => { (window as any).__desktopTest.launchAtLoginFails = true; });
  await toggle.click();
  await expect(page.getByText('Could not change the start-at-login setting.')).toBeVisible();
  await expect(toggle).toHaveAttribute('aria-checked', 'true');

  await page.evaluate(() => { (window as any).__desktopTest.launchAtLoginFails = false; });
  await toggle.click();
  await expect(toggle).toHaveAttribute('aria-checked', 'false');
  expect((await nativeCalls(page, 'cmd_set_launch_at_login')).at(-1)?.args).toEqual({ enabled: false });
});
