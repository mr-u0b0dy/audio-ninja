/**
 * Every screen as CI's Linux draws it, against the pictures in `screenshots/`. After a change that
 * is meant to show, take new ones as CONTRIBUTING.md says ("Screenshots of the app").
 */
import { seriousProblems } from './axe';
import { SONGS, expect, plugInMicrophone, test } from './daemon';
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

test('choosing a seat looks as before', async ({ page, daemon }) => {
  await daemon.setUp();
  await daemon.addMusic();
  await daemon.loadTrack();
  await daemon.post('/seats', { name: 'Armchair', right_m: -0.5, front_m: -0.2 });
  await daemon.post('/seats/current', { id: 'armchair' });
  for (const width of ['phone', 'desktop'] as const) {
    await page.setViewportSize(WIDTHS[width]);
    await page.goto('/');
    await expect(page.getByRole('button', { name: 'Armchair' })).toBeVisible();
    await expect.soft(page).toHaveScreenshot(`seat-${width}.png`);
    expect(await seriousProblems(page)).toEqual([]);
    await page.getByRole('button', { name: 'Change seat' }).click();
    await expect.soft(page).toHaveScreenshot(`seat-choose-${width}.png`);
    expect(await seriousProblems(page)).toEqual([]);
    await page.getByRole('button', { name: 'Cancel' }).click();
  }
});

test('the equalizer looks as before', async ({ page, daemon }) => {
  await daemon.setUp();
  const tone = { bass_db: 4, treble_db: -2, equalizer_db: [3, 2, 1, 0, 0, -2, -1, 0, 2, 4] };
  await daemon.post('/processing', { volume_db: -20, tone });
  for (const width of ['phone', 'desktop'] as const) {
    await page.setViewportSize(WIDTHS[width]);
    await page.goto('/#/sound');
    await page.reload();
    await page.getByText('Equalizer: set').click();
    await expect(page.getByRole('slider', { name: '16 kHz' })).toBeVisible();
    await page.mouse.move(0, 0);
    // On a phone it is longer than the screen.
    if (width === 'desktop') {
      const tone = page.getByRole('region', { name: 'Tone' });
      await expect.soft(tone).toHaveScreenshot('equalizer-desktop.png');
    }
    expect(await seriousProblems(page)).toEqual([]);
  }
});

test('the music library looks as before', async ({ page, daemon }) => {
  await daemon.setUp();
  await daemon.addMusic(SONGS);
  for (const width of ['phone', 'desktop'] as const) {
    await page.setViewportSize(WIDTHS[width]);
    await page.goto('/#/sources');
    // The same address again keeps what is open.
    await page.reload();
    const field = page.getByRole('searchbox', { name: 'Search your music' });
    await field.fill('low');
    await expect(page.getByText('1 artist, 1 album, 2 tracks')).toBeVisible();
    await field.blur();
    await expect.soft(page).toHaveScreenshot(`search-${width}.png`);
    await page.getByRole('button', { name: /^Open Tidal Lines,/ }).click();
    await expect(page.getByRole('heading', { name: 'Tidal Lines' })).toBeFocused();
    // Off the track that is now where the album was.
    await page.mouse.move(0, 0);
    await expect.soft(page).toHaveScreenshot(`album-${width}.png`);
    expect(await seriousProblems(page)).toEqual([]);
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

test.describe('in the Android app', () => {
  test.use({ speakers: true });

  test('the phone as a microphone looks as before', async ({ page, daemon }) => {
    await daemon.setUp('stereo');
    await page.addInitScript((address) => {
      let state = 'off';
      Object.assign(window, {
        AudioNinjaAndroid: {
          paint: () => undefined,
          keep: () => true,
          recall: (name: string) =>
            name === 'audio-ninja.daemon' ? JSON.stringify({ address, token: null }) : '',
          network: () => 'ok',
          found: () => '[]',
          listen: () => {
            state = 'ready';
          },
          stopListening: () => undefined,
          microphone: () => JSON.stringify({ state, id: 'phone-1', ended: 0 }),
        },
      });
    }, daemon.address);
    await page.setViewportSize(WIDTHS.phone);
    await page.goto('/#/calibrate');
    const microphone = page.getByRole('region', { name: 'Microphone' });
    await expect.soft(microphone).toHaveScreenshot('phone-microphone.png');
    await page.getByRole('button', { name: 'Start measuring' }).click();
    const wait = page.locator('.calibrate-note');
    await expect(wait).toContainText('step back');
    await expect
      .soft(wait)
      .toHaveScreenshot('phone-microphone-wait.png', { mask: [wait.getByRole('timer')] });
    expect(await seriousProblems(page)).toEqual([]);
  });

  test('the phone as a speaker looks as before', async ({ page, daemon }) => {
    await daemon.setUp();
    await page.addInitScript((address) => {
      let now: object = { state: 'off' };
      Object.assign(window, {
        AudioNinjaAndroid: {
          paint: () => undefined,
          keep: () => true,
          recall: (name: string) =>
            name === 'audio-ninja.daemon' ? JSON.stringify({ address, token: null }) : '',
          network: () => 'ok',
          found: () => '[]',
          playHere: (wish: string) => {
            now = { ...JSON.parse(wish), state: 'playing', output: 'bluetooth', latency_ms: 200 };
          },
          stopHere: () => undefined,
          speaker: () => JSON.stringify(now),
        },
      });
    }, daemon.address);
    await page.setViewportSize(WIDTHS.phone);
    await page.goto('/#/room');
    const here = page.getByRole('region', { name: 'This phone' });
    await here.getByRole('radio', { name: 'One speaker of the room' }).check();
    await expect.soft(here).toHaveScreenshot('this-phone.png');
    expect(await seriousProblems(page)).toEqual([]);
    await here.getByRole('button', { name: 'Play on this phone' }).click();
    await expect(here.getByRole('status')).toHaveText('In time with the room.');
    await expect.soft(here).toHaveScreenshot('this-phone-playing.png');
    expect(await seriousProblems(page)).toEqual([]);
  });

  test('a spare phone that stays a speaker looks as before', async ({ page, daemon }) => {
    await daemon.setUp();
    await page.addInitScript((address) => {
      const stay = { on: false, name: 'Old phone', locked: false, charging: false };
      Object.assign(window, {
        AudioNinjaAndroid: {
          paint: () => undefined,
          keep: () => true,
          recall: (name: string) =>
            name === 'audio-ninja.daemon' ? JSON.stringify({ address, token: null }) : '',
          network: () => 'ok',
          found: () => '[]',
          speaker: () => JSON.stringify({ state: stay.on ? 'playing' : 'off' }),
          staying: () =>
            JSON.stringify({ ...stay, runs_in_the_dark: stay.on, starts_by_itself: stay.on }),
          stay: (wish: string) => Object.assign(stay, JSON.parse(wish), { on: true }) as object,
        },
      });
    }, daemon.address);
    await page.setViewportSize({ width: WIDTHS.phone.width, height: 1260 });
    await page.goto('/#/room/spare-phone');
    const start = page.getByRole('button', { name: 'Make it a speaker' });
    await expect(start).toBeEnabled();
    await expect.soft(page).toHaveScreenshot('spare-phone.png');
    expect(await seriousProblems(page)).toEqual([]);
    await start.click();
    await page.setViewportSize(WIDTHS.phone);
    await expect(page.getByRole('status').first()).toHaveText('In time with the room.');
    await expect.soft(page).toHaveScreenshot('spare-phone-speaker.png');
    expect(await seriousProblems(page)).toEqual([]);
  });
});
