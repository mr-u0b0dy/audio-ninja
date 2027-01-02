import { seriousProblems } from './axe';
import { SONGS, expect, test } from './daemon';
import { WIDTHS } from './views';

test.beforeEach(async ({ daemon }) => {
  await daemon.setUp();
  await daemon.addMusic(SONGS);
});

for (const width of ['phone', 'desktop'] as const) {
  test(`searches and opens artists and albums, ${width}`, async ({ page, daemon }) => {
    await page.setViewportSize(WIDTHS[width]);
    await page.goto('/#/sources');
    const library = page.getByRole('region', { name: 'Music library' });
    const field = page.getByRole('searchbox', { name: 'Search your music' });
    await expect(field).toBeInViewport();
    await field.fill('water');
    await expect(library.getByRole('status').first()).toHaveText('2 tracks');
    expect(await seriousProblems(page)).toEqual([]);
    await library.getByRole('button', { name: /^Play Waterwheel,/ }).click();
    const titles = async () => (await daemon.get('/queue')).items.map((i) => i.title);
    await expect.poll(titles).toEqual(['Waterwheel']);

    // By artist, then the whole album.
    await field.fill('');
    await library.getByText('Artists', { exact: true }).click();
    await library.getByRole('button', { name: 'Open The Lowlands, 1 album · 2 tracks' }).click();
    const artist = page.getByRole('region', { name: 'The Lowlands' });
    await artist.getByRole('button', { name: /^Open Tidal Lines,/ }).click();
    const album = page.getByRole('region', { name: 'Tidal Lines' });
    await album.getByRole('button', { name: 'Add Tidal Lines to the queue' }).click();
    await expect.poll(titles).toEqual(['Waterwheel', 'Low Water', 'High Ground']);
    await album.getByRole('button', { name: 'Back' }).click();
    await artist.getByRole('button', { name: 'All artists' }).click();
    await expect(library.getByRole('button', { name: /^Open Mill Race,/ })).toBeVisible();
    expect(await seriousProblems(page)).toEqual([]);
  });
}
