import { chromium, expect, test } from '@playwright/test';
import lighthouse from 'lighthouse';

const PORT = 9333;

/** The least each page may score for speed. The API reference is several times longer than any other page. */
const pages = { '': 95, 'reference/configuration/': 95, 'api/reference/': 85 };

for (const [address, speed] of Object.entries(pages)) {
  for (const theme of ['light', 'dark']) {
    test(`/${address} is fast and accessible in Lighthouse, ${theme}`, async ({ baseURL }) => {
      test.setTimeout(120_000);
      const url = new URL(address, baseURL).href;
      const browser = await chromium.launchPersistentContext('', {
        args: [`--remote-debugging-port=${PORT}`],
      });
      try {
        // Lighthouse opens a tab of its own, so the theme goes where the site keeps a choice.
        const page = await browser.newPage();
        await page.goto(url);
        await page.evaluate((t) => localStorage.setItem('starlight-theme', t), theme);
        const result = await lighthouse(url, {
          port: PORT,
          disableStorageReset: true,
          onlyCategories: ['performance', 'accessibility'],
        });
        const { performance, accessibility } = result!.lhr.categories;
        const scores = { performance: performance!.score! * 100, accessibility: accessibility!.score! * 100 };
        console.log(`/${address} ${theme}: ${JSON.stringify(scores)}`);
        const low = Object.values(result!.lhr.audits)
          .filter((a) => a.score !== null && a.score < 0.9)
          .map((a) => `${a.id}: ${a.displayValue ?? a.title}`);
        expect(scores.accessibility, low.join('\n')).toBeGreaterThanOrEqual(95);
        expect(scores.performance, low.join('\n')).toBeGreaterThanOrEqual(speed);
      } finally {
        await browser.close();
      }
    });
  }
}
