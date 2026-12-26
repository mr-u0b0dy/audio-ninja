import { seriousProblems } from './axe';
import { expect, plugInMicrophone, test } from './daemon';
import { WIDTHS, screensAt } from './views';

// The tablet has the desktop's screens with a narrower rail.
for (const width of ['phone', 'desktop'] as const) {
  for (const colorScheme of ['light', 'dark'] as const) {
    test.describe(`${width}, ${colorScheme}`, () => {
      test.use({ viewport: WIDTHS[width], colorScheme });

      test('no serious problem on any screen', async ({ page, daemon }) => {
        await daemon.setUp();
        await daemon.addMusic();
        await daemon.loadTrack();
        await plugInMicrophone(page);
        await page.goto('/');
        for (const [name, address, heading] of screensAt(width)) {
          await test.step(name, async () => {
            await page.goto(`/${address}`);
            await expect(page.getByRole('heading', { level: 1, name: heading })).toBeAttached();
            if (name === 'edit-layout') await page.locator('[data-speaker="FL"]').click();
            if (name === 'sources') {
              await page.getByRole('button', { name: /^Open Music,/ }).click();
              await page.getByRole('button', { name: /^Open Demo,/ }).click();
              await expect(page.getByRole('button', { name: 'Play all in Demo' })).toBeVisible();
            }
            expect.soft(await seriousProblems(page), name).toEqual([]);
          });
        }
      });
    });
  }
}
