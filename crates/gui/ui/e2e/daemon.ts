/** A daemon of its own for each test, and the page the app opens in. */
import { spawn } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import type { Server } from 'node:http';
import type { AddressInfo } from 'node:net';
import { networkInterfaces, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

import { test as base, expect } from '@playwright/test';
import type { Page } from '@playwright/test';

import type { Answer, PathsWith, Schemas } from '../src/api/client';

const BINARY =
  process.env.AUDIO_NINJA_DAEMON ??
  fileURLToPath(
    new URL(
      `../../../../target/debug/audio-ninja-daemon${process.platform === 'win32' ? '.exe' : ''}`,
      import.meta.url,
    ),
  );

/** The one track there is, in the folder "Demo" of the music folder "Music". */
export const TRACK = 'Harbour lights';

export class Daemon {
  readonly port: number;
  /** Its setup file, API token and music. The same each time: some views show paths. */
  private readonly folder: string;
  private readonly log: string[] = [];
  private stopping = false;
  private process: ReturnType<typeof spawn> | undefined;
  private github: Server | undefined;
  private options: string[] = [];

  constructor(port: number) {
    this.port = port;
    this.folder = join(tmpdir(), `audio-ninja-e2e-${port}`);
  }

  /** As this computer reaches it: no code needed. */
  get address(): string {
    return `http://127.0.0.1:${this.port}`;
  }

  /** As other devices reach it, or null without a network. */
  get networkAddress(): string | null {
    const own = Object.values(networkInterfaces())
      .flat()
      .find((a) => a?.family === 'IPv4' && !a.internal);
    return own ? `http://${own.address}:${this.port}` : null;
  }

  /** What `audio-ninja token show` prints. */
  get code(): string {
    return readFileSync(join(this.folder, 'api-token'), 'utf8').trim();
  }

  async start({ remote, newer, speakers }: Omit<Options, 'port'>): Promise<void> {
    rmSync(this.folder, { recursive: true, force: true });
    mkdirSync(join(this.folder, 'music', 'Demo'), { recursive: true });
    this.options = [
      ['--port', String(this.port)],
      ['--bind', remote ? '0.0.0.0' : '127.0.0.1'],
      ['--config', join(this.folder, 'daemon.toml')],
      ['--output', 'null'],
      ['--simulated-mic', '--no-mdns', '--no-dlna-search', '--no-cast-search'],
      // Next to its own port, so that each worker has others.
      speakers
        ? ['--speaker-port', String(this.port + 1000), '--timesync-port', String(this.port + 2000)]
        : [],
      // Tests leave GitHub alone.
      newer === null ? ['--no-update-check'] : ['--updates-url', await this.release(newer)],
    ].flat();
    await this.run();
  }

  /** Start it, also again after `halt`, with the setup, the code and the music it had. */
  async run(): Promise<void> {
    this.stopping = false;
    const daemon = spawn(BINARY, this.options, { stdio: ['ignore', 'pipe', 'pipe'] });
    this.process = daemon;
    for (const output of [daemon.stdout, daemon.stderr]) {
      output.on('data', (text: Buffer) => this.log.push(text.toString()));
    }
    await new Promise<void>((resolve, reject) => {
      const fail = (why: string) => {
        reject(new Error(`The daemon ${why}\n${this.log.join('')}`));
      };
      const late = setTimeout(() => {
        fail('took too long to start');
      }, 15_000);
      daemon.once('error', (error) => {
        fail(`can't run (build it first, see make ui-e2e): ${error.message}`);
      });
      daemon.once('exit', (code) => {
        if (!this.stopping) fail(`stopped with ${code}`);
      });
      const ask = () => {
        fetch(`${this.address}/api/v1/status`).then(
          () => {
            clearTimeout(late);
            resolve();
          },
          () => setTimeout(ask, 50),
        );
      };
      ask();
    });
  }

  /** Something in GitHub's place, with one release. */
  private async release(version: string): Promise<string> {
    const github = createServer((_, answer) => {
      answer.end(JSON.stringify([{ tag_name: `v${version}` }]));
    });
    this.github = github;
    await new Promise<void>((ready) => github.listen(0, '127.0.0.1', ready));
    return `http://127.0.0.1:${(github.address() as AddressInfo).port}/`;
  }

  /** As when its computer goes to sleep. */
  async halt(): Promise<void> {
    this.stopping = true;
    const daemon = this.process;
    if (daemon?.exitCode === null) {
      const gone = new Promise((done) => daemon.once('exit', done));
      daemon.kill();
      await gone;
    }
  }

  async stop(): Promise<string> {
    await this.halt();
    this.github?.close();
    rmSync(this.folder, { recursive: true, force: true });
    return this.log.join('');
  }

  get<P extends PathsWith<'get'>>(path: P): Promise<Answer<P, 'get'>> {
    return this.call('GET', path) as Promise<Answer<P, 'get'>>;
  }

  post(path: PathsWith<'post'>, body?: unknown): Promise<unknown> {
    return this.call('POST', path, body);
  }

  /** Speakers from a preset on the output with eight channels. */
  async setUp(preset = '5.1'): Promise<void> {
    await this.post('/sinks/default', { sink_id: 'null:8' });
    await this.post('/layout', { preset });
  }

  /** Two minutes of a quiet tone in the library, and what else there should be beside it. */
  async addMusic(more: Record<string, Buffer> = {}): Promise<void> {
    const files = { [`${TRACK}.wav`]: tone(120), ...more };
    for (const [name, file] of Object.entries(files)) {
      writeFileSync(join(this.folder, 'music', 'Demo', name), file);
    }
    await this.post('/library/folders', { path: join(this.folder, 'music'), name: 'Music' });
    // Read, tags and all: what isn't yet shows another line.
    await expect
      .poll(async () => {
        const answer = await fetch(`${this.address}/api/v1/library?path=music/Demo`);
        const { tracks = [] } = (await answer.json()) as Partial<Schemas['LibraryListing']>;
        return tracks.map((t) => t.status);
      })
      .toEqual(Object.keys(files).map(() => 'ready'));
  }

  /** The track loaded, and paused at its start. */
  async loadTrack(): Promise<void> {
    await this.post('/library/queue', { path: `music/Demo/${TRACK}.wav`, play: true });
    await this.post('/transport/pause');
    await this.post('/transport/seek', { position: 0 });
    await expect
      .poll(() => this.get('/transport/playback-status'))
      .toMatchObject({ transport_state: 'Paused', position: 0 });
  }

  private async call(method: string, path: string, body?: unknown): Promise<unknown> {
    const answer = await fetch(`${this.address}/api/v1${path}`, {
      method,
      ...(body === undefined
        ? {}
        : { headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }),
    });
    const text = await answer.text();
    if (!answer.ok) throw new Error(`${method} ${path}: HTTP ${answer.status} ${text}`);
    return text ? JSON.parse(text) : undefined;
  }
}

/** A WAV file: 440 Hz, stereo, 16 bits. */
export function tone(seconds: number): Buffer {
  const rate = 48_000;
  const samples = Buffer.alloc(seconds * rate * 4);
  for (let frame = 0; frame < seconds * rate; frame++) {
    const value = Math.round(3000 * Math.sin((2 * Math.PI * 440 * frame) / rate));
    samples.writeInt16LE(value, frame * 4);
    samples.writeInt16LE(value, frame * 4 + 2);
  }
  const header = Buffer.alloc(44);
  header.write('RIFF', 0);
  header.writeUInt32LE(36 + samples.length, 4);
  header.write('WAVEfmt ', 8);
  header.writeUInt32LE(16, 16);
  header.writeUInt16LE(1, 20);
  header.writeUInt16LE(2, 22);
  header.writeUInt32LE(rate, 24);
  header.writeUInt32LE(rate * 4, 28);
  header.writeUInt16LE(4, 32);
  header.writeUInt16LE(16, 34);
  header.write('data', 36);
  header.writeUInt32LE(samples.length, 40);
  return Buffer.concat([header, samples]);
}

/** The daemon's answer while no layout is chosen. The browser writes down every 404. */
const NO_LAYOUT = /\b404\b.*\/api\/v1\/layout$/;

/**
 * What the browser complains about: exceptions, and all it writes to the console as an error,
 * such as something the content security policy blocks.
 */
export function complaintsOf(page: Page): string[] {
  const complaints: string[] = [];
  page.on('pageerror', (error) => complaints.push(String(error)));
  page.on('console', (message) => {
    const text = `${message.text()} ${message.location().url}`;
    if (message.type() === 'error' && !NO_LAYOUT.test(text)) complaints.push(text);
  });
  return complaints;
}

/** One microphone in the list: machines that run tests have none. The daemon simulates it. */
export async function plugInMicrophone(page: Page): Promise<void> {
  const microphone = { id: 'input_0', name: 'Simulated microphone', device_type: 'microphone' };
  await page.route('**/api/v1/input/devices', (route) =>
    route.fulfill({
      json: [{ ...microphone, max_channels: 1, available: true }],
    }),
  );
}

interface Options {
  /** Other devices may reach the daemon, with its code. */
  remote: boolean;
  /** A set port, where it shows on the screen; else each worker has its own. */
  port: number | null;
  /** The version of the one release that the daemon finds, if any. */
  newer: string | null;
  /** It takes network speakers. */
  speakers: boolean;
}

export const test = base.extend<Options & { daemon: Daemon; complaints: string[] }>({
  remote: [false, { option: true }],
  port: [null, { option: true }],
  newer: [null, { option: true }],
  speakers: [false, { option: true }],
  daemon: async ({ remote, port, newer, speakers }, use, testInfo) => {
    const daemon = new Daemon(port ?? 18_100 + testInfo.parallelIndex);
    await daemon.start({ remote, newer, speakers });
    await use(daemon);
    const log = await daemon.stop();
    if (testInfo.status !== testInfo.expectedStatus) {
      await testInfo.attach('daemon.log', { body: log, contentType: 'text/plain' });
    }
  },
  baseURL: async ({ daemon }, use) => {
    await use(daemon.address);
  },
  /** Every test fails on a complaint of its page. */
  complaints: [
    async ({ page }, use) => {
      const complaints = complaintsOf(page);
      await use(complaints);
      expect(complaints, 'errors in the browser').toEqual([]);
    },
    { auto: true },
  ],
});

export { expect };

const TAGGED = new URL('../../../core/tests/fixtures/tagged.flac', import.meta.url);

/** A short FLAC file with these tags and no others. */
function song(title: string, artist: string, album: string, number: number): Buffer {
  const length = (n: number) => {
    const bytes = Buffer.alloc(4);
    bytes.writeUInt32LE(n);
    return bytes;
  };
  const text = (t: string) => [length(Buffer.byteLength(t)), Buffer.from(t)];
  const tags = [`TITLE=${title}`, `ARTIST=${artist}`, `ALBUM=${album}`, `TRACKNUMBER=${number}`];
  const comments = Buffer.concat([...text('e2e'), length(tags.length), ...tags.flatMap(text)]);
  // `fLaC`, the blocks, each with its kind and length in front, then the sound.
  const file = readFileSync(TAGGED);
  const parts = [file.subarray(0, 4)];
  for (let at = 4, last = false; !last;) {
    const kind = file.readUInt8(at);
    const size = file.readUIntBE(at + 1, 3);
    const block = (kind & 0x7f) === 4 ? comments : file.subarray(at + 4, at + 4 + size);
    const head = Buffer.alloc(4);
    head.writeUInt8(kind);
    head.writeUIntBE(block.length, 1, 3);
    parts.push(head, block);
    at += 4 + size;
    last = (kind & 0x80) !== 0;
    if (last) parts.push(file.subarray(at));
  }
  return Buffer.concat(parts);
}

/** Three tracks for the folder "Demo", two of them an album. */
export const SONGS = {
  '1.flac': song('Low Water', 'The Lowlands', 'Tidal Lines', 1),
  '2.flac': song('High Ground', 'The Lowlands', 'Tidal Lines', 2),
  '3.flac': song('Waterwheel', 'Mill Race', 'Works', 1),
};
