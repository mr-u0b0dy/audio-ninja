/**
 * A daemon in memory, for tests: pass `daemon.fetch` and `daemon.webSocket` to a `DaemonStore`
 * (or use `daemon.store()`). It keeps the token rule, sends each topic's state on connect and
 * after a change, sends meters only when asked, and moves the transport. Bodies are typed from
 * `openapi.yaml`, so a changed schema breaks this file and not the app.
 */
import type { Schemas } from '../api/client';
import type { DaemonConnection } from '../api/connection';
import type { TopicData } from '../api/events';
import { DaemonStore } from '../api/store';

/** `text` is an answer that isn't JSON. */
type Reply = { status?: number; body?: unknown; text?: string; picture?: BlobPart } | undefined;
type Handler = (body: unknown, url?: URL) => Reply;

export const ADDRESS = 'http://127.0.0.1:8080';

const speaker = (id: string, name: string, azimuth: number): Schemas['LayoutSpeaker'] => ({
  id,
  name,
  kind: 'full_range',
  azimuth,
  elevation: 0,
  distance: 1,
  max_spl_db: 105,
  latency: 0,
  role: id,
  position: {
    x: Math.sin((azimuth * Math.PI) / 180),
    y: Math.cos((azimuth * Math.PI) / 180),
    z: 0,
  },
});

export const idleRun = (): Schemas['CalibrationStatus'] => ({
  state: 'idle',
  running: false,
  progress: 0,
  current_speaker: null,
  step: null,
  sweep: null,
  mic: null,
  request: null,
  speakers: [],
  sample_rate: null,
  error: null,
  louder_db: null,
  warnings: [],
  drift_ppm: null,
  measurements: 0,
  applied: false,
  results: [],
});

function initialTopics(): TopicData {
  return {
    transport: {
      mode: 'FilePlayback',
      file: null,
      live: null,
      stream: null,
      position: 0,
      total_samples: 0,
      sample_rate: 48000,
      channels: 0,
      transport_state: 'Stopped',
      underruns: 0,
      output: null,
      timeline_error_ms: null,
      last_error: null,
    },
    position: {
      position: 0,
      total_samples: 0,
      sample_rate: 48000,
      transport_state: 'Stopped',
      timeline_error_ms: null,
      underruns: 0,
    },
    meters: {
      input_db_left: -20,
      input_db_right: -20,
      output_db_left: -20,
      output_db_right: -20,
      per_speaker_db: [-20, -20],
      channels: [],
      input_channels: [],
      speakers: [
        { speaker_id: 'FL', peak_db: -20, rms_db: -23, clipped: false },
        { speaker_id: 'FR', peak_db: -20, rms_db: -23, clipped: false },
      ],
      source: 'engine',
      clipping: false,
    },
    sinks: { default_sink: 'null:8', active: [] },
    speakers: {
      layout_speakers: ['FL', 'FR'],
      active_layout: null,
      routing_mode: 'auto',
      routes: [],
      test_tone: null,
      discovered: [],
    },
    seats: {
      available: true,
      distances_set: true,
      current: { right_m: 0, front_m: 0, id: 'main' },
      saved: [],
      speakers: [],
    },
    calibration: idleRun(),
    placement: {
      run: idleRun(),
      place: null,
      output: null,
      compared: [],
      places: [],
      known: null,
      speakers: [],
      problem: null,
      notes: [],
      can_undo: false,
    },
    config: {
      processing: {
        loudness: null,
        drc: null,
        headroom_db: 3,
        binaural: false,
        ears: 'measured',
        volume_db: 0,
        spread: 'front',
        tone: {
          enabled: true,
          bass_db: 0,
          treble_db: 0,
          equalizer_db: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        },
      },
      ears: {
        measured: {
          name: 'KEMAR dummy head (MIT, 1994)',
          license: 'Free',
          directions: 710,
          lowest: -40,
          highest: 90,
        },
        own: null,
      },
      bass: { settings: { lfe_gain_db: 10 }, plays_on: [], crossed_over: [] },
      stored: { path: '/setup.toml', persistent: true, config: { version: 3 }, warnings: [] },
    },
    queue: { items: [], current: null, current_index: null, shuffle: false, repeat: 'off' },
    playlists: { playlists: [] },
    receivers: { policy: 'last_wins', active: null, receivers: [] },
    now_playing: { kind: null, title: null, artist: null, album: null, artwork: null },
    updates: {
      current: '0.2.0',
      available: false,
      latest: null,
      guidance: null,
      command: null,
      automatic: true,
      automatic_allowed: true,
      checked_at_ms: null,
      error: null,
    },
  };
}

const pickPlace = ({ right_m, front_m }: { right_m: number; front_m: number }) => ({
  right_m,
  front_m,
});

export class MockDaemon {
  /** Asked for from every request when set. */
  token: string | null = null;
  /** False: nothing answers, as when the daemon is off. Doesn't drop open connections. */
  up = true;
  /** False: WebSockets are refused while plain requests work. */
  acceptsEvents = true;
  /** True: new WebSockets never finish opening. */
  silent = false;
  readonly topics = initialTopics();
  layout: Schemas['SpeakerLayout'] | null = {
    name: 'stereo',
    based_on: 'stereo',
    speakers: [speaker('FL', 'Front left', -30), speaker('FR', 'Front right', 30)],
  };
  zones: string[] = [];
  readonly roomNoise: Schemas['RoomNoise'] = {
    enabled: false,
    lift: 'everything',
    most_db: 6,
    status: {
      state: 'off',
      problem: null,
      listening_to: null,
      noise_risen_db: null,
      music_above_noise_db: null,
      boost_db: 0,
      at_full_volume: false,
    },
  };
  /** Every request, such as `POST /transport/play`, in order. */
  readonly requests: string[] = [];
  readonly sockets: MockSocket[] = [];
  private seq = 0;
  private readonly handlers = new Map<string, Handler>();
  private readonly patterns: { method: string; path: RegExp; handler: (part: string) => Reply }[] =
    [];

  constructor() {
    this.on('GET /status', () => ({
      body: { status: 'running', version: '0.1.0', uptime_secs: 1 },
    }));
    this.on('GET /layout', () => (this.layout ? { body: this.layout } : { status: 404 }));
    this.on('GET /zones', () => ({ body: { zones: this.zones } }));
    this.on('GET /sinks', () => ({ body: { sinks: [], ...this.topics.sinks, active: [] } }));
    this.on('GET /transport/playback-status', () => ({ body: this.topics.transport }));
    this.on('GET /queue', () => ({ body: this.topics.queue }));
    this.on('GET /room-noise', () => ({ body: this.roomNoise }));
    this.on('POST /room-noise', (body) => {
      Object.assign(this.roomNoise, body);
      return { body: this.roomNoise };
    });
    this.on('GET /processing', () => ({ body: this.topics.config.processing }));
    this.on('POST /processing', (body) => {
      this.change('config', { processing: body as Schemas['ProcessingConfig'] });
      return { body };
    });
    this.on('POST /seats/current', (body) => {
      const to = body as { id?: string; right_m?: number; front_m?: number };
      const { saved } = this.topics.seats;
      const { right_m = 0, front_m = 0 } = to.id ? (saved.find((s) => s.id === to.id) ?? {}) : to;
      const same = saved.find((s) => s.right_m === right_m && s.front_m === front_m);
      const id = right_m === 0 && front_m === 0 ? 'main' : (same?.id ?? null);
      this.change('seats', { current: { right_m, front_m, id } });
      return { body: this.topics.seats };
    });
    this.on('POST /seats', (body) => {
      const { name } = body as { name: string };
      const { current, saved } = this.topics.seats;
      const seat = { id: name.toLowerCase(), name, ...pickPlace(current) };
      this.change('seats', {
        saved: [...saved, seat],
        current: { ...current, id: seat.id },
      });
      return { status: 201, body: this.topics.seats };
    });
    this.onAny('DELETE', /^\/seats\/(.+)$/, (id) => {
      const { current, saved } = this.topics.seats;
      this.change('seats', {
        saved: saved.filter((s) => s.id !== id),
        current: current.id === id ? { ...current, id: null } : current,
      });
      return { status: 204 };
    });
    this.on('POST /transport/play', () => {
      if (this.topics.transport.file === null) {
        return { status: 409, body: { error: 'no file loaded' } };
      }
      return this.setTransport('Playing');
    });
    this.on('POST /transport/pause', () => this.setTransport('Paused'));
    this.on('POST /transport/stop', () => this.setTransport('Stopped'));
    this.on('POST /transport/load-file', (body) => {
      const { file_path: file } = body as Schemas['LoadFileRequest'];
      this.change('transport', { file, channels: 2, total_samples: 480_000 });
      this.change('position', { position: 0, total_samples: 480_000 });
      return { body: { success: true, file, status: 'loaded' } };
    });
  }

  /** Answer `route` (`POST /queue`) with `handler`: no `body` is an empty answer. */
  on(route: string, handler: Handler): void {
    this.handlers.set(route, handler);
  }

  /** For paths with a part that varies: `handler` gets what `path`'s first group matched. */
  onAny(method: string, path: RegExp, handler: (part: string) => Reply): void {
    this.patterns.push({ method, path, handler });
  }

  /** A store that uses this daemon. Not started: `DaemonProvider` or `start()` does that. */
  store(connection: Partial<DaemonConnection> | null = {}): DaemonStore {
    return new DaemonStore(connection && { address: ADDRESS, token: null, ...connection }, {
      fetch: this.fetch,
      webSocket: this.webSocket,
      random: () => 1,
    });
  }

  /** Change part of a topic's state and tell every client that takes it. */
  change<T extends keyof TopicData>(topic: T, part: Partial<TopicData[T]>): void {
    this.topics[topic] = { ...this.topics[topic], ...part };
    const text = this.message(topic, this.topics[topic]);
    for (const socket of this.open) if (socket.topics.has(topic)) socket.deliver(text);
  }

  /** The connections that are open now. */
  get open(): MockSocket[] {
    return this.sockets.filter((s) => s.readyState === WebSocket.OPEN);
  }

  /** Close every connection from the daemon's side, as a restart does. */
  drop(): void {
    this.seq = 0;
    for (const socket of this.open) socket.closeByDaemon();
  }

  message(type: string, data: unknown): string {
    return JSON.stringify({ type, seq: ++this.seq, ts_ms: Date.now(), data });
  }

  readonly fetch: typeof globalThis.fetch = async (input, init) => {
    const url = new URL(String(input));
    const method = init?.method ?? 'GET';
    const path = url.pathname.replace('/api/v1', '');
    const route = `${method} ${path}`;
    this.requests.push(route);
    await Promise.resolve();
    init?.signal?.throwIfAborted();
    if (!this.up) throw new TypeError('fetch failed');
    const authorization = new Headers(init?.headers).get('authorization');
    if (this.token !== null && authorization !== `Bearer ${this.token}`) {
      const error = authorization ? 'the API token is wrong' : 'this request needs the API token';
      return Response.json({ error }, { status: 401 });
    }
    const body: unknown = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined;
    const answer = this.answer(route, method, path, body, url) ?? { status: 404 };
    if (answer.text !== undefined) return new Response(answer.text);
    if (answer.picture !== undefined) return new Response(answer.picture);
    return answer.body === undefined
      ? new Response(null, { status: answer.status ?? 200 })
      : Response.json(answer.body, { status: answer.status ?? 200 });
  };

  private answer(route: string, method: string, path: string, body: unknown, url: URL): Reply {
    const handler = this.handlers.get(route);
    if (handler) return handler(body, url);
    for (const pattern of this.patterns) {
      const part = pattern.method === method ? pattern.path.exec(path)?.[1] : undefined;
      if (part !== undefined) return pattern.handler(decodeURIComponent(part));
    }
    return undefined;
  }

  readonly webSocket = (_url: string, protocols: string[]): WebSocket => {
    const socket = new MockSocket(this, protocols);
    this.sockets.push(socket);
    // A real one is a full `WebSocket`; the app uses only what `MockSocket` has.
    return socket as unknown as WebSocket;
  };

  private setTransport(transport_state: Schemas['PlaybackStatus']['transport_state']) {
    this.change('transport', { transport_state });
    this.change('position', { transport_state });
    return {};
  }
}

class MockSocket {
  readyState: number = WebSocket.CONNECTING;
  onmessage: ((event: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  /** The topics this client gets. */
  topics = new Set<string>();
  /** What the client sent. */
  readonly sent: { type: string; topics: string[]; meter_hz?: number }[] = [];
  readonly protocols: string[];
  private readonly daemon: MockDaemon;

  constructor(daemon: MockDaemon, protocols: string[]) {
    this.daemon = daemon;
    this.protocols = protocols;
    queueMicrotask(() => {
      this.connect();
    });
  }

  private connect(): void {
    if (this.readyState !== WebSocket.CONNECTING || this.daemon.silent) return;
    const { token, up, acceptsEvents, topics } = this.daemon;
    const allowed = token === null || this.protocols.includes(`bearer.${token}`);
    if (!up || !acceptsEvents || !allowed) {
      this.closeByDaemon();
      return;
    }
    this.readyState = WebSocket.OPEN;
    const all = Object.keys(topics) as (keyof TopicData)[];
    const defaults = all.filter((t) => t !== 'meters');
    this.topics = new Set(defaults);
    this.deliver(
      this.daemon.message('hello', {
        version: '0.1.0',
        topics: all,
        subscribed: defaults,
        meter_hz: 10,
      }),
    );
    for (const topic of defaults) this.deliver(this.daemon.message(topic, topics[topic]));
  }

  send(text: string): void {
    const message = JSON.parse(text) as (typeof this.sent)[number];
    this.sent.push(message);
    this.topics = new Set(message.topics);
    this.deliver(this.daemon.message('subscribed', message));
  }

  deliver(data: string): void {
    this.onmessage?.({ data });
  }

  close(): void {
    this.readyState = WebSocket.CLOSED;
  }

  closeByDaemon(): void {
    this.readyState = WebSocket.CLOSED;
    this.onclose?.();
  }
}
