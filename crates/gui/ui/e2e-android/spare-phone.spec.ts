/** A spare phone that stays a speaker: Permanent.kt, and PhoneSpeaker.kt for good. */
import { expect } from '../e2e/daemon';
import { APP } from './phone';
import { test } from './test';

test.use({ speakers: true });

/** An emulator has to start, and the app on it. */
const STARTED = { timeout: 120_000 };
/** The speaker notices after 10 s that nobody answers, and Android takes a while to have Wi-Fi. */
const BACK = { timeout: 90_000 };
const TAP = 'Tap to play as a speaker again';

const moment = (ms = 4000) => new Promise((done) => setTimeout(done, ms));

test('stays a speaker, whatever happens', async ({ phone, daemon }) => {
  test.setTimeout(900_000);
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp();
  await daemon.addMusic();
  const api = await phone.api();
  // The oldest emulator's WebView can't show the app, but has what the app's page calls.
  const hasPage = api >= 30;
  const opens = api >= 35;
  if (api >= 37) await phone.shell(`pm grant ${APP} android.permission.ACCESS_LOCAL_NETWORK`);
  await phone.dark(false);
  await phone.launch();
  if (!hasPage) await phone.press(/^OK$/i);
  await expect(async () => {
    const kept = JSON.stringify({ address, token: daemon.code });
    const keep = `AudioNinjaAndroid.keep('audio-ninja.daemon', ${JSON.stringify(kept)})`;
    expect(await phone.evaluate(`location.reload(); ${keep}`)).toBe('true');
  }).toPass();

  const transport = async () => (await daemon.get('/transport/playback-status')).transport_state;
  /** What the daemon has of it, which needs no window of the app. */
  const listeners = async () =>
    ((await daemon.get('/sinks')).listeners ?? []).map((l) => `${l.name}: ${l.mode}`);
  const SHELF = ['Shelf: channel:FL'];
  /** From its start: it lasts two minutes, and an emulator can be slow. */
  const music = async () => {
    await daemon.post('/library/queue', { path: 'music/Demo', play: true });
    await expect.poll(transport).toBe('Playing');
  };
  /** By its notification, which changes with what it does. */
  const plays = async (limit: { timeout: number }) => {
    await expect.poll(listeners, limit).toEqual(SHELF);
    await music();
    await expect.poll(() => phone.noticeTexts(), BACK).toContain('In time with the room');
  };
  const staying = async () =>
    JSON.parse(await phone.evaluate('AudioNinjaAndroid.staying()')) as Record<string, unknown>;

  await test.step('it is set up, with what Android has to allow', async () => {
    expect(await staying()).toMatchObject({ on: false, starts_by_itself: !opens, locked: false });
    if (hasPage) {
      const page = await phone.page();
      const views = page.getByRole('navigation', { name: 'Views' });
      await views.getByRole('link', { name: 'Room', exact: true }).click();
      await page.getByRole('link', { name: 'stay a speaker' }).click();
      await page.getByRole('combobox', { name: 'It plays' }).selectOption('Front left');
      await page.getByRole('textbox', { name: 'Name' }).fill('Shelf');
      await page.getByRole('button', { name: 'Allow it' }).click();
      await phone.press(/^Allow$/i);
      await expect(page.getByRole('button', { name: 'Allow it' })).toHaveCount(0);
      await phone.picture('spare-phone');
      await page.getByRole('button', { name: 'Make it a speaker' }).click();
    } else {
      await phone.evaluate('String(AudioNinjaAndroid.allowInTheDark())');
      await phone.press(/^Allow$/i);
      const port = daemon.port + 1000;
      const wish = { address, port, mode: 'channel:FL', speaker: 'Front left', name: 'Shelf' };
      const text = JSON.stringify(JSON.stringify(wish));
      await phone.evaluate(`String(AudioNinjaAndroid.stay(${text}))`);
    }
    if (api >= 33) await phone.press(/^Allow$/i);
    await expect.poll(async () => (await staying()).runs_in_the_dark).toBe(true);
    await plays(BACK);
    expect(await phone.notices()).toContain('Playing as Front left');
    if (hasPage) {
      const page = await phone.page();
      await expect(page.getByRole('heading', { level: 1, name: 'Front left' })).toBeVisible();
      await expect(page.getByRole('status').first()).toHaveText('In time with the room.');
      await expect(page.getByRole('navigation')).toHaveCount(0);
      await phone.picture('spare-phone-speaker');
    }
  });

  await test.step('it goes on when headphones are unplugged', async () => {
    await phone.unplug();
    await moment();
    expect((await phone.speaker()).state).toBe('playing');
  });

  await test.step('it comes back when the Wi-Fi does', async () => {
    await phone.flightMode(true);
    await expect.poll(listeners, BACK).toEqual([]);
    await expect.poll(async () => (await phone.speaker()).state).toBe('connecting');
    if (hasPage) {
      const page = await phone.page();
      await expect(page.getByRole('status').first()).toContainText('No Wi-Fi.');
    }
    // Longer than it takes to start again by itself once.
    await moment(20_000);
    await phone.flightMode(false);
    await plays(BACK);
  });

  await test.step('it comes back when the computer does', async () => {
    await daemon.halt();
    await expect.poll(async () => (await phone.speaker()).state, BACK).toBe('connecting');
    await moment(15_000);
    await daemon.run();
    await plays(BACK);
  });

  await test.step('it plays on while the phone sleeps', async () => {
    await music();
    await phone.screenOff();
    await phone.doze(true);
    expect(await phone.shell('dumpsys deviceidle get deep')).toContain('IDLE');
    const before = await phone.speaker();
    await moment(15_000);
    const after = await phone.speaker();
    expect(after.state).toBe('playing');
    // A packet has 10 or 20 ms.
    expect((after.packets ?? 0) - (before.packets ?? 0)).toBeGreaterThan(600);
    await phone.doze(false);
    await phone.key('WAKEUP');
  });

  await test.step('it comes back when Android ends the app', async () => {
    // In front, Android would open it again.
    await phone.key('HOME');
    await expect.poll(() => phone.isInFront()).toBe(false);
    const before = (await phone.shell(`pidof ${APP}`)).trim();
    await phone.shell(`kill -9 ${before}`);
    await expect.poll(async () => (await phone.shell(`pidof ${APP}`)).trim(), STARTED).not.toBe('');
    expect((await phone.shell(`pidof ${APP}`)).trim()).not.toBe(before);
    await plays(STARTED);
    expect(await phone.notices()).not.toContain(TAP);
    expect(await phone.silenced()).toEqual([]);
  });

  if (opens) {
    await test.step('after a restart it asks for a tap, if it may not open itself', async () => {
      await phone.restart();
      await expect.poll(() => phone.notices(), STARTED).toContain(TAP);
      expect(await listeners()).toEqual([]);
      await phone.shell('cmd statusbar expand-notifications');
      await phone.press(new RegExp(`^${TAP}$`));
      await plays(STARTED);
      expect(await phone.silenced()).toEqual([]);
      // What someone would press on the page that the app opens.
      await phone.shell(`appops set ${APP} SYSTEM_ALERT_WINDOW allow`);
      // Android itself does that some seconds later.
      await phone.shell('cmd appops write-settings');
      await expect.poll(async () => (await staying()).starts_by_itself).toBe(true);
    });
  }

  await test.step('after a restart it plays with nobody near it', async () => {
    await phone.restart();
    const may = (await phone.shell(`appops get ${APP} SYSTEM_ALERT_WINDOW`)).trim();
    process.stdout.write(`Android ${api}, after a restart: ${may}\n`);
    await plays(STARTED);
    expect(await phone.notices()).not.toContain(TAP);
    expect(await phone.silenced()).toEqual([]);
    await phone.picture('spare-phone-restarted');
    await moment();
    expect(await listeners()).toEqual(SHELF);
  });

  await test.step('opening the app then changes nothing', async () => {
    // Someone who opens it has swiped the lock screen of the restart away. Left there, it can come
    // over the app late, and then the page draws nothing more.
    await phone.shell('wm dismiss-keyguard');
    await phone.launch();
    await expect.poll(() => phone.isInFront()).toBe(true);
    if (!hasPage) await phone.press(/^OK$/i);
    await plays(BACK);
    const now = JSON.stringify(await phone.speaker());
    process.stdout.write(`Android ${api}, after a restart: ${now}\n`);
    expect(await phone.filesWith(daemon.code)).toBe('');
  });

  await test.step('holding the button ends it, and it stays ended', async () => {
    if (hasPage) {
      const page = await phone.page();
      const button = page.getByRole('button', { name: 'Hold to stop being a speaker' });
      await button.click();
      await expect(page.getByText('Hold it for two seconds.')).toBeVisible();
      expect((await staying()).on).toBe(true);
      await button.click({ delay: 2500 });
      await expect(page.getByRole('navigation', { name: 'Views' })).toBeVisible();
    } else {
      await phone.evaluate('String(AudioNinjaAndroid.leave())');
    }
    await expect.poll(listeners, BACK).toEqual([]);
    expect(await phone.notices()).not.toContain('Playing as Front left');
    expect((await staying()).on).toBe(false);
  });
});
