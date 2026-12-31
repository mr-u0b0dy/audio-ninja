/** The controls outside the app: Remote.kt and Controls.kt in crates/android. */
import { TRACK, expect } from '../e2e/daemon';
import { track } from './music';
import { APP } from './phone';
import { test } from './test';

const NOTIFICATION = new RegExp(`NotificationRecord\\(\\w+: pkg=${APP} `);
const SECOND = { title: 'Low water', artist: 'The Lowlands', cover: '2f6f4f' };

/** Android's own screens and messages take a while on an emulator. */
const moment = () => new Promise((done) => setTimeout(done, 4000));

test('plays, pauses, skips and changes the volume from outside the app', async ({
  phone,
  daemon,
}) => {
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp();
  await daemon.addMusic({ [`${SECOND.title}.flac`]: track(SECOND) });
  const api = await phone.api();
  if (api >= 37) await phone.shell(`pm grant ${APP} android.permission.ACCESS_LOCAL_NETWORK`);
  await phone.dark(false);
  await phone.launch();
  // The oldest emulator's WebView can't show the app, which says so. The controls don't need it.
  if (api < 30) await phone.press(/^OK$/i);

  const transport = async () => (await daemon.get('/transport/playback-status')).transport_state;
  const volume = async () => (await daemon.get('/processing')).volume_db;
  const state = async () => (await phone.session())?.state;
  const title = async () => (await phone.session())?.title;

  await test.step('there are none until something plays', async () => {
    const kept = JSON.stringify({ address, token: daemon.code });
    await expect(async () => {
      const keep = `AudioNinjaAndroid.keep('audio-ninja.daemon', ${JSON.stringify(kept)})`;
      expect(await phone.evaluate(`location.reload(); ${keep}`)).toBe('true');
    }).toPass();
    expect(await phone.session()).toBeNull();
    await daemon.post('/library/queue', { path: 'music/Demo', play: true });
    await expect.poll(title).toMatch(`${TRACK}, Music file`);
    await expect.poll(state).toBe('playing');
    // Without asking for the permission to show notifications, which media controls don't need.
    await expect.poll(() => phone.shell('dumpsys notification')).toMatch(NOTIFICATION);
  });

  await test.step('the volume keys are for the daemon while the app is in front', async () => {
    await expect.poll(volume).toBe(-20);
    await phone.key('VOLUME_DOWN');
    await phone.key('VOLUME_DOWN');
    await expect.poll(volume).toBe(-24);
    await expect.poll(async () => (await phone.session())?.volume).toBe(18);
    await phone.picture('volume');
  });

  await test.step("so are a keyboard's media keys, whatever has the focus", async () => {
    await phone.shell('input tap 300 1100');
    await phone.key('MEDIA_PAUSE');
    await expect.poll(state).toBe('paused');
    // Also while nothing plays.
    await phone.key('VOLUME_UP');
    await expect.poll(volume).toBe(-22);
    await phone.key('MEDIA_PLAY');
    await expect.poll(state).toBe('playing');
  });

  await test.step('the lock screen has them, and the volume keys work there', async () => {
    await phone.lock();
    // Its progress bar moves while something plays, and hides from the test what else is there.
    await daemon.post('/transport/pause');
    await expect.poll(state).toBe('paused');
    let play: [number, number] = [0, 0];
    let next = play;
    await expect(async () => {
      play = await phone.place(/^Play$/);
      next = await phone.place(/^Next/);
    }).toPass();
    await phone.picture('lock-screen');
    // On its lock screen Android ignores some presses, which it takes for those of a pocket: like
    // a person, press again.
    const press = (button: typeof play, works: () => Promise<void>) =>
      expect(async () => {
        await phone.tapAt(button);
        await works();
      }).toPass();
    await press(play, () => expect.poll(transport, { timeout: 5000 }).toBe('Playing'));
    await expect.poll(state).toBe('playing');
    // Now the same button pauses.
    await moment();
    await press(play, () => expect.poll(transport, { timeout: 5000 }).toBe('Paused'));
    await expect.poll(state).toBe('paused');
    await moment();
    await press(next, () => expect.poll(title, { timeout: 5000 }).toContain(SECOND.title));
    expect(await title()).toContain(SECOND.artist);
    await expect.poll(state).toBe('playing');
    await moment();
    await phone.picture('lock-screen-playing');
    await phone.key('VOLUME_DOWN');
    await expect.poll(volume).toBe(-24);
  });

  await test.step('paused and dark, they let go of the daemon until the screen is on', async () => {
    await daemon.post('/transport/pause');
    await expect.poll(state).toBe('paused');
    await phone.screenOff();
    await moment();
    await daemon.post('/transport/play');
    await moment();
    expect(await state()).toBe('paused');
    await phone.key('WAKEUP');
    await expect.poll(state).toBe('playing');
  });

  await test.step('they find the daemon again', async () => {
    await daemon.halt();
    await expect.poll(state, { timeout: 40_000 }).toBe('connecting');
    await daemon.run();
    await daemon.post('/queue/play');
    await expect.poll(state, { timeout: 40_000 }).toBe('playing');
  });

  await test.step('with the app behind the home screen, the notification has them', async () => {
    await phone.unlock();
    await phone.back();
    await expect.poll(() => phone.isInFront()).toBe(false);
    await daemon.post('/transport/pause');
    await expect.poll(state).toBe('paused');
    await phone.shell('cmd statusbar expand-notifications');
    await phone.press(/^Play$/);
    await expect.poll(transport).toBe('Playing');
    await moment();
    await phone.picture('notification');
    await phone.shell('cmd statusbar collapse');
  });

  await test.step('no file has the code in it', async () => {
    expect(await phone.filesWith(daemon.code)).toBe('');
  });

  await test.step('they go with the app', async () => {
    await phone.swipeAway();
    await expect.poll(() => phone.session()).toBeNull();
    await expect.poll(() => phone.shell('dumpsys notification')).not.toMatch(NOTIFICATION);
  });
});
