/** The Android app's camera, as far as a browser has one. `e2e-android/` does it on a phone. */
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname } from 'node:path';

import { expect, test } from './daemon';

/** Where the Android app has its page: a daemon lets it in. */
const APP = 'http://tauri.localhost';

test.use({ remote: true });

test('the code in Settings connects a phone that scans it', async ({
  page,
  daemon,
  playwright,
}, testInfo) => {
  test.skip(daemon.networkAddress === null, 'this computer has no network');
  await daemon.setUp('stereo');
  await page.goto('/#/settings/access');
  const access = page.getByRole('region', { name: 'Phones and other computers' });
  await expect(access.getByRole('img')).toHaveCount(0);
  await access.getByRole('button', { name: 'Show the code' }).click();
  await expect(access.getByText(daemon.code)).toBeVisible();

  // What a camera sees: the code from the screen, on something grey.
  const code = await access
    .getByRole('img', { name: 'QR code for the Android app' })
    .evaluate((svg) => svg.outerHTML);
  const paper = await page.context().newPage();
  await paper.setViewportSize({ width: 1280, height: 720 });
  await paper.setContent(
    `<body style="margin:0;height:100vh;display:grid;place-items:center;background:#777">
      <div style="width:380px;rotate:7deg">${code}</div></body>`,
  );
  const film = testInfo.outputPath('camera.mjpeg');
  mkdirSync(dirname(film), { recursive: true });
  writeFileSync(film, await paper.screenshot({ type: 'jpeg', quality: 80 }));
  await paper.close();

  const phone = await playwright.chromium.launch({
    args: [
      '--use-fake-ui-for-media-stream',
      '--use-fake-device-for-media-stream',
      `--use-file-for-fake-video-capture=${film}`,
    ],
  });
  try {
    const app = await phone.newPage({
      viewport: { width: 390, height: 844 },
      // Chromium asks before a page may reach the home network. The WebView leaves that to Android.
      permissions: ['camera', 'local-network-access'],
    });
    app.on('console', (message) => {
      console.log('phone:', message.text(), message.location().url);
    });
    await app.route(`${APP}/**`, async (route) => {
      const { pathname } = new URL(route.request().url());
      await route.fulfill({ response: await route.fetch({ url: daemon.address + pathname }) });
    });
    await app.addInitScript(() => {
      const kept: Record<string, string> = {};
      Object.assign(window, {
        AudioNinjaAndroid: {
          paint: () => undefined,
          keep: (name: string, text: string) => Boolean((kept[name] = text)),
          recall: (name: string) => kept[name] ?? '',
          network: () => 'ok',
          found: () => '[]',
        },
      });
    });
    await app.goto(APP);
    await app.getByRole('button', { name: 'Scan the code' }).click();
    try {
      await expect(app.getByRole('navigation', { name: 'Views' })).toBeVisible();
    } catch (error) {
      console.log(
        'TEMPORARY',
        await app.locator('body').innerText(),
        await app.evaluate(() => {
          const v = document.querySelector('video');
          return [isSecureContext, v?.videoWidth, v?.videoHeight, v?.readyState];
        }),
      );
      throw error;
    }
    await expect(app.getByRole('link', { name: /, connected ?\. Choose a daemon/ })).toBeVisible();
    expect(await app.evaluate(() => JSON.stringify({ ...localStorage }))).not.toContain(
      daemon.code,
    );
  } finally {
    await phone.close();
  }
});
