import { seriousProblems } from './axe';
import { expect, test } from './daemon';

test.use({ newer: '99.0.0' });

test('says that a newer version is out, and how to get it', async ({ page, daemon }) => {
  await daemon.setUp('stereo');
  await page.goto('/#/settings/updates');
  await page.getByRole('button', { name: 'Check now' }).click();
  await expect(page.getByText('Audio Ninja 99.0.0 is out.')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Open the release page' })).toHaveAttribute(
    'href',
    'https://github.com/mr-u0b0dy/audio-ninja/releases/tag/v99.0.0',
  );
  expect(await seriousProblems(page)).toEqual([]);

  // On every other view, until it is put away.
  await page.goto('/#/health');
  await expect(page.getByText('Audio Ninja 99.0.0 is out.')).toBeVisible();
  expect(await seriousProblems(page)).toEqual([]);
  await page.getByRole('link', { name: 'How to update' }).click();
  await expect(page.getByRole('heading', { name: 'Updates' })).toBeFocused();
  await page.goto('/#/sound');
  await page.getByRole('button', { name: 'Not now' }).click();
  await page.reload();
  await expect(page.getByRole('heading', { level: 1, name: 'Sound' })).toBeVisible();
  await expect(page.getByText('Audio Ninja 99.0.0 is out.')).toBeHidden();

  const daily = page.getByRole('switch', { name: 'Look for a newer version once a day' });
  await page.goto('/#/settings/updates');
  // It moves once the daemon has done it.
  await daily.click();
  await expect(daily).not.toBeChecked();
  await expect.poll(() => daemon.get('/updates')).toMatchObject({ automatic: false });
});
