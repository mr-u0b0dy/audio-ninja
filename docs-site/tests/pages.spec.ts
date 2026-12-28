import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import AxeBuilder from '@axe-core/playwright';
import { expect, test } from '@playwright/test';

const dist = join(import.meta.dirname, '../dist');
/** Every page Starlight made, as its address below the base. */
const pages = readdirSync(dist, { recursive: true, encoding: 'utf8' })
  .filter((file) => /(^|[\\/])index\.html$/.test(file))
  .map((file) => file.replaceAll('\\', '/').replace(/index\.html$/, ''))
  .filter((page) => !page.startsWith('design/mockups/'))
  .sort();

test.beforeEach(({ page }) => {
  page.on('pageerror', (error) => {
    throw error;
  });
});

for (const address of pages) {
  test(`/${address} is accessible in both themes and fits a phone`, async ({ page }) => {
    for (const colorScheme of ['light', 'dark'] as const) {
      await page.emulateMedia({ colorScheme });
      await page.goto(`./${address}`);
      await expect(page.locator('html')).toHaveAttribute('data-theme', colorScheme);
      // A script makes code that scrolls reachable by keyboard, a moment after the page is drawn.
      await page.waitForFunction(() =>
        [...document.querySelectorAll('pre')].every((e) => e.scrollWidth <= e.clientWidth || e.tabIndex === 0),
      );
      const { violations } = await new AxeBuilder({ page })
        .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
        .analyze();
      const problems = violations.flatMap(({ id, nodes }) =>
        nodes
          // Starlight's search button is named "Search" and also shows its shortcut.
          .filter(({ html }) => !(id === 'label-content-name-mismatch' && html.includes('data-open-modal')))
          .map(({ html, failureSummary }) => `${id}: ${html}\n${failureSummary}`),
      );
      expect.soft(problems, colorScheme).toEqual([]);
    }
    await page.setViewportSize({ width: 360, height: 740 });
    const wider = await page.evaluate(
      () => document.documentElement.scrollWidth - document.documentElement.clientWidth,
    );
    expect.soft(wider, 'pixels wider than the screen').toBeLessThanOrEqual(0);
  });
}

test('search finds a page', async ({ page }) => {
  await page.goto('./');
  await page.getByRole('button', { name: 'Search' }).click();
  await page.getByRole('dialog').getByRole('textbox').fill('bass management');
  await page.getByRole('dialog').getByRole('link', { name: 'Bass management' }).first().click();
  await expect(page).toHaveURL(/\/audio-ninja\/.+/);
});

test('an old address leads to the page and heading it was for', async ({ page }) => {
  const old = JSON.parse(readFileSync(join(import.meta.dirname, '../src/old-addresses.json'), 'utf8'));
  const { to, headings } = old['api/reference.html'];
  const [before, now] = Object.entries<string>(headings)[0]!;
  await page.goto(`./api/reference.html#${before}`);
  await expect(page).toHaveURL(new RegExp(`/audio-ninja/${to}#${now}$`));
});
