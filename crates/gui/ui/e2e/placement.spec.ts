import { seriousProblems } from './axe';
import { expect, plugInMicrophone, test } from './daemon';
import { WIDTHS } from './views';

/** A tone of 1 s, once, for each of the three speakers: about 14 s a run. */
const RUN = { timeout: 40_000 };

test('finds where the speakers stand, and moves them when told', async ({ page, daemon }) => {
  test.setTimeout(120_000);
  await daemon.setUp('3.0');
  await plugInMicrophone(page);
  await page.goto('/#/calibrate');
  await page.getByText('Tone length, level and repeats').click();
  await page.getByRole('slider', { name: 'Length' }).fill('1');
  await page.getByRole('slider', { name: 'Repeats' }).fill('1');
  await page.getByRole('button', { name: 'Start measuring' }).click();
  await expect(page.getByRole('heading', { name: 'Where your speakers stand' })).toBeVisible(RUN);

  // The simulated left speaker is 5 ms away. The right one is 2 ms farther, and the centre 4 ms.
  await page.getByRole('combobox', { name: 'Speaker' }).selectOption('Front left');
  await page.getByRole('textbox', { name: 'Metres' }).fill('1.72');
  await page.getByRole('button', { name: 'Work out the distances' }).click();
  const found = page.getByRole('listitem').filter({ has: page.getByRole('checkbox') });
  await expect(found.filter({ hasText: 'Front right' })).toContainText('2.41 m');

  await page.getByRole('button', { name: 'Measure 50 cm to the right of your seat' }).click();
  await expect(page.getByText(/the microphone 50 cm to the right of your seat/)).toBeVisible();
  await page
    .getByRole('button', { name: 'Measure 50 cm in front of your seat' })
    .click({ timeout: RUN.timeout });
  await expect(found.filter({ hasText: 'Front left' })).toContainText('Direction estimated', RUN);
  expect(await seriousProblems(page), 'what was found').toEqual([]);
  if (process.platform === 'linux') {
    const stand = page.getByRole('region', { name: 'Where your speakers stand' });
    for (const width of ['desktop', 'phone'] as const) {
      // So tall that the player's bar covers none of it.
      await page.setViewportSize({ ...WIDTHS[width], height: 1700 });
      await expect.soft(stand).toHaveScreenshot(`positions-${width}.png`);
    }
  }

  const { layout } = await placed(daemon);
  expect(layout.FL).toMatchObject({ azimuth: -30 });
  await page.getByRole('button', { name: 'Move the speakers' }).click();
  await expect(page.getByText('Your layout has the new places.')).toBeVisible();
  const { layout: moved, found: at } = await placed(daemon);
  // It stands at −37°, and the microphone isn't fooled by more than 5°.
  expect(moved.FL?.azimuth).toBeGreaterThan(-42);
  expect(moved.FL?.azimuth).toBeLessThan(-32);
  expect(moved.FL).toMatchObject({ azimuth: at.FL?.azimuth, distance: 1.72 });

  await page.getByRole('button', { name: 'Put them back' }).click();
  await expect(page.getByRole('button', { name: 'Move the speakers' })).toBeVisible();
  expect((await placed(daemon)).layout).toEqual(layout);
});

/** The layout's speakers and what was found, by id. */
async function placed(daemon: { get: Get }) {
  const [layout, placement] = await Promise.all([daemon.get('/layout'), daemon.get('/placement')]);
  return {
    layout: Object.fromEntries(layout.speakers.map((s) => [s.id, s])),
    found: Object.fromEntries(placement.speakers.map((s) => [s.speaker_id, s])),
  };
}
type Get = import('./daemon').Daemon['get'];
