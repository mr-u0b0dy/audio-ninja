/**
 * Every screen as CI's Linux draws it, against the pictures in `screenshots/`. After a change that
 * is meant to show, take new ones as CONTRIBUTING.md says ("Screenshots of the app").
 */
import { expect, plugInMicrophone, test } from './daemon';
import { WIDTHS, screensAt } from './views';

test.skip(process.platform !== 'linux', 'other systems draw text differently');
// It shows in Settings and in the rail.
test.use({ port: 18_099 });

test('every screen looks as before', async ({ page, daemon }) => {
  test.setTimeout(90_000);
  await daemon.setUp();
  await daemon.addMusic();
  await daemon.loadTrack();
  await plugInMicrophone(page);
  for (const width of ['phone', 'tablet', 'desktop'] as const) {
    await page.setViewportSize(WIDTHS[width]);
    for (const [name, address, heading] of screensAt(width)) {
      await test.step(`${name}, ${width}`, async () => {
        await page.goto(`/${address}`);
        await expect(page.getByRole('heading', { level: 1, name: heading })).toBeAttached();
        await expect.soft(page).toHaveScreenshot(`${name}-${width}.png`, {
          // The daemon's CPU, memory and running time.
          mask: [page.locator('.health__tile', { hasText: 'Daemon' })],
        });
      });
    }
  }
});

test.describe('with a newer version out', () => {
  test.use({ newer: '99.0.0' });

  test('the notice looks as before', async ({ page, daemon }) => {
    await daemon.setUp();
    await daemon.post('/updates/check');
    for (const width of ['phone', 'desktop'] as const) {
      await page.setViewportSize(WIDTHS[width]);
      await page.goto('/#/sound');
      await expect(page.getByText('Audio Ninja 99.0.0 is out.')).toBeVisible();
      await expect.soft(page).toHaveScreenshot(`update-notice-${width}.png`);
    }
  });
});
