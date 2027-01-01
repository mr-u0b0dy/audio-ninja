/** The phone as a speaker: PhoneSpeaker.kt and crates/android/src/speaker.rs. */
import { expect } from '../e2e/daemon';
import type { Phone } from './phone';
import { APP } from './phone';
import { test } from './test';

test.use({ speakers: true });

/** A phone is let go some seconds after it has gone without a word. */
const GONE = { timeout: 30_000 };
/** How far from in time an emulator may be, whose sound goes nowhere and whose clock stutters. */
const IN_TIME_MS = 40;

const moment = (ms = 4000) => new Promise((done) => setTimeout(done, ms));

test('plays the room itself, in time, for as long as it should', async ({
  phone,
  daemon,
}, testInfo) => {
  test.setTimeout(420_000);
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp();
  await daemon.addMusic();
  const api = await phone.api();
  // The oldest emulator's WebView can't show the app, but has what the app's page calls.
  const hasPage = api >= 30;
  if (api >= 37) await phone.shell(`pm grant ${APP} android.permission.ACCESS_LOCAL_NETWORK`);
  await phone.dark(false);
  await phone.launch();
  if (!hasPage) await phone.press(/^OK$/i);
  await expect(async () => {
    const kept = JSON.stringify({ address, token: daemon.code });
    const keep = `AudioNinjaAndroid.keep('audio-ninja.daemon', ${JSON.stringify(kept)})`;
    expect(await phone.evaluate(`location.reload(); ${keep}`)).toBe('true');
  }).toPass();

  const state = async () => (await phone.speaker()).state;
  const transport = async () => (await daemon.get('/transport/playback-status')).transport_state;
  const roomVolume = async () => (await daemon.get('/processing')).volume_db;
  const listeners = async () => ((await daemon.get('/sinks')).listeners ?? []).map((l) => l.mode);
  /** From its start: it lasts two minutes, and an emulator can be slow. */
  const music = async () => {
    await daemon.post('/library/queue', { path: 'music/Demo', play: true });
    await expect.poll(transport).toBe('Playing');
  };
  const playAs = async (role: string, mode: string) => {
    if (!hasPage) {
      const wish = { address, port: daemon.port + 1000, mode, speaker: 'Front left' };
      await phone.evaluate(
        `String(AudioNinjaAndroid.playHere(${JSON.stringify(JSON.stringify(wish))}))`,
      );
      return;
    }
    const page = await phone.page();
    await page
      .getByRole('navigation', { name: 'Views' })
      .getByRole('link', { name: 'Room', exact: true })
      .click();
    const here = page.getByRole('region', { name: 'This phone' });
    await here.getByRole('radio', { name: role }).check();
    await phone.picture(`speaker-${mode.replace(':', '-')}`);
    await here.getByRole('button', { name: 'Play on this phone' }).click();
  };

  await test.step('as headphones, once its notification may show', async () => {
    expect(await state()).toBe('off');
    await playAs('Headphones', 'binaural');
    if (api >= 33) await phone.press(/^Allow$/i);
    await expect.poll(state).toBe('waiting');
    await expect.poll(listeners).toEqual(['binaural']);
    await expect.poll(() => phone.notices()).toContain('Playing as headphones');
  });

  await test.step('it plays what the room plays, in time', async () => {
    await music();
    await expect.poll(state).toBe('playing');
    const errors: number[] = [];
    await expect(async () => {
      const now = await phone.speaker();
      errors.push(now.sync_error_ms ?? NaN);
      expect(now.peak).toBeGreaterThan(0);
      expect(Math.abs(now.sync_error_ms ?? NaN)).toBeLessThan(IN_TIME_MS);
    }).toPass({ timeout: 40_000 });
    await moment();
    const now = JSON.stringify({ errors, ...(await phone.speaker()) });
    testInfo.annotations.push({ type: 'in time', description: now });
    process.stdout.write(`Android ${api}: ${now}\n`);
    if (hasPage) {
      const page = await phone.page();
      const here = page.getByRole('region', { name: 'This phone' });
      await expect(here.getByRole('status')).toHaveText('In time with the room.');
      await expect(page.getByRole('region', { name: 'Headphones' })).toContainText('Headphone mix');
      await phone.picture('speaker-playing');
    }
  });

  await test.step('the room is told how full the phone is', async () => {
    const battery = async () => {
      const [found] = Object.values((await daemon.get('/sinks/active')).batteries ?? {});
      return found && { percent: found.percent, charging: found.charging };
    };
    // An emulated phone's battery is as full as one says.
    await phone.battery(64, true);
    await expect.poll(battery).toEqual({ percent: 64, charging: true });
    await phone.battery(18, false);
    await expect.poll(battery).toEqual({ percent: 18, charging: false });
    if (hasPage) {
      const page = await phone.page();
      const row = page.getByRole('region', { name: 'Headphones' });
      await expect(row).toContainText('charge soon');
      await phone.picture('speaker-battery');
    }
    await phone.battery(null);
  });

  await test.step("the volume keys are for the phone, and headphones' buttons for the room", async () => {
    await music();
    const [room, own] = [await roomVolume(), await phone.ownVolume()];
    await phone.key('VOLUME_DOWN');
    await expect.poll(() => phone.ownVolume()).toBe(own - 1);
    await phone.key('MEDIA_PAUSE');
    await expect.poll(transport).toBe('Paused');
    await expect.poll(state).toBe('waiting');
    await phone.key('MEDIA_PLAY');
    await expect.poll(state).toBe('playing');
    expect(await roomVolume()).toBe(room);
  });

  await test.step('it plays on in the dark', async () => {
    await music();
    await phone.screenOff();
    const before = await phone.speaker();
    await moment(15_000);
    const after = await phone.speaker();
    expect(after.state).toBe('playing');
    // A packet has 10 or 20 ms.
    expect((after.packets ?? 0) - (before.packets ?? 0)).toBeGreaterThan(600);
    await phone.key('WAKEUP');
    await phone.shell('wm dismiss-keyguard');
  });

  await test.step('Stop in its notification ends that, and nothing else', async () => {
    await music();
    await phone.key('HOME');
    await expect.poll(() => phone.isInFront()).toBe(false);
    await expect(async () => {
      // The progress bar of the music hides from the test what else is there. But when the music
      // goes on, Android may sort the notifications anew, and the button is somewhere else.
      await daemon.post('/transport/pause');
      const stop = await stopInNotification(phone);
      await daemon.post('/transport/play');
      await expect.poll(state).toBe('playing');
      await phone.tapAt(stop);
      await expect.poll(state, { timeout: 8_000 }).toBe('off');
    }).toPass({ timeout: 120_000 });
    await expect.poll(listeners).toEqual([]);
    expect(await phone.notices()).not.toContain('Playing as headphones');
    expect(await transport()).toBe('Playing');
    await phone.shell('cmd statusbar collapse');
    await phone.launch();
    const [room, own] = [await roomVolume(), await phone.ownVolume()];
    await expect.poll(() => phone.isInFront()).toBe(true);
    await phone.key('VOLUME_DOWN');
    await expect.poll(roomVolume).toBe(room - 2);
    expect(await phone.ownVolume()).toBe(own);
  });

  await test.step('as one speaker', async () => {
    await music();
    await playAs('One speaker of the room', 'channel:FL');
    await expect.poll(state).toBe('playing');
    await expect.poll(listeners).toEqual(['channel:FL']);
    await expect.poll(() => phone.notices()).toContain('Playing as Front left');
  });

  // Here, because Android then says for a long time that a call was missed.
  await test.step('it is silent while someone calls, and goes on afterwards', async () => {
    phone.call();
    await expect.poll(async () => (await phone.speaker()).muted).toBe(true);
    phone.hangUp();
    await expect.poll(async () => (await phone.speaker()).muted).toBe(false);
    expect(await transport()).toBe('Playing');
  });

  await test.step('it stops when headphones are unplugged', async () => {
    await phone.unplug();
    await expect.poll(async () => (await phone.speaker()).why).toBe('unplugged');
    await expect.poll(listeners).toEqual([]);
  });

  await test.step('no file has the code in it', async () => {
    expect(await phone.filesWith(daemon.code)).toBe('');
  });

  await test.step('in stereo, until the app is swiped away', async () => {
    await music();
    await playAs('Stereo', 'stereo_zone');
    await expect.poll(state).toBe('playing');
    await expect.poll(() => phone.notices()).toContain('Playing in stereo');
    await phone.swipeAway();
    await expect.poll(listeners, GONE).toEqual([]);
    await expect.poll(() => phone.notices()).toEqual([]);
    expect(await transport()).toBe('Playing');
  });
});

/** Where its button is, which only shows on the whole notification. */
async function stopInNotification(phone: Phone): Promise<[number, number]> {
  await phone.shell('cmd statusbar expand-notifications');
  await moment();
  await phone.picture('speaker-notification');
  let stop: [number, number] = [0, 0];
  await expect(async () => {
    try {
      stop = await phone.place(/^Stop$/);
    } catch (error) {
      // Below what else is there, or not whole.
      await phone.place(/^Expand$/).then(
        (place) => phone.tapAt(place),
        () => phone.scroll(),
      );
      throw error;
    }
  }).toPass({ timeout: 60_000 });
  return stop;
}
