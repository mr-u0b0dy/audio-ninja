/** The controls outside the app: Remote.kt and Controls.kt in crates/android. */
import { TRACK, expect } from '../e2e/daemon';
import { track } from './music';
import { APP } from './phone';
import { test } from './test';

const NOTIFICATION = new RegExp(`NotificationRecord\\(\\w+: pkg=${APP} `);
const SECOND = { title: 'Low water', artist: 'The Lowlands', cover: '2f6f4f' };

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

  await test.step('so are the media keys, whatever has the focus', async () => {
    await phone.shell('input tap 700 1440');
    await phone.key('MEDIA_PAUSE');
    await expect.poll(state).toBe('paused');
    // Also while nothing plays.
    await phone.key('VOLUME_UP');
    await expect.poll(volume).toBe(-22);
    await phone.key('MEDIA_PLAY');
    await expect.poll(state).toBe('playing');
  });

  await test.step("the lock screen has them, and a headset's buttons work", async () => {
    await phone.lock();
    await phone.key('MEDIA_NEXT');
    await expect.poll(title).toMatch(`${SECOND.title}, ${SECOND.artist}`);
    await phone.key('MEDIA_PAUSE');
    await expect.poll(transport).toBe('Paused');
    await expect.poll(state).toBe('paused');
    await phone.picture('lock-screen');
    await phone.press(/^Play$/i);
    await expect.poll(transport).toBe('Playing');
    await phone.key('VOLUME_DOWN');
    await expect.poll(volume).toBe(-24);
    await phone.picture('lock-screen-playing');
  });

  await test.step('they work after the screen was off', async () => {
    await phone.key('MEDIA_PAUSE');
    await expect.poll(state).toBe('paused');
    await phone.key('SLEEP');
    // Paused and dark, the app has let go of the daemon.
    await phone.key('MEDIA_PLAY');
    await expect.poll(transport).toBe('Playing');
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

  await test.step('back at the home screen they stay', async () => {
    await phone.unlock();
    await phone.back();
    await phone.shell('cmd statusbar expand-notifications');
    await phone.key('MEDIA_PAUSE');
    await expect.poll(state).toBe('paused');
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
