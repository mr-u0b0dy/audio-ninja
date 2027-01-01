import { createServer } from 'node:http';
import type { Server } from 'node:http';
import type { AddressInfo } from 'node:net';

import { expect, test, tone } from './daemon';

let station: Server;
let address: string;

/** A station that sends a tone, under the address in its playlist. */
test.beforeAll(async () => {
  const sound = tone(60);
  station = createServer((request, answer) => {
    if (request.url === '/listen.pls') {
      answer.writeHead(200, { 'Content-Type': 'audio/x-scpls' });
      answer.end('[playlist]\nNumberOfEntries=1\nFile1=/live\n');
    } else {
      answer.writeHead(200, { 'Content-Type': 'audio/wav', 'icy-name': 'Harbour Radio' });
      answer.end(sound);
    }
  });
  await new Promise<void>((done) => station.listen(0, '127.0.0.1', done));
  address = `127.0.0.1:${(station.address() as AddressInfo).port}/listen.pls`;
});

test.afterAll(() => {
  station.closeAllConnections();
  station.close();
});

test('plays a station by the link to its playlist', async ({ page, daemon }) => {
  await daemon.setUp();
  await page.goto('/#/sources');
  await page.getByRole('textbox', { name: 'Add a station' }).fill(address);
  await page.getByRole('button', { name: 'Add', exact: true }).click();
  await page.getByRole('button', { name: `Play ${address}` }).click();

  // The row learns the name from the station, and knows that it is the one playing.
  const radio = page.getByRole('region', { name: 'Internet radio' });
  await expect(radio.getByText('Harbour Radio')).toBeVisible();
  await expect(radio.getByText('Playing now')).toBeVisible();
  await expect
    .poll(async () => (await daemon.get('/transport/playback-status')).position)
    .toBeGreaterThan(0);
});
