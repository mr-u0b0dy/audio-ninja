import { expect, test } from './daemon';

test('the first setup: choose an output and a layout, hear each speaker', async ({
  page,
  daemon,
}) => {
  await page.goto('/');
  const heading = page.getByRole('heading', { level: 1 });
  await expect(heading).toHaveText('Where should the sound come out?');
  await expect(page.getByText('2 Speakers', { exact: true })).toHaveAttribute(
    'aria-current',
    'step',
  );
  await page.getByRole('radio', { name: /8 channels/ }).check();
  await page.getByRole('button', { name: 'Continue with 5.1' }).click();

  await expect(heading).toHaveText('Does the sound come from the right place?');
  await expect(page.getByRole('list', { name: 'Your speakers' }).getByRole('listitem')).toHaveCount(
    6,
  );
  await page.getByRole('button', { name: 'Test Front left' }).click();
  await expect(page.getByRole('button', { name: 'Stop Front left' })).toBeVisible();
  // It really plays: the plan shows the daemon's own levels.
  await expect(page.locator('[data-speaker="FL"]')).toHaveAccessibleName('Front left, playing');
  await expect(page.locator('[data-speaker="FR"]')).toHaveAccessibleName('Front right, quiet');
  await page.getByRole('button', { name: 'Stop Front left' }).click();
  await expect(page.getByRole('button', { name: 'Test Front left' })).toBeVisible();

  await page.getByRole('link', { name: 'Continue' }).click();
  await expect(heading).toHaveText('Your speakers are ready');
  await page.getByRole('link', { name: 'Go to Now playing' }).click();
  await expect(page.getByRole('navigation', { name: 'Views' })).toBeVisible();
  expect(await daemon.get('/layout')).toMatchObject({ name: '5.1' });

  // Once is enough.
  await page.reload();
  await expect(page.getByRole('heading', { name: 'Nothing playing' })).toBeVisible();
});
