import { expect, it, vi } from 'vitest';

import type { Schemas } from '../../api';
import { ApiError } from '../../api';
import { addSources, track } from '../../test/sources';
import { MockDaemon } from '../../test/mockDaemon';
import { Uploader } from './uploads';

const file = (name: string, size = 5) => new File(['x'.repeat(size)], name);
const stored = (f: File): Schemas['LibraryTrack'] => track(`uploads/${f.name}`);

/** Uploads that the test finishes. */
function setup(daemon = addSources(new MockDaemon())) {
  const running: {
    name: string;
    progress: (part: number) => void;
    done: () => void;
    fail: (error: unknown) => void;
    signal: AbortSignal;
  }[] = [];
  const uploader = new Uploader(daemon.store(), (_, f, options) => {
    return new Promise((resolve, reject) => {
      const signal = options?.signal ?? new AbortController().signal;
      signal.addEventListener('abort', () => {
        reject(signal.reason as Error);
      });
      running.push({
        name: f.name,
        progress: (part) => options?.onProgress?.(part),
        done: () => {
          resolve(stored(f));
        },
        fail: reject,
        signal,
      });
    });
  });
  const states = () => uploader.getState().items.map((i) => [i.name, i.state, i.sent]);
  return { daemon, uploader, running, states };
}

it('sends one file after another and queues each, the first to play now', async () => {
  const { daemon, uploader, running, states } = setup();
  uploader.add([file('a.flac'), file('b.flac')], { play: true });
  await vi.waitFor(() => {
    expect(running).toHaveLength(1);
  });
  running[0]?.progress(0.5);
  expect(states()).toEqual([
    ['a.flac', 'sending', 0.5],
    ['b.flac', 'waiting', 0],
  ]);
  running[0]?.done();
  await vi.waitFor(() => {
    expect(running).toHaveLength(2);
  });
  expect(daemon.bodies['POST /library/queue']).toEqual([
    { path: 'uploads/a.flac', position: 0, play: true },
  ]);
  running[1]?.done();
  await vi.waitFor(() => {
    expect(states()).toEqual([]);
  });
  // After the one that plays now, before what was waiting.
  expect(daemon.bodies['POST /library/queue']?.[1]).toEqual({
    path: 'uploads/b.flac',
    position: 1,
    play: false,
  });
  expect(uploader.getState().stored).toBe(2);
});

it('adds to the end when nothing should play now', async () => {
  const { daemon, uploader, running } = setup();
  uploader.add([file('a.flac')], { play: false });
  await vi.waitFor(() => {
    expect(running).toHaveLength(1);
  });
  running[0]?.done();
  await vi.waitFor(() => {
    expect(daemon.bodies['POST /library/queue']).toEqual([{ path: 'uploads/a.flac', play: false }]);
  });
});

it('sends nothing the daemon would refuse, and goes on with the rest', async () => {
  const { uploader, running } = setup();
  uploader.add([file('notes.zip'), file('b.flac')], { play: true });
  await vi.waitFor(() => {
    expect(running.map((r) => r.name)).toEqual(['b.flac']);
  });
  const [zip] = uploader.getState().items;
  expect(zip).toMatchObject({ state: 'failed', problem: "It isn't a file type Audio Ninja plays" });
  uploader.dismiss(zip?.id ?? -1);
  expect(uploader.getState().items).toHaveLength(1);
});

it('says why one failed, and stops one that is cancelled', async () => {
  const { uploader, running } = setup();
  uploader.add([file('a.flac'), file('b.flac'), file('c.flac')], { play: false });
  await vi.waitFor(() => {
    expect(running).toHaveLength(1);
  });
  running[0]?.fail(new ApiError('http', 'it does not open as audio', 415));
  await vi.waitFor(() => {
    expect(running).toHaveLength(2);
  });
  const [a, b, c] = uploader.getState().items;
  expect(a).toMatchObject({ state: 'failed', problem: 'it does not open as audio' });
  uploader.dismiss(c?.id ?? -1);
  uploader.dismiss(b?.id ?? -1);
  expect(running[1]?.signal.aborted).toBe(true);
  await vi.waitFor(() => {
    expect(uploader.getState().items).toHaveLength(1);
  });
  expect(running).toHaveLength(2);
});

it('fails every file when the daemon takes none', async () => {
  const daemon = addSources(new MockDaemon());
  daemon.library.uploads.enabled = false;
  const { uploader, running } = setup(daemon);
  uploader.add([file('a.flac')], { play: true });
  await vi.waitFor(() => {
    expect(uploader.getState().items[0]?.problem).toBe('This daemon takes no files.');
  });
  daemon.up = false;
  uploader.add([file('b.flac')], { play: true });
  await vi.waitFor(() => {
    expect(uploader.getState().items[1]?.problem).toBe("Can't reach the daemon at 127.0.0.1:8080");
  });
  expect(running).toEqual([]);
});
