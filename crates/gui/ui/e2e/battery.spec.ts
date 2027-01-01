import { createSocket } from 'node:dgram';
import type { Socket } from 'node:dgram';

import { seriousProblems } from './axe';
import { expect, test } from './daemon';
import { WIDTHS } from './views';

test.use({ speakers: true });

/** A network speaker that says hello once a second, as `speaker_proto.rs` has it, and plays nothing. */
class Speaker {
  battery: { percent: number; charging?: boolean } | undefined;
  private readonly socket: Socket = createSocket('udp4');
  private readonly port: number;
  private readonly timer = setInterval(() => {
    this.hello();
  }, 1_000);

  constructor(port: number) {
    this.port = port;
  }

  /** With this charge from now on. */
  say(battery: Speaker['battery']): void {
    this.battery = battery;
    this.hello();
  }

  private hello(): void {
    const hello = { type: 'hello', id: 'pixel', name: 'Pixel 9', battery: this.battery };
    const packet = Buffer.concat([Buffer.from('ANSP\x01\x00'), Buffer.from(JSON.stringify(hello))]);
    this.socket.send(packet, this.port, '127.0.0.1');
  }

  stop(): void {
    clearInterval(this.timer);
    this.socket.close();
  }
}

test('shows how full a speaker is, and warns before it stops', async ({ page, daemon }) => {
  const speaker = new Speaker(daemon.port + 1000);
  try {
    speaker.say(undefined);
    await daemon.setUp('stereo');
    await expect
      .poll(async () => (await daemon.get('/sinks')).sinks.map((s) => s.id))
      .toContain('rtp:pixel');
    await daemon.post('/routing', {
      routes: [
        { speaker_id: 'FL', sink_id: 'null:8', channel: 0 },
        { speaker_id: 'FR', sink_id: 'rtp:pixel', channel: 0 },
      ],
    });

    // It doesn't say, so nothing stands there.
    await page.goto('/#/room');
    const row = page.getByRole('row', { name: /Front right/ });
    await expect(row).toContainText('Pixel 9');
    await expect(page.getByRole('img', { name: /Battery/ })).toHaveCount(0);

    speaker.say({ percent: 72, charging: false });
    await expect(row.getByRole('img', { name: 'Battery 72 percent' })).toBeVisible();
    await expect(row).not.toContainText('charge soon');

    speaker.say({ percent: 18 });
    await expect(row).toContainText('charge soon');
    for (const [view, width] of [
      ['room', 'desktop'],
      ['room', 'phone'],
      ['health', 'desktop'],
      ['health', 'phone'],
      ['now-playing', 'phone'],
    ] as const) {
      await page.setViewportSize(WIDTHS[width]);
      await page.goto(`/#/${view}`);
      await expect(page.getByText('18%').first()).toBeVisible();
      if (view === 'health') {
        await expect(page.getByText(/needs attention: .*is low on battery/)).toBeVisible();
      }
      if (process.platform === 'linux' && view === 'room') {
        const at = page.locator('.room-overview__speakers');
        await expect.soft(at).toHaveScreenshot(`battery-${view}-${width}.png`);
      }
      expect(await seriousProblems(page), `${view}, ${width}`).toEqual([]);
    }

    speaker.say({ percent: 4 });
    const warning = page.getByText('Front right will stop soon. Its battery is at 4%.');
    await expect(warning).toBeVisible();
    expect(await seriousProblems(page)).toEqual([]);
    await page.getByRole('button', { name: 'OK' }).click();
    await page.reload();
    await expect(page.getByText('4%')).toBeVisible();
    await expect(warning).toBeHidden();
  } finally {
    speaker.stop();
  }
});
