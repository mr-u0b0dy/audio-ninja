/**
 * The daemon's live events (`docs-site/src/content/docs/api/events.md`): one WebSocket that sends each
 * topic's current state on connect, then every change. This keeps it open: it notices a dead
 * connection, reconnects with backoff, and stops when the daemon refuses the token.
 */
import { API_PREFIX, ApiError, BAD_TOKEN } from './client';
import type { Schemas } from './client';

/** What each topic carries. A new daemon topic gets a line here and in `STATE_TOPICS`. */
export interface TopicData {
  transport: Schemas['PlaybackStatus'];
  position: Schemas['PositionEvent'];
  meters: Schemas['AudioLevels'];
  sinks: Schemas['SinksEvent'];
  speakers: Schemas['SpeakersEvent'];
  seats: Schemas['Seats'];
  calibration: Schemas['CalibrationStatus'];
  placement: Schemas['Placement'];
  config: Schemas['ConfigEvent'];
  queue: Schemas['QueueView'];
  playlists: Schemas['Playlists'];
  receivers: Schemas['ReceiversView'];
  now_playing: Schemas['NowPlaying'];
  updates: Schemas['Updates'];
}
export type Topic = keyof TopicData;
export type TopicEvent = { [T in Topic]: { type: T; seq: number; data: TopicData[T] } }[Topic];

/** The topics the daemon sends unasked: all but the meters. */
export const STATE_TOPICS = [
  'transport',
  'position',
  'sinks',
  'speakers',
  'seats',
  'calibration',
  'placement',
  'config',
  'queue',
  'playlists',
  'receivers',
  'now_playing',
  'updates',
] as const satisfies readonly Exclude<Topic, 'meters'>[];

const TOPICS: ReadonlySet<string> = new Set<Topic>([...STATE_TOPICS, 'meters']);

export type ConnectionStatus =
  | { phase: 'stopped' }
  | { phase: 'connecting' }
  | { phase: 'live'; version: string }
  /** Lost or not found yet; `retryAt` (ms since 1970) is null while a try is under way. */
  | { phase: 'retrying'; error: ApiError; retryAt: number | null }
  /** The daemon wants its token, or this one is wrong. Nothing is retried until it changes. */
  | { phase: 'unauthorized'; error: ApiError };

/** The daemon sends something at least every 15 s; this much silence means it is gone. */
export const SILENCE_LIMIT_MS = 45_000;
/** Longest wait for the first message of a new connection. */
export const CONNECT_LIMIT_MS = 10_000;
export const FIRST_RETRY_MS = 1_000;
export const MAX_RETRY_MS = 30_000;

export type WebSocketFactory = (url: string, protocols: string[]) => WebSocket;

export interface EventStreamOptions {
  address: string;
  token: string | null;
  onStatus: (status: ConnectionStatus) => void;
  onEvent: (event: TopicEvent) => void;
  /**
   * Any plain API call. Browsers don't say why a WebSocket failed to open, so this finds out:
   * it rejects with the `ApiError` that explains it.
   */
  probe: () => Promise<unknown>;
  /** For tests. */
  webSocket?: WebSocketFactory;
  random?: () => number;
}

export class EventStream {
  private readonly options: EventStreamOptions;
  private socket: WebSocket | null = null;
  private status: ConnectionStatus = { phase: 'stopped' };
  private watchdog: ReturnType<typeof setTimeout> | undefined;
  private retryTimer: ReturnType<typeof setTimeout> | undefined;
  private failures = 0;
  /** The last `seq` seen per topic on this connection; the numbers restart with the daemon. */
  private seen = new Map<string, number>();
  /** Every topic this daemon has, from its hello. */
  private topics: string[] = [];
  private meterHz: number | null = null;

  constructor(options: EventStreamOptions) {
    this.options = options;
  }

  start(): void {
    if (this.status.phase !== 'stopped') return;
    this.failures = 0;
    this.setStatus({ phase: 'connecting' });
    this.open();
  }

  stop(): void {
    this.close();
    this.setStatus({ phase: 'stopped' });
  }

  /** Try now instead of waiting out the backoff, such as when the network comes back. */
  retryNow(): void {
    if (this.status.phase !== 'retrying' || this.status.retryAt === null) return;
    this.failures = 0;
    this.retry();
  }

  /** The daemon refused the token on another call: this one's connection is no good either. */
  refuse(error: ApiError): void {
    if (this.status.phase === 'stopped' || this.status.phase === 'unauthorized') return;
    this.close();
    this.setStatus({ phase: 'unauthorized', error });
  }

  /** Meter updates per second (1 to 20), or null for none. Kept across reconnects. */
  setMeters(hz: number | null): void {
    if (hz === this.meterHz) return;
    this.meterHz = hz;
    if (this.status.phase === 'live') this.subscribe();
  }

  private subscribe(): void {
    const topics = this.topics.filter((t) => t !== 'meters');
    if (this.meterHz !== null) topics.push('meters');
    this.socket?.send(
      JSON.stringify({
        type: 'subscribe',
        topics,
        ...(this.meterHz === null ? {} : { meter_hz: this.meterHz }),
      }),
    );
  }

  private open(): void {
    const { address, token, webSocket = (u, p) => new WebSocket(u, p) } = this.options;
    const url = `${address.replace(/^http/, 'ws')}${API_PREFIX}/events`;
    this.seen.clear();
    let socket: WebSocket;
    try {
      // Browsers can't set Authorization on a WebSocket, so the token goes as a subprotocol.
      // No `topics`: the daemon then sends every topic it has except the meters.
      socket = webSocket(url, token ? [`bearer.${token}`] : []);
    } catch (cause) {
      // The browser refused before anything was sent: with a token, for a character in it.
      void this.failed(
        token
          ? new ApiError('unauthorized', BAD_TOKEN, 0, { cause })
          : new ApiError('unreachable', "The daemon's live updates didn't open", 0, { cause }),
      );
      return;
    }
    this.socket = socket;
    this.feedWatchdog(CONNECT_LIMIT_MS);
    // Each handler checks it is still the current socket: a closed one can speak late.
    socket.onmessage = (message: MessageEvent) => {
      if (this.socket !== socket) return;
      this.receive(message.data);
    };
    socket.onclose = () => {
      if (this.socket === socket) this.lost();
    };
  }

  private receive(raw: unknown): void {
    let message: { type?: unknown; seq?: unknown; data?: unknown } | null;
    try {
      message = JSON.parse(String(raw)) as typeof message;
    } catch {
      return;
    }
    if (!message || typeof message.type !== 'string') return;
    this.feedWatchdog(SILENCE_LIMIT_MS);

    if (message.type === 'hello') {
      const hello = message.data as Schemas['HelloEvent'];
      this.failures = 0;
      this.topics = hello.topics;
      this.setStatus({ phase: 'live', version: hello.version });
      if (this.meterHz !== null) this.subscribe();
      return;
    }
    // subscribed, heartbeat and error need nothing; after lagged the daemon resends the state.
    if (!TOPICS.has(message.type) || typeof message.seq !== 'number') return;
    if (message.seq <= (this.seen.get(message.type) ?? -1)) return;
    this.seen.set(message.type, message.seq);
    this.options.onEvent(message as unknown as TopicEvent);
  }

  private feedWatchdog(limit: number): void {
    clearTimeout(this.watchdog);
    this.watchdog = setTimeout(() => {
      this.lost();
    }, limit);
  }

  private lost(): void {
    const wasLive = this.status.phase === 'live';
    this.close();
    if (wasLive) {
      this.scheduleRetry(new ApiError('unreachable', 'The connection to the daemon was lost'));
    } else {
      // Kept only if plain calls work, as when the daemon has no room for another client.
      void this.failed(new ApiError('unreachable', "The daemon's live updates didn't open"));
    }
  }

  /** A connection never got going: ask over HTTP why, then retry or stop. */
  private async failed(fallback: ApiError): Promise<void> {
    const attempt = this.failures;
    let error = fallback;
    try {
      await this.options.probe();
    } catch (cause) {
      if (cause instanceof ApiError) error = cause;
    }
    // Stopped, refused or restarted while asking.
    const waiting =
      this.status.phase === 'connecting' ||
      (this.status.phase === 'retrying' && this.status.retryAt === null);
    if (!waiting || this.socket || attempt !== this.failures) return;
    if (error.kind === 'unauthorized') this.refuse(error);
    else this.scheduleRetry(error);
  }

  private scheduleRetry(error: ApiError): void {
    const ceiling = Math.min(FIRST_RETRY_MS * 2 ** this.failures, MAX_RETRY_MS);
    this.failures++;
    // Between half and all of it, so that many clients don't return at the same moment.
    const delay = Math.round(ceiling * (0.5 + 0.5 * (this.options.random ?? Math.random)()));
    this.retryTimer = setTimeout(() => {
      this.retry();
    }, delay);
    this.setStatus({ phase: 'retrying', error, retryAt: Date.now() + delay });
  }

  private retry(): void {
    clearTimeout(this.retryTimer);
    if (this.status.phase !== 'retrying') return;
    this.setStatus({ ...this.status, retryAt: null });
    this.open();
  }

  private close(): void {
    clearTimeout(this.watchdog);
    clearTimeout(this.retryTimer);
    const socket = this.socket;
    this.socket = null;
    socket?.close();
  }

  private setStatus(status: ConnectionStatus): void {
    if (this.status.phase === 'stopped' && status.phase === 'stopped') return;
    this.status = status;
    this.options.onStatus(status);
  }
}
