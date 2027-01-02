/**
 * What the daemon is doing right now, in one place for every screen.
 *
 * The daemon sends each topic's state when the event stream opens and again on every change,
 * so nothing is polled. Three things no event carries in full (the layout with its names and
 * positions, every sink there is, the stereo zones) are read over HTTP on connect, and again
 * when an event says they may have changed.
 *
 * `getState()` returns the same object until something changes, and a change replaces only the
 * slices it touches, so components can compare slices with `===`. After a lost connection the
 * last state stays, with `connection` saying it is old.
 */
import { ApiClient, ApiError } from './client';
import type { ApiClientOptions, Schemas } from './client';
import type { DaemonConnection } from './connection';
import { EventStream } from './events';
import type { ConnectionStatus, EventStreamOptions, TopicData, TopicEvent } from './events';

/** Read over HTTP. `null` means the daemon has none. */
export interface ResourceData {
  layout: Schemas['SpeakerLayout'] | null;
  sinkList: Awaited<ReturnType<typeof readSinks>>;
  zones: Schemas['Zones'];
}
export type ResourceName = keyof ResourceData;

/** A slice is `undefined` until the daemon has sent it. */
export type DaemonState = {
  connection: ConnectionStatus;
  /** Why a resource couldn't be read, until it is. The last good value stays. */
  problems: { readonly [R in ResourceName]?: ApiError | undefined };
} & { [T in keyof TopicData]: TopicData[T] | undefined } & {
  [R in ResourceName]: ResourceData[R] | undefined;
};

const EMPTY: DaemonState = {
  connection: { phase: 'stopped' },
  problems: {},
  transport: undefined,
  position: undefined,
  meters: undefined,
  sinks: undefined,
  speakers: undefined,
  seats: undefined,
  calibration: undefined,
  placement: undefined,
  config: undefined,
  queue: undefined,
  playlists: undefined,
  receivers: undefined,
  now_playing: undefined,
  updates: undefined,
  layout: undefined,
  sinkList: undefined,
  zones: undefined,
};

const readSinks = (api: ApiClient) => api.get('/sinks');

const READ: { [R in ResourceName]: (api: ApiClient) => Promise<ResourceData[R]> } = {
  layout: (api) =>
    api.get('/layout').catch((error: unknown) => {
      if (error instanceof ApiError && error.status === 404) return null;
      throw error;
    }),
  sinkList: readSinks,
  zones: (api) => api.get('/zones'),
};

/** The parts of the events each resource follows from: when one changes, it is read again. */
const FOLLOWS: Record<ResourceName, (state: DaemonState) => unknown> = {
  layout: ({ speakers, config }) => [
    speakers?.layout_speakers,
    speakers?.active_layout,
    config?.stored?.config?.layout,
  ],
  // Not the batteries: to read this, the daemon looks for devices.
  sinkList: ({ sinks, speakers, config }) => [
    { ...sinks, batteries: undefined },
    speakers?.discovered,
    config?.stored?.config?.http_streams,
  ],
  zones: ({ sinks, config }) => [sinks?.active, config?.stored?.config?.zones],
};
const RESOURCES = Object.keys(FOLLOWS) as ResourceName[];

/** Events come in bursts (all topics on connect); wait this long and read once. */
const SETTLE_MS = 30;

/** A daemon on the same network answers at once; a wrong address may never. */
const CHECK_LIMIT_MS = 8_000;

/** Stands for no daemon, before the first one is chosen. Nothing is ever sent there. */
const NOWHERE: DaemonConnection = { address: 'http://nowhere.invalid', token: null };

/** Meter updates per second while something shows them. */
const METER_HZ = 10;

export type StoreOptions = Pick<ApiClientOptions, 'fetch'> &
  Pick<EventStreamOptions, 'webSocket' | 'random'>;

/** One daemon at one address: replaced as a whole when the user picks another. */
interface Session {
  api: ApiClient;
  stream: EventStream;
  /** What each resource was last read for (`FOLLOWS`, as JSON). */
  readFor: Partial<Record<ResourceName, string>>;
  /** Reads under way, and whether another was asked for meanwhile. */
  reading: Map<ResourceName, { again: boolean; done: Promise<void> }>;
}

export class DaemonStore {
  private readonly options: StoreOptions;
  private readonly listeners = new Set<() => void>();
  private state: DaemonState = EMPTY;
  private session: Session;
  private current: DaemonConnection;
  private started = false;
  private meterUsers = 0;
  private settle: ReturnType<typeof setTimeout> | undefined;

  /** With `null` it follows no daemon, and its connection is `stopped`, until `connect`. */
  constructor(connection: DaemonConnection | null, options: StoreOptions = {}) {
    this.options = options;
    this.current = connection ?? NOWHERE;
    this.session = this.newSession(this.current);
  }

  /** Calls to the daemon this store follows. Its answers show up here through events. */
  get api(): ApiClient {
    return this.session.api;
  }

  get daemon(): DaemonConnection {
    return this.current;
  }

  /** Whether there is a daemon to follow: always, but for a phone that hasn't connected yet. */
  get chosen(): boolean {
    return this.current !== NOWHERE;
  }

  readonly getState = (): DaemonState => this.state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  start(): void {
    if (this.started) return;
    this.started = true;
    if (this.chosen) this.session.stream.start();
  }

  stop(): void {
    this.started = false;
    clearTimeout(this.settle);
    this.session.stream.stop();
  }

  /** Follow another daemon, or the same one with a new token. */
  connect(connection: DaemonConnection): void {
    const sameDaemon = connection.address === this.current.address;
    const wasStarted = this.started;
    this.stop();
    this.current = connection;
    this.session = this.newSession(connection);
    // Another daemon's state would be wrong, not just old.
    if (!sameDaemon) this.set(EMPTY);
    if (wasStarted) this.start();
  }

  /**
   * Whether `connection` works, without switching to it: rejects with the `ApiError` that says
   * why not. For the pairing screen.
   */
  async check(connection: DaemonConnection, signal?: AbortSignal): Promise<void> {
    const { fetch } = this.options;
    const api = new ApiClient({ ...connection, ...(fetch ? { fetch } : {}) });
    await api.get('/status', { timeoutMs: CHECK_LIMIT_MS, ...(signal ? { signal } : {}) });
  }

  /** Try a lost connection again now, not when the wait is over. */
  retryNow(): void {
    this.session.stream.retryNow();
  }

  /**
   * Read a resource again: after an error, or after a change no event reports (moving a
   * speaker when the daemon runs with `--no-config`). Resolves when it is in the state;
   * failures go to `problems`.
   */
  refresh(name: ResourceName): Promise<void> {
    const session = this.session;
    const running = session.reading.get(name);
    if (running) {
      running.again = true;
      return running.done;
    }
    const read = { again: false, done: Promise.resolve() };
    session.reading.set(name, read);
    read.done = this.read(session, name, read);
    return read.done;
  }

  /** Get meter events until the returned function is called. Use `useMeters` in components. */
  readonly watchMeters = (): (() => void) => {
    this.meterUsers++;
    this.syncMeters();
    let released = false;
    return () => {
      if (released) return;
      released = true;
      this.meterUsers--;
      this.syncMeters();
    };
  };

  private syncMeters(): void {
    this.session.stream.setMeters(this.meterUsers > 0 ? METER_HZ : null);
    if (this.meterUsers === 0) this.clearMeters();
  }

  /** Old levels would look like sound. */
  private clearMeters(): void {
    if (this.state.meters !== undefined) this.set({ ...this.state, meters: undefined });
  }

  private newSession({ address, token }: DaemonConnection): Session {
    const api = new ApiClient({
      address,
      token,
      onUnauthorized: (error) => {
        stream.refuse(error);
      },
      ...(this.options.fetch ? { fetch: this.options.fetch } : {}),
    });
    const stream: EventStream = new EventStream({
      address,
      token,
      probe: () => api.get('/status', { timeoutMs: 5_000 }),
      onStatus: (connection) => {
        if (this.session === session) this.onStatus(connection);
      },
      onEvent: (event) => {
        if (this.session === session) this.onEvent(event);
      },
      ...(this.options.webSocket ? { webSocket: this.options.webSocket } : {}),
      ...(this.options.random ? { random: this.options.random } : {}),
    });
    const session: Session = { api, stream, readFor: {}, reading: new Map() };
    if (this.meterUsers > 0) stream.setMeters(METER_HZ);
    return session;
  }

  private onStatus(connection: ConnectionStatus): void {
    // Anything can have changed while disconnected, so read it all again.
    if (connection.phase === 'live') this.session.readFor = {};
    else this.clearMeters();
    this.set({ ...this.state, connection });
  }

  private onEvent({ type, data }: TopicEvent): void {
    if (type === 'meters' && this.meterUsers === 0) return;
    this.set({ ...this.state, [type]: data });
    if (type !== 'sinks' && type !== 'speakers' && type !== 'config') return;
    clearTimeout(this.settle);
    this.settle = setTimeout(() => {
      this.readChanged();
    }, SETTLE_MS);
  }

  private readChanged(): void {
    for (const name of RESOURCES) {
      const key = JSON.stringify(FOLLOWS[name](this.state));
      if (this.session.readFor[name] === key) continue;
      this.session.readFor[name] = key;
      void this.refresh(name);
    }
  }

  private async read(session: Session, name: ResourceName, read: { again: boolean }) {
    try {
      do {
        read.again = false;
        let change: Partial<DaemonState> = {};
        let problem: ApiError | undefined;
        try {
          change = { [name]: await READ[name](session.api) };
        } catch (error) {
          if (!(error instanceof ApiError)) throw error;
          problem = error;
        }
        if (this.session !== session) return;
        const problems = { ...this.state.problems, [name]: problem };
        this.set({ ...this.state, ...change, problems });
      } while (read.again);
    } finally {
      session.reading.delete(name);
    }
  }

  private set(state: DaemonState): void {
    this.state = state;
    for (const listener of [...this.listeners]) listener();
  }
}
