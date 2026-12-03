import { expect, test } from '@playwright/test';
import { readFile } from 'node:fs/promises';

test.use({ userAgent: 'Mozilla/5.0 (Linux; Android 14) AppleWebKit/537.36 Chrome/131 Mobile Safari/537.36' });

test('Android visitors can find the signed APK release when desktop release metadata is offline', async ({ page }) => {
  const html = await readFile(new URL('../../../Docs/Telegram-Drive.html', import.meta.url), 'utf8');
  await page.route('**/*', route => route.request().resourceType() === 'document'
    ? route.fulfill({ contentType: 'text/html', body: html })
    : route.abort());
  await page.goto('http://product-page.test/');
  await expect(page.getByText('GitHub release details are temporarily unavailable')).toBeVisible();
  const link = page.locator('[data-platform="android"] a').first();
  await expect(link).toHaveAttribute('href', 'https://github.com/mrAibo/Telegram-Drive/releases');
  const releaseUrl = new URL((await link.getAttribute('href'))!);
  await expect(page.locator('#heroDownload')).toHaveAttribute('href', releaseUrl.href);

  const readme = await readFile(new URL('../../../README.md', import.meta.url), 'utf8');
  expect(readme).toContain(`[Download Android](${releaseUrl.href})`);
  for (const platform of ['Android phones and tablets', 'Android TV / Google TV']) {
    const row = readme.split('\n').find(line => line.startsWith(`| **${platform}** |`));
    expect(row, `README signed APK for ${platform}`).toContain(`(${releaseUrl.href})`);
  }
});
