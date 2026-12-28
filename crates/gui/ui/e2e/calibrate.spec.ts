import { readFileSync } from 'node:fs';

import { seriousProblems } from './axe';
import { expect, plugInMicrophone, test } from './daemon';

test('measures the speakers with a simulated microphone and applies the result', async ({
  page,
  daemon,
}) => {
  test.setTimeout(60_000);
  await daemon.setUp('stereo');
  await plugInMicrophone(page);
  await page.goto('/#/calibrate');
  await page.getByText('Tone length, level and repeats').click();
  await page.getByRole('slider', { name: 'Length' }).fill('1');
  await page.getByRole('button', { name: 'Start measuring' }).click();

  await expect(page.getByText('Speaker 1 of 2')).toBeVisible();
  await expect(page.getByRole('meter', { name: 'Microphone' })).toBeVisible();
  expect(await seriousProblems(page), 'while measuring').toEqual([]);
  await expect(page.getByRole('heading', { name: 'Corrections' })).toBeVisible({ timeout: 40_000 });

  // The simulated right speaker is 2 ms farther away and quieter: the left one has to wait for it.
  await expect(page.getByRole('button', { name: /^Front left/ })).toContainText('2.0 ms · −1.9 dB');
  await expect(page.getByRole('button', { name: /^Front right/ })).toContainText('0.0 ms · 0.0 dB');
  expect(await seriousProblems(page), 'the result').toEqual([]);

  await page.getByRole('button', { name: 'Apply' }).click();
  await expect(page.getByText('The corrections are in use.')).toBeVisible();
  const { routes } = await daemon.get('/routing');
  expect(routes.find((r) => r.speaker_id === 'FL')).toMatchObject({
    delay_ms: 2,
    trim_db: -1.9,
  });

  const download = page.waitForEvent('download');
  await page.getByRole('button', { name: 'Export for CamillaDSP' }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe('audio-ninja-room.yml');
  expect(readFileSync(await file.path(), 'utf8')).toContain('filters:');
});
