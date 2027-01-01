import { TRACK, expect, test } from './daemon';

test.beforeEach(async ({ daemon }) => {
  await daemon.setUp();
  await daemon.addMusic();
});

test('plays a track from the library, pauses it and changes the volume', async ({
  page,
  daemon,
}) => {
  const transport = () => daemon.get('/transport/playback-status');
  await page.goto('/#/sources');
  await page.getByRole('button', { name: /^Open Music,/ }).click();
  await page.getByRole('button', { name: /^Open Demo,/ }).click();
  await page.getByRole('button', { name: new RegExp(`^Play ${TRACK},`) }).click();

  const player = page.getByRole('region', { name: 'Player' });
  await expect(player.getByRole('button', { name: 'Pause' })).toBeVisible();
  await expect(player.getByRole('link', { name: new RegExp(TRACK) })).toBeVisible();
  await expect.poll(async () => (await transport()).position).toBeGreaterThan(0);

  await player.getByRole('link', { name: new RegExp(TRACK) }).click();
  await expect(page.getByRole('heading', { level: 1, name: TRACK })).toBeVisible();
  await page.getByRole('button', { name: 'Pause' }).click();
  await expect(page.getByRole('button', { name: 'Play', exact: true })).toBeVisible();
  expect(await transport()).toMatchObject({ transport_state: 'Paused' });

  // With the keyboard, and to another place.
  await page.getByRole('main').focus();
  await page.keyboard.press('Space');
  await expect.poll(async () => (await transport()).transport_state).toBe('Playing');
  await page.getByRole('slider', { name: 'Position' }).fill('60');
  await expect.poll(async () => (await transport()).position).toBeGreaterThanOrEqual(60 * 48_000);

  const volume = page.getByRole('slider', { name: 'Volume' });
  await volume.fill('-20');
  await expect.poll(async () => (await daemon.get('/processing')).volume_db).toBe(-20);
  await volume.press('ArrowRight');
  await expect.poll(async () => (await daemon.get('/processing')).volume_db).toBe(-19);
  await page.reload();
  await expect(volume).toHaveValue('-19');
  await expect(page.getByRole('button', { name: 'Pause' })).toBeVisible();

  const stop = page.getByRole('button', { name: 'Stop', exact: true });
  await stop.click();
  await expect(stop).toBeDisabled();
  await expect(page.getByRole('slider', { name: 'Position' })).toHaveValue('0');
  expect(await transport()).toMatchObject({ transport_state: 'Stopped', position: 0 });
});
