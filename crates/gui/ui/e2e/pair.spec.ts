import { complaintsOf, expect, test } from './daemon';

test.use({ remote: true });

test('a second device needs the code, and then both show the same', async ({
  page,
  daemon,
  browser,
}) => {
  const address = daemon.networkAddress;
  test.skip(address === null, 'this computer has no network');
  await daemon.setUp('stereo');
  await page.goto('/');
  await expect(page.getByRole('slider', { name: 'Volume' })).toBeEnabled();

  const phone = await browser.newContext({
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
  });
  const second = await phone.newPage();
  const complaints = complaintsOf(second);
  await second.goto(address ?? '');
  await expect(second.getByRole('heading', { name: 'Connect to your speakers' })).toBeVisible();
  await expect(second.getByRole('alert')).toContainText('needs its code.');

  const code = second.getByRole('textbox', { name: 'Code' });
  await code.fill('wrong');
  await second.getByRole('button', { name: 'Connect' }).tap();
  await expect(second.getByRole('alert')).toContainText("didn't accept that code");
  await code.fill(daemon.code);
  await second.getByRole('button', { name: 'Connect' }).tap();
  await expect(second.getByRole('navigation', { name: 'Views' })).toBeVisible();

  // Live both ways.
  const here = page.getByRole('slider', { name: 'Volume' });
  const there = second.getByRole('slider', { name: 'Volume' });
  await there.fill('-12');
  await expect(here).toHaveValue('-12');
  await here.fill('-6');
  await expect(there).toHaveValue('-6');

  // The code stays on the device.
  await second.reload();
  await expect(there).toHaveValue('-6');
  // Only the refusals before the right code, which the browser writes down by itself.
  expect(complaints.filter((c) => !/\b401\b|WebSocket/.test(c))).toEqual([]);
  await phone.close();
});
