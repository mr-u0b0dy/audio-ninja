import { expect, test } from './daemon';

test('centres the sound on a tapped seat, saves it and comes back to it', async ({
  page,
  daemon,
}) => {
  await daemon.setUp('5.1');
  await daemon.addMusic();
  await daemon.loadTrack();
  await daemon.post('/transport/play');
  await page.goto('/');

  await page.getByRole('button', { name: 'Change seat' }).click();
  await expect(page.getByText('Your layout has every speaker 1 m away.')).toBeVisible();
  // Left of the main seat and a little back, where no speaker is.
  const dot = await page.locator('.room-plan__dot').boundingBox();
  if (!dot) throw new Error('the main seat has no place on the screen');
  await page.mouse.click(dot.x + dot.width / 2 - 60, dot.y + dot.height / 2 + 25);
  const here = page.getByRole('region', { name: 'Where you sit' });
  await expect(here.getByText(/^[\d.]+ m left, [\d.]+ m back$/)).toBeVisible();

  const there = await daemon.get('/seats');
  expect(there.current.right_m).toBeLessThan(-0.1);
  expect(there.current.front_m).toBeLessThan(0);
  const of = (id: string) => there.speakers.find((s) => s.speaker_id === id);
  expect(of('SL')?.delay_ms).toBeGreaterThan(of('SR')?.delay_ms ?? 99);
  expect(of('SL')?.gain_db).toBeLessThan(of('SR')?.gain_db ?? -99);
  expect((await daemon.get('/transport/playback-status')).transport_state).toBe('Playing');

  await here.getByRole('button', { name: 'Save seat' }).click();
  await here.getByRole('textbox', { name: 'Name' }).fill('Armchair');
  await here.getByRole('button', { name: 'Save', exact: true }).click();
  const chair = here.getByRole('button', { name: 'Armchair' });
  await expect(chair).toHaveAttribute('aria-pressed', 'true');

  await here.getByRole('button', { name: 'Main seat' }).click();
  await expect(chair).toHaveAttribute('aria-pressed', 'false');
  expect((await daemon.get('/seats')).speakers).toEqual([]);

  await page.reload();
  await chair.click();
  await expect(chair).toHaveAttribute('aria-pressed', 'true');
  expect((await daemon.get('/seats')).current).toEqual({ ...there.current, id: 'armchair' });
});
