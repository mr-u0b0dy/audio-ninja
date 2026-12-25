import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { MockDaemon } from '../test/mockDaemon';
import { CONNECT_LIMIT_MS, SILENCE_LIMIT_MS } from './events';
import type { DaemonStore } from './store';

/** Long enough for a burst of events to settle and the reads after it, short of any retry. */
const SOON = 100;

let daemon: MockDaemon;
let store: DaemonStore;

const pass = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const phase = () => store.getState().connection.phase;
const reads = () => daemon.requests.filter((r) => r.startsWith('GET')).sort();

async function start(connection: Parameters<MockDaemon['store']>[0] = {}) {
  store = daemon.store(connection);
  store.start();
  await pass(SOON);
}

beforeEach(() => {
  vi.useFakeTimers();
  daemon = new MockDaemon();
});
afterEach(() => {
  store.stop();
  vi.useRealTimers();
});

describe('connecting', () => {
  it('loads everything once, then stays quiet', async () => {
    store = daemon.store();
    expect(phase()).toBe('stopped');
    store.start();
    expect(phase()).toBe('connecting');
    expect(store.getState().transport).toBeUndefined();

    await pass(SOON);
    const state = store.getState();
    expect(state.connection).toEqual({ phase: 'live', version: '0.1.0' });
    for (const [topic, data] of Object.entries(daemon.topics)) {
      expect(state[topic as keyof typeof daemon.topics]).toEqual(
        topic === 'meters' ? undefined : data,
      );
    }
    expect(state.layout?.speakers.map((s) => s.name)).toEqual(['Front left', 'Front right']);
    expect(state.zones).toEqual({ zones: [] });
    expect(state.sinkList?.default_sink).toBe('null:8');
    expect(reads()).toEqual(['GET /layout', 'GET /sinks', 'GET /zones']);

    // 10 minutes of heartbeats: no polling, no reconnect.
    for (let i = 0; i < 40; i++) {
      await pass(15_000);
      daemon.open[0]?.deliver(daemon.message('heartbeat', {}));
    }
    expect(reads()).toHaveLength(3);
    expect(daemon.sockets).toHaveLength(1);
  });

  it('tells "no layout" from "not read yet"', async () => {
    daemon.layout = null;
    store = daemon.store();
    expect(store.getState().layout).toBeUndefined();
    store.start();
    await pass(SOON);
    expect(store.getState().layout).toBeNull();
    expect(store.getState().problems).toEqual({});
  });
});

describe('events', () => {
  it('replace only the slice they are about', async () => {
    await start();
    const before = store.getState();
    const listener = vi.fn();
    store.subscribe(listener);
    daemon.change('position', { position: 480 });
    const after = store.getState();
    expect(after.position?.position).toBe(480);
    expect(after.transport).toBe(before.transport);
    expect(after.layout).toBe(before.layout);
    expect(listener).toHaveBeenCalledOnce();
  });

  it('show what a call did', async () => {
    daemon.topics.transport.file = '/music/song.flac';
    await start();
    await store.api.post('/transport/play');
    expect(store.getState().transport?.transport_state).toBe('Playing');
  });

  it('that arrive twice or out of order are ignored', async () => {
    await start();
    const socket = daemon.open[0];
    const older = daemon.message('queue', { items: [], current: 'old', current_index: null });
    daemon.change('queue', { current: 'new' });
    socket?.deliver(older);
    expect(store.getState().queue?.current).toBe('new');
  });

  it('of unknown topics, or that are not JSON, are ignored', async () => {
    await start();
    const before = store.getState();
    daemon.open[0]?.deliver(daemon.message('something-new', { a: 1 }));
    daemon.open[0]?.deliver('not json');
    daemon.open[0]?.deliver('null');
    expect(store.getState()).toBe(before);
  });

  it('read again what they changed, once per burst', async () => {
    await start();
    daemon.requests.length = 0;
    daemon.zones = ['http:kitchen'];
    const stored = daemon.topics.config.stored;
    if (!stored) throw new Error('the mock has a setup');
    daemon.change('config', { stored: { ...stored, config: { version: 3, zones: daemon.zones } } });
    daemon.change('sinks', { active: [{ id: 'null:8', channels: 2, master: true }] });
    await pass(SOON);
    expect(reads()).toEqual(['GET /sinks', 'GET /zones']);
    expect(store.getState().zones?.zones).toEqual(['http:kitchen']);
  });

  it("don't cause reads when only the volume moved", async () => {
    await start();
    daemon.requests.length = 0;
    const { processing } = daemon.topics.config;
    daemon.change('config', { processing: { ...processing, volume_db: -12 } });
    await pass(SOON);
    expect(store.getState().config?.processing.volume_db).toBe(-12);
    expect(reads()).toEqual([]);
  });
});

describe('a resource that fails to load', () => {
  it('keeps the last value, says why, and can be read again', async () => {
    await start();
    const layout = store.getState().layout;
    daemon.on('GET /layout', () => ({ status: 500, body: { error: 'engine is busy' } }));
    await store.refresh('layout');
    expect(store.getState().layout).toBe(layout);
    expect(store.getState().problems.layout).toMatchObject({ message: 'engine is busy' });

    daemon.on('GET /layout', () => ({ body: { name: 'den', speakers: [] } }));
    await store.refresh('layout');
    expect(store.getState().layout?.name).toBe('den');
    expect(store.getState().problems).toEqual({});
  });

  it('asked for again while loading is read once more, not many times', async () => {
    await start();
    daemon.requests.length = 0;
    await Promise.all([store.refresh('zones'), store.refresh('zones'), store.refresh('zones')]);
    expect(reads()).toEqual(['GET /zones', 'GET /zones']);
  });
});

describe('a lost connection', () => {
  it('keeps the last state, then reconnects and catches up', async () => {
    await start();
    daemon.drop();
    expect(store.getState().connection).toMatchObject({
      phase: 'retrying',
      error: { kind: 'unreachable' },
      retryAt: Date.now() + 1000,
    });
    expect(store.getState().transport).toBeDefined();

    daemon.topics.queue = { items: [{ id: 'a' }], current: null, current_index: null };
    daemon.zones = ['http:den'];
    await pass(1000 + SOON);
    expect(phase()).toBe('live');
    // The restarted daemon counts seq from 1 again: that must not look like old news.
    expect(store.getState().queue?.items).toEqual([{ id: 'a' }]);
    expect(store.getState().zones?.zones).toEqual(['http:den']);
  });

  it('is retried ever more slowly, at most every 30 s', async () => {
    daemon.up = false;
    await start();
    expect(store.getState().connection).toMatchObject({
      phase: 'retrying',
      error: { message: "Can't reach the daemon at 127.0.0.1:8080" },
    });
    const starts: number[] = [];
    let count = daemon.sockets.length;
    const begin = Date.now();
    for (let t = 0; t < 1300; t++) {
      await pass(100);
      if (daemon.sockets.length > count) starts.push(Math.round((Date.now() - begin) / 1000));
      count = daemon.sockets.length;
    }
    expect(starts).toEqual([1, 3, 7, 15, 31, 61, 91, 121]);

    daemon.up = true;
    await pass(30_000);
    expect(phase()).toBe('live');
    // Found again, so the next loss starts from a short wait.
    daemon.drop();
    expect(store.getState().connection).toMatchObject({ retryAt: Date.now() + 1000 });
  });

  it('can be retried at once', async () => {
    daemon.up = false;
    await start();
    await pass(20_000);
    daemon.up = true;
    store.retryNow();
    await pass(SOON);
    expect(phase()).toBe('live');
    expect(daemon.open).toHaveLength(1);
  });

  it('is noticed when the daemon goes silent', async () => {
    await start();
    await pass(SILENCE_LIMIT_MS - SOON - 1);
    expect(phase()).toBe('live');
    await pass(1);
    expect(phase()).toBe('retrying');
    expect(daemon.open).toHaveLength(0);
  });

  it('is noticed when a new connection never says hello', async () => {
    daemon.silent = true;
    await start();
    await pass(CONNECT_LIMIT_MS - SOON - 1);
    expect(phase()).toBe('connecting');
    await pass(1);
    expect(phase()).toBe('retrying');
  });

  it('says so when only the live updates are refused', async () => {
    daemon.acceptsEvents = false;
    await start();
    expect(store.getState().connection).toMatchObject({
      phase: 'retrying',
      error: { message: "The daemon's live updates didn't open" },
    });
  });
});

describe('the token', () => {
  it('goes with requests and the event stream', async () => {
    daemon.token = 's3cret';
    await start({ token: 's3cret' });
    expect(phase()).toBe('live');
    expect(daemon.sockets[0]?.protocols).toEqual(['bearer.s3cret']);
    expect(store.getState().layout).toBeDefined();
  });

  it.each([null, 'wrong', 'two words'])('stops retrying when %s is refused', async (token) => {
    daemon.token = 's3cret';
    await start({ token });
    expect(store.getState().connection).toMatchObject({
      phase: 'unauthorized',
      error: { kind: 'unauthorized' },
    });
    const tries = daemon.sockets.length;
    await pass(120_000);
    expect(daemon.sockets).toHaveLength(tries);

    store.connect({ ...store.daemon, token: 's3cret' });
    await pass(SOON);
    expect(phase()).toBe('live');
  });

  it('changed on the daemon while connected is noticed by the next call', async () => {
    daemon.token = 'old';
    await start({ token: 'old' });
    daemon.token = 'new';
    await expect(store.api.post('/transport/pause')).rejects.toMatchObject({
      kind: 'unauthorized',
    });
    expect(phase()).toBe('unauthorized');
    expect(daemon.open).toHaveLength(0);
  });
});

describe('choosing another daemon', () => {
  it("drops the first one's state and events", async () => {
    await start();
    const old = daemon.sockets[0];
    daemon.requests.length = 0;
    store.connect({ address: 'http://den.local:8080', token: null });
    expect(store.getState()).toMatchObject({ connection: { phase: 'connecting' } });
    expect(store.getState().transport).toBeUndefined();
    await pass(SOON);
    expect(phase()).toBe('live');

    old?.deliver(daemon.message('queue', { items: [{ id: 'old' }] }));
    old?.closeByDaemon();
    expect(phase()).toBe('live');
    expect(store.getState().queue?.items).toEqual([]);
  });
});

describe('meters', () => {
  it('are asked for only while something watches', async () => {
    await start();
    const socket = daemon.open[0];
    expect(socket?.topics.has('meters')).toBe(false);

    const first = store.watchMeters();
    const second = store.watchMeters();
    expect(socket?.sent).toEqual([
      { type: 'subscribe', topics: expect.arrayContaining(['queue', 'meters']), meter_hz: 10 },
    ]);
    daemon.change('meters', { clipping: true });
    expect(store.getState().meters?.clipping).toBe(true);

    first();
    first();
    expect(store.getState().meters).toBeDefined();
    second();
    expect(store.getState().meters).toBeUndefined();
    expect(socket?.topics.has('meters')).toBe(false);
    expect(socket?.topics.has('transport')).toBe(true);
  });

  it('go out with the connection and come back with it', async () => {
    await start();
    store.watchMeters();
    daemon.change('meters', { clipping: true });
    daemon.drop();
    expect(store.getState().meters).toBeUndefined();
    await pass(1000 + SOON);
    daemon.change('meters', { clipping: false });
    expect(store.getState().meters?.clipping).toBe(false);
  });
});

describe('stopping', () => {
  it('closes the connection and leaves no timer', async () => {
    await start();
    daemon.change('sinks', { default_sink: 'cpal:default' });
    store.stop();
    expect(phase()).toBe('stopped');
    expect(daemon.open).toHaveLength(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('while asking why it failed stays stopped', async () => {
    daemon.up = false;
    store = daemon.store();
    store.start();
    store.stop();
    await pass(60_000);
    expect(phase()).toBe('stopped');
    expect(daemon.sockets).toHaveLength(1);
  });
});
