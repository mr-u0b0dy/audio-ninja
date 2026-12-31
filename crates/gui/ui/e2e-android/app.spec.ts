import { TRACK, test as withDaemon, expect } from '../e2e/daemon';
import { writePairingCode } from '../src/daemons/pairingCode';
import { readThemes } from '../src/test/tokens';
import { APP, Phone } from './phone';

const test = withDaemon.extend<{ phone: Phone }>({
  // There is no browser on the computer in these tests, and so nothing it could complain about.
  complaints: async ({}, use) => {
    await use([]);
  },
  phone: async ({}, use, testInfo) => {
    const phone = await Phone.find();
    await use(phone);
    if (testInfo.status !== testInfo.expectedStatus) await phone.picture('failed');
    await phone.close();
  },
});
test.use({ remote: true });

/** The button on top of Now playing. */
const CONNECTED = /, connected ?\. Choose a daemon/;

test('connects to a daemon on the network, plays and pauses', async ({ phone, daemon }) => {
  test.skip((await phone.api()) < 30, "this emulator's WebView is too old");
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp();
  await daemon.addMusic();
  await phone.dark(false);
  await phone.launch();
  if ((await phone.api()) >= 37) await phone.press(/^Allow$/i);
  let page = await phone.page();

  await test.step('the first start asks for a daemon', async () => {
    await expect(page.getByRole('heading', { name: 'Connect to your speakers' })).toBeVisible();
    await expect(page.getByText('on the same Wi-Fi')).toBeVisible();
    await expect(page.getByText('This computer')).toHaveCount(0);
    await expect(page.getByRole('link', { name: 'Skip setup' })).toHaveCount(0);
    await phone.picture('connect');
    const { ground } = readThemes().light;
    await expect.poll(() => phone.barColours()).toEqual([ground, ground].map((c) => c.slice(1)));
  });

  await test.step('the keyboard covers nothing', async () => {
    const height = () => page.evaluate(() => window.innerHeight);
    const before = await height();
    await phone.showKeyboard(true);
    await page.getByRole('textbox', { name: 'Code' }).click();
    await expect.poll(height).toBeLessThan(before - 150);
    await expect(page.getByRole('textbox', { name: 'Code' })).toBeInViewport();
    await phone.picture('keyboard');
    await phone.showKeyboard(false);
    await phone.back();
    await expect.poll(height).toBe(before);
  });

  await test.step('the code lets it in', async () => {
    await page.getByRole('textbox', { name: 'Address' }).fill(address);
    await page.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(page.getByRole('alert')).toContainText('needs its code.');
    await page.getByRole('textbox', { name: 'Code' }).fill(daemon.code);
    await page.getByRole('button', { name: 'Connect', exact: true }).click();
    await expect(page.getByRole('navigation', { name: 'Views' })).toBeVisible();
    await expect(page.getByRole('link', { name: CONNECTED })).toBeVisible();
  });

  const tab = (name: string) =>
    page
      .getByRole('navigation', { name: 'Views' })
      .getByRole('link', { name, exact: true })
      .click();
  const transport = async () => (await daemon.get('/transport/playback-status')).transport_state;
  await test.step('plays and pauses', async () => {
    await tab('Sources');
    await page.getByRole('button', { name: /^Open Music,/ }).click();
    await page.getByRole('button', { name: /^Open Demo,/ }).click();
    await page.getByRole('button', { name: new RegExp(`^Play ${TRACK},`) }).click();
    await expect.poll(transport).toBe('Playing');
    await tab('Now playing');
    await expect(page.getByRole('heading', { level: 1, name: TRACK })).toBeVisible();
    await phone.picture('now-playing');
    await page.getByRole('button', { name: 'Pause' }).click();
    await expect.poll(transport).toBe('Paused');
    await page.getByRole('button', { name: 'Play', exact: true }).click();
    await expect.poll(transport).toBe('Playing');
  });

  await test.step("Android's back button goes back one view", async () => {
    await tab('Room');
    await expect(page.getByRole('heading', { level: 1, name: 'Room' })).toBeVisible();
    await phone.back();
    await expect(page.getByRole('heading', { level: 1, name: TRACK })).toBeVisible();
  });

  await test.step('has the licences', async () => {
    await tab('More');
    await page.getByRole('link', { name: 'Settings', exact: true }).click();
    await page.getByRole('button', { name: 'Licences of other software in this app' }).click();
    await expect(page.getByLabel('Licences')).toContainText('Rust crates');
    await phone.picture('licences');
  });

  await test.step('saves a file where Android asks', async () => {
    await tab('More');
    await page.getByRole('link', { name: 'Health', exact: true }).click();
    await page.getByRole('button', { name: 'Save a diagnostics report' }).click();
    await expect.poll(() => phone.screenText()).toContain('audio-ninja-diagnostics.json');
    await phone.picture('save');
    await phone.back();
  });

  await test.step('remembers the daemon', async () => {
    await phone.stop();
    await phone.launch();
    page = await phone.page();
    await expect(page.getByRole('link', { name: CONNECTED })).toBeVisible();
    await expect(page.getByRole('heading', { level: 1, name: TRACK })).toBeVisible();
  });

  await test.step("follows Android's dark theme", async () => {
    await phone.dark(true);
    await expect
      .poll(() => page.evaluate(() => matchMedia('(prefers-color-scheme: dark)').matches))
      .toBe(true);
    const { ground } = readThemes().dark;
    await expect.poll(() => phone.barColours()).toEqual([ground, ground].map((c) => c.slice(1)));
    await phone.picture('now-playing-dark');
  });
});

test('finds a daemon, scans its code, and keeps it to itself', async ({ phone, daemon }) => {
  test.skip((await phone.api()) < 30, "this emulator's WebView is too old");
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp();
  await phone.dark(false);
  await phone.launch();
  if ((await phone.api()) >= 37) await phone.press(/^Don.t allow$/i);
  let page = await phone.page();

  await test.step('says so when Android keeps it off the network', async () => {
    if ((await phone.api()) < 37) return;
    await expect(page.getByText('Android keeps Audio Ninja off your home network')).toBeVisible();
    await page.getByRole('button', { name: 'Open Android’s settings' }).click();
    await expect.poll(() => phone.screenText()).toContain('App info');
    await phone.back();
    // What someone would press there.
    await phone.shell(`pm grant ${APP} android.permission.ACCESS_LOCAL_NETWORK`);
  });

  await test.step('lists the daemon that announces itself', async () => {
    const found = page.getByRole('region', { name: 'On this Wi-Fi' });
    await expect(found).toContainText('Looking for computers');
    await expect(async () => {
      await phone.announce('studio', address);
      await expect(found.getByRole('listitem')).toContainText('studio', { timeout: 1000 });
    }).toPass();
    await phone.picture('found');
    await found.getByRole('button', { name: 'Connect to studio' }).click();
    await expect(page.getByRole('textbox', { name: 'Address' })).toHaveValue(new URL(address).host);
  });

  await test.step("Android's back button closes the camera", async () => {
    await page.getByRole('button', { name: 'Scan the code' }).click();
    await phone.press(/^While using the app$/i);
    await expect
      .poll(() => page.getByLabel('Camera').evaluate((v: HTMLVideoElement) => v.videoWidth))
      .toBeGreaterThan(0);
    await phone.back();
    await expect(page.getByRole('textbox', { name: 'Address' })).toBeVisible();
  });

  await test.step('scans the code', async () => {
    await page.getByRole('button', { name: 'Scan the code' }).click();
    // As Settings makes it.
    const answer = await fetch(`${daemon.address}/api/v1/auth/pairing`);
    phone.showToCamera(writePairingCode(await answer.json()));
    await phone.picture('scan');
    await expect(page.getByRole('link', { name: CONNECTED })).toBeVisible();
  });

  await test.step('no file has the code in it', async () => {
    expect(await phone.filesWith(daemon.code)).toBe('');
  });

  await test.step('remembers it', async () => {
    await phone.stop();
    await phone.launch();
    page = await phone.page();
    await expect(page.getByRole('link', { name: CONNECTED })).toBeVisible();
    expect(await phone.filesWith(daemon.code)).toBe('');
  });
});

test('says so when the WebView is too old', async ({ phone }) => {
  test.skip((await phone.api()) >= 30, 'only the emulator of an old Android has one');
  await phone.launch();
  await expect.poll(() => phone.screenText()).toContain('needs a newer Android System WebView');
  await phone.picture('old-webview');
});
