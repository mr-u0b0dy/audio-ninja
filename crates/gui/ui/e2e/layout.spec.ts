import { expect, test } from './daemon';

test('edits a layout, by numbers and by dragging, and saves it', async ({ page, daemon }) => {
  await daemon.setUp('stereo');
  await page.goto('/#/room');
  await page.getByRole('link', { name: 'Edit layout' }).click();
  await page.getByRole('textbox', { name: 'Layout name' }).fill('Living room');

  const left = page.locator('[data-speaker="FL"]');
  await left.click();
  const angle = page.getByRole('textbox', { name: 'Angle' });
  await expect(angle).toHaveValue('−30°');
  await angle.fill('-40');
  await angle.press('Enter');
  await expect(angle).toHaveValue('−40°');

  // Toward the listener's left ear: the plan has 0° at the top.
  const right = page.locator('[data-speaker="FR"]');
  const box = await right.boundingBox();
  if (!box) throw new Error('the speaker has no place on the screen');
  const at = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  await page.mouse.move(at.x, at.y);
  await page.mouse.down();
  await page.mouse.move(at.x + 20, at.y + 30, { steps: 5 });
  await page.mouse.move(at.x + 40, at.y + 60, { steps: 5 });
  await page.mouse.up();
  await expect(page.getByText('Changes not saved')).toBeVisible();
  await expect(angle).not.toHaveValue('30°');

  await page.getByRole('button', { name: 'Save layout' }).click();
  await expect(page.getByText('In use', { exact: true })).toBeVisible();

  const { name, speakers } = await daemon.get('/layout');
  expect(name).toBe('Living room');
  expect(speakers.find((s) => s.id === 'FL')?.azimuth).toBe(-40);
  expect(speakers.find((s) => s.id === 'FR')?.azimuth).toBeGreaterThan(31);

  await page.reload();
  await expect(page.getByRole('textbox', { name: 'Layout name' })).toHaveValue('Living room');
  await left.click();
  await expect(angle).toHaveValue('−40°');
});
