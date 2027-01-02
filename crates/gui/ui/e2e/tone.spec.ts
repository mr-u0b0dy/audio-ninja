import { expect, test } from './daemon';

test('turns the bass up, off and back on', async ({ page, daemon }) => {
  await daemon.setUp();
  await daemon.addMusic();
  await daemon.loadTrack();
  await page.goto('/#/sound');
  const bass = page.getByRole('slider', { name: 'Bass' });
  await bass.fill('5');
  await expect(bass).toHaveAttribute('aria-valuetext', '+5 dB');
  const tone = async () => (await daemon.get('/processing')).tone;
  await expect.poll(tone).toMatchObject({ enabled: true, bass_db: 5 });
  await page.getByRole('checkbox', { name: 'Tone controls on' }).uncheck();
  await expect.poll(tone).toMatchObject({ enabled: false, bass_db: 5 });
  // It is the daemon's, so it is there on every screen that opens it.
  await page.reload();
  await expect(page.getByText('Turned on: Bass +5 dB.')).toBeVisible();
  await page.getByRole('button', { name: 'Reset to defaults' }).click();
  await expect.poll(tone).toMatchObject({ enabled: true, bass_db: 0 });
});
