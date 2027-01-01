/**
 * The phone as the calibration microphone: PhoneMicrophone.kt and crates/daemon/src/phone_mic.rs.
 * The emulated phone is in no room, so the daemon takes what its simulated microphone hears. The
 * phone has to record all the while, and for as long as it should.
 */
import { expect } from '../e2e/daemon';
import { APP } from './phone';
import { test } from './test';

/** Two speakers with three tones each, and a slow emulator. */
const MEASURED = { timeout: 90_000 };

test('listens to a calibration, and to nothing else', async ({ phone, daemon }) => {
  test.setTimeout(420_000);
  const address = daemon.networkAddress;
  if (!address) throw new Error('this computer has no network');
  await daemon.setUp('stereo');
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

  const state = async () => (await phone.microphone()).state;
  const why = async () => (await phone.microphone()).why;
  const run = () => daemon.get('/calibration/status');
  const begin = async (again = false) => {
    if (!hasPage) {
      await phone.evaluate('String(AudioNinjaAndroid.listen())');
      return;
    }
    const page = await phone.page();
    const views = page.getByRole('navigation', { name: 'Views' });
    await views.getByRole('link', { name: 'More', exact: true }).click();
    await page
      .getByRole('main')
      .getByRole('link', { name: /^Calibrate/ })
      .click();
    if (again) await page.getByRole('button', { name: 'Measure again', exact: true }).click();
    await page.getByRole('button', { name: 'Start measuring' }).click();
  };
  /** After the countdown, which only the page has. */
  const measuring = async () => {
    if (!hasPage) {
      await expect.poll(state).toBe('ready');
      const { id } = await phone.microphone();
      await daemon.post('/calibration/start', { input_device: id });
    }
    await expect.poll(state, { timeout: 40_000 }).toBe('recording');
    expect((await run()).state).toBe('measuring');
  };

  await test.step('not without being allowed to', async () => {
    expect(await state()).toBe('off');
    expect((await phone.microphone()).id).toMatch(/^phone-/);
    await begin();
    await phone.press(/^(Don.t allow|Deny)$/i);
    await expect.poll(why).toBe('refused');
    if (hasPage) {
      const page = await phone.page();
      await expect(page.getByRole('alert')).toContainText('Android doesn’t let');
    }
    expect((await run()).state).toBe('idle');
  });

  await test.step('for one calibration', async () => {
    await begin();
    await phone.press(/^(While using the app|Allow|Allow only while using the app)$/i);
    if (hasPage) {
      const page = await phone.page();
      await expect(page.getByRole('timer')).toContainText('Measuring starts in');
      await phone.picture('microphone-wait');
    }
    await measuring();
    const recorders = await phone.recorders();
    process.stdout.write(`Android ${api} records: ${recorders}\n`);
    expect(recorders).toContain(APP);
    if (hasPage) await phone.picture('microphone-measuring');
    await expect.poll(async () => (await run()).state, MEASURED).not.toBe('measuring');
    await expect.poll(async () => (await run()).running).toBe(false);
    const { error, request, warnings, results } = await run();
    process.stdout.write(`Android ${api}: ${JSON.stringify({ error, request, warnings })}\n`);
    expect(error).toBeNull();
    expect(request?.input_device).toMatch(/^phone-/);
    expect(results).toHaveLength(2);
    await expect.poll(why).toBe('done');
    expect(await state()).toBe('off');
    await expect.poll(() => phone.recorders()).toBe('');
    if (hasPage) await phone.picture('microphone-review');
  });

  await test.step('not once the app has left the front', async () => {
    if (hasPage)
      await (
        await phone.page()
      )
        .getByRole('button', { name: 'Measure again', exact: true })
        .click();
    await begin();
    await measuring();
    await phone.key('HOME');
    await expect.poll(async () => (await run()).state).toBe('failed');
    expect((await run()).error).toContain('has stopped listening');
    await expect.poll(() => phone.recorders()).toBe('');
    await phone.launch();
    await expect.poll(why).toBe('left');
  });
});
