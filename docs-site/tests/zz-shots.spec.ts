import { test } from '@playwright/test';
for (const [name, path, w, scheme] of [['home-light','',1280,'light'],['home-dark','',1280,'dark'],['stub','speakers/le-audio/',1280,'light'],['install','get-started/install/',1280,'light']] as const)
  test(`shot ${name}`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.setViewportSize({ width: w, height: 900 });
    await page.goto(`./${path}`);
    for (const img of await page.locator('img').all()) await img.scrollIntoViewIfNeeded().catch(() => {});
    await page.waitForTimeout(300);
    const b = (await page.screenshot({ fullPage: name.startsWith('home'), type: 'jpeg', quality: 45 })).toString('base64');
    for (let i = 0; i < b.length; i += 4000) console.log(`SHOT ${name} ${b.slice(i, i + 4000)}`);
  });
