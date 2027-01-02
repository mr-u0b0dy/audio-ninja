import { seriousProblems } from './axe';
import { TRACK, expect, test, tone } from './daemon';

const SECOND = 'Low water';

test.beforeEach(async ({ daemon }) => {
  await daemon.setUp();
  await daemon.addMusic({ [`${SECOND}.wav`]: tone(60) });
});

test('shuffles and repeats the queue, saves it and plays it again', async ({ page, daemon }) => {
  await daemon.post('/library/queue', { path: 'music/Demo', play: true });
  const queued = () => daemon.get('/queue');

  // At the last one, next starts over only once the queue repeats.
  await page.goto('/');
  const next = page.getByRole('button', { name: 'Next' });
  await next.click();
  await expect(page.getByRole('heading', { level: 1, name: SECOND })).toBeVisible();
  await expect(next).toBeDisabled();
  await page.getByRole('button', { name: 'Repeat: off' }).click();
  await expect(page.getByRole('button', { name: 'Repeat: the queue' })).toBeVisible();
  await next.click();
  await expect(page.getByRole('heading', { level: 1, name: TRACK })).toBeVisible();
  await page.getByRole('button', { name: 'Shuffle' }).click();
  await expect(page.getByRole('button', { name: 'Shuffle', pressed: true })).toBeVisible();
  expect(await queued()).toMatchObject({ shuffle: true, repeat: 'all' });
  expect(await seriousProblems(page)).toEqual([]);
  await daemon.post('/queue/mode', { shuffle: false, repeat: 'off' });

  await page.goto('/#/sources');
  const queue = page.getByRole('region', { name: 'Queue' });
  await queue.getByRole('button', { name: 'Save the queue as a playlist' }).click();
  await page.getByLabel('Save the queue as', { exact: true }).fill('Evening');
  await queue.getByRole('button', { name: 'Save', exact: true }).click();
  await expect(queue.getByRole('status').first()).toHaveText('Saved as “Evening”.');
  await queue.getByRole('button', { name: 'Clear the queue' }).click();
  await expect.poll(async () => (await queued()).items.length).toBe(0);

  // From its second track, and the queue is the playlist.
  await page.getByRole('button', { name: 'Open Evening, 2 tracks' }).click();
  const evening = page.getByRole('region', { name: 'Evening' });
  await evening.getByRole('button', { name: `Play ${SECOND},` }).click();
  await expect.poll(async () => (await queued()).current_index).toBe(1);
  expect(await seriousProblems(page)).toEqual([]);

  // Another from the library, to the top with the keyboard, and it is so after a restart.
  await page.getByRole('button', { name: /^Open Music,/ }).click();
  await page.getByRole('button', { name: /^Open Demo,/ }).click();
  await page.getByLabel('+ adds to').selectOption('Evening');
  await page.getByRole('button', { name: `Add ${SECOND} to Evening` }).click();
  const moving = evening.getByRole('button', { name: `Move ${SECOND}`, exact: true });
  await expect(moving).toHaveCount(2);
  await moving.first().press('ArrowUp');
  const titles = async () =>
    (await daemon.get('/playlists/evening' as '/playlists/{id}')).items.map((i) => i.title);
  await expect.poll(titles).toEqual([SECOND, TRACK, SECOND]);
  // Away first: the browser writes down that it lost the daemon.
  await page.goto('about:blank');
  await daemon.halt();
  await daemon.run();
  expect(await titles()).toEqual([SECOND, TRACK, SECOND]);
});
