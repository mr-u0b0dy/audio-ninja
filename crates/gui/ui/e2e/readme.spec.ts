/**
 * The pictures of the app in the README, taken from the app itself while it plays. The music, its
 * names and its cover are made up here. They are not a test, so only
 *
 *   README_PICTURES=1 npx playwright test readme
 *
 * takes them, into `assets/github/`. It needs `ffmpeg`, and builds as `make ui-e2e` makes them.
 */
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { networkInterfaces, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import type { Browser, Page } from '@playwright/test';

import type { Schemas } from '../src/api/client';
import { expect, test } from './daemon';
import type { Daemon } from './daemon';

const FOLDER = fileURLToPath(new URL('../../../../assets/github/', import.meta.url));

const ARTIST = 'Saltmarsh Radio Club';
const TITLE = 'Slow Tide';
/** The next ones: only their names show. */
const NEXT = ['Lighthouse Keeping', 'Gulls at Four', 'Paper Boats'];

/** How loud each channel of the track is, in the order of a FLAC file's. */
const CHANNELS = [0.5, 0.36, 0.24, 0.45, 0.03, 0.06, 0.1, 0.045];

/** What someone at home would see, wherever this runs: the usual port and a usual address. */
const HOME = '192.168.1.20';
const OWN = Object.values(networkInterfaces())
  .flat()
  .find((a) => a?.family === 'IPv4' && !a.internal)?.address;

test.skip(!process.env.README_PICTURES, 'only when asked for');
test.use({
  port: 8080,
  remote: true,
  deviceScaleFactor: 2,
  // The glow of a speaker shows its level only with motion.
  contextOptions: { reducedMotion: 'no-preference' },
  launchOptions: { args: [`--host-resolver-rules=MAP ${HOME} ${OWN ?? HOME}`] },
});

test('pictures for the README', async ({ page, daemon, browser }) => {
  test.setTimeout(120_000);
  test.skip(OWN === undefined, 'this computer has no network');
  await daemon.post('/sinks/default', { sink_id: 'null:8' });
  const room = (await daemon.post('/layouts', {
    name: 'Living room',
    preset: '7.1',
  })) as Schemas['SavedLayout'];
  await daemon.post(`/layouts/${room.id}/activate` as '/layouts/{id}/activate');
  await daemon.addMusic(await album(browser));
  for (const title of [TITLE, ...NEXT]) {
    await daemon.post('/library/queue', {
      path: `music/Demo/${title}.flac`,
      play: title === TITLE,
    });
  }

  const phone = await browser.newContext({
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 2,
    hasTouch: true,
    isMobile: true,
    reducedMotion: 'no-preference',
  });
  const second = await phone.newPage();
  await second.goto(`http://${HOME}:8080/`);
  await second.getByRole('textbox', { name: 'Code' }).fill(daemon.code);
  await second.getByRole('button', { name: 'Connect' }).tap();
  await expect(second.getByRole('heading', { level: 1, name: TITLE })).toBeVisible();

  await page.setViewportSize({ width: 1280, height: 760 });
  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1, name: TITLE })).toBeVisible();
  await page.getByRole('slider', { name: 'Volume' }).fill('-8');
  await page.getByRole('slider', { name: 'Volume' }).blur();

  for (const theme of ['light', 'dark'] as const) {
    await take(page, `app-${theme}`, theme, daemon);
    await take(second, `phone-playing-${theme}`, theme, daemon);
    await second.goto(`http://${HOME}:8080/#/room/edit`);
    await second.locator('[data-speaker="FR"]').tap();
    await expect(second.getByRole('textbox', { name: 'Angle' })).toBeVisible();
    await take(second, `phone-room-${theme}`, theme, daemon);
    await second.goto(`http://${HOME}:8080/#/`);
    await expect(second.getByRole('heading', { level: 1, name: TITLE })).toBeVisible();
  }
  await phone.close();
});

/** 1:23 into the track, with its cover, and the speakers lit. */
async function take(
  page: Page,
  name: string,
  theme: 'light' | 'dark',
  daemon: Daemon,
): Promise<void> {
  await page.emulateMedia({ colorScheme: theme });
  await daemon.post('/transport/seek', { position: 82 * 48_000 });
  await page.waitForTimeout(1500);
  await page.screenshot({ path: join(FOLDER, `${name}.png`) });
}

/** The track that plays, almost four minutes of steady tones, and short ones to follow it. */
async function album(browser: Browser): Promise<Record<string, Buffer>> {
  const folder = mkdtempSync(join(tmpdir(), 'audio-ninja-readme-'));
  const cover = join(folder, 'cover.png');
  const page = await browser.newPage({ viewport: { width: 600, height: 600 } });
  await page.setContent(COVER);
  await page.screenshot({ path: cover });
  await page.close();

  const tones = CHANNELS.map((gain, i) => `${gain}*sin(2*PI*${i === 3 ? 50 : 220 + 55 * i}*t)`);
  const files = [TITLE, ...NEXT].map((title, i): [string, Buffer] => {
    const file = join(folder, `${title}.flac`);
    const sound = `aevalsrc=${tones.join('|')}:c=7.1:s=48000:d=${i === 0 ? 227 : 2}`;
    execFileSync('ffmpeg', [
      ...['-v', 'error', '-f', 'lavfi', '-i', sound, '-i', cover, '-map', '0', '-map', '1'],
      ...['-sample_fmt', 's16', '-c:v', 'copy', '-disposition:v', 'attached_pic'],
      ...['-metadata', `title=${title}`, '-metadata', `artist=${ARTIST}`, file],
    ]);
    return [`${title}.flac`, readFileSync(file)];
  });
  rmSync(folder, { recursive: true });
  return Object.fromEntries(files);
}

/** A low sun over the water. */
const COVER = `<style>body{margin:0}svg{display:block}</style>
<svg width="600" height="600" viewBox="0 0 600 600">
  <rect width="600" height="600" fill="#f2c46d"/>
  <circle cx="300" cy="310" r="170" fill="#d9482b"/>
  ${[0, 1, 2, 3, 4]
    .map((i) => {
      const y = 330 + i * 56;
      const fill = ['#2f7f86', '#256a73', '#1c5561', '#14414e', '#0d2f3b'][i] ?? '';
      const from = -120 + (i % 2) * 60;
      return `<path fill="${fill}" d="M${from} ${y}${' q30 -30 60 0 t60 0'.repeat(8)} V600 H${from}Z"/>`;
    })
    .join('')}
</svg>`;
