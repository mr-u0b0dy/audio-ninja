/**
 * Files on their way to the daemon. Not part of a component: a big file takes a while, and going
 * to another view must not stop it.
 */
import { ApiError } from '../../api';
import type { ApiClient, DaemonConnection, DaemonStore } from '../../api';
import { uploadFile } from '../../api/upload';
import { checkFile, whyNoUploads } from './files';

export interface UploadItem {
  id: number;
  name: string;
  state: 'waiting' | 'sending' | 'failed';
  /** 0 to 1. At 1 the daemon is looking at what came. */
  sent: number;
  /** Why it failed. */
  problem?: string;
}

export interface UploadState {
  items: readonly UploadItem[];
  /** How many have arrived. It changes when the library has a new file. */
  stored: number;
}

/** Files chosen together. */
interface Batch {
  /** Play the first that arrives, and the others after it. */
  play: boolean;
  /** The queue item the last one became. */
  last: string | null;
  /** The daemon in use when they were chosen: choosing another doesn't send them there. */
  api: ApiClient;
  daemon: DaemonConnection;
}

interface Job {
  id: number;
  file: File;
  batch: Batch;
  abort: AbortController;
}

export class Uploader {
  private readonly store: DaemonStore;
  private readonly send: typeof uploadFile;
  private state: UploadState = { items: [], stored: 0 };
  private readonly listeners = new Set<() => void>();
  private jobs: Job[] = [];
  private running = false;
  private lastId = 0;

  constructor(store: DaemonStore, send: typeof uploadFile = uploadFile) {
    this.store = store;
    this.send = send;
  }

  readonly getState = (): UploadState => this.state;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  };

  /** Send files, one after another, and add each to the queue. */
  add(files: Iterable<File>, { play }: { play: boolean }): void {
    const batch: Batch = { play, last: null, api: this.store.api, daemon: this.store.daemon };
    const jobs = Array.from(files, (file) => ({
      id: ++this.lastId,
      file,
      batch,
      abort: new AbortController(),
    }));
    this.jobs.push(...jobs);
    const items = jobs.map(({ id, file }) => ({
      id,
      name: file.name,
      state: 'waiting' as const,
      sent: 0,
    }));
    this.set({ ...this.state, items: [...this.state.items, ...items] });
    if (!this.running) void this.run();
  }

  /** Take one off the list, and stop it if it isn't there yet. */
  dismiss(id: number): void {
    const job = this.jobs.find((j) => j.id === id);
    this.jobs = this.jobs.filter((j) => j !== job);
    this.drop(id);
    job?.abort.abort();
  }

  private async run(): Promise<void> {
    this.running = true;
    for (let job = this.jobs[0]; job; job = this.jobs[0]) {
      const { id } = job;
      try {
        await this.one(job);
        this.drop(id);
        this.set({ ...this.state, stored: this.state.stored + 1 });
      } catch (error) {
        // One that was cancelled is off the list already.
        this.change(id, {
          state: 'failed',
          problem: error instanceof ApiError ? error.message : 'Something went wrong',
        });
      }
      this.jobs = this.jobs.filter((j) => j !== job);
    }
    this.running = false;
  }

  private async one({ id, file, batch, abort }: Job): Promise<void> {
    const { api, daemon } = batch;
    const { signal } = abort;
    this.change(id, { state: 'sending' });
    const { uploads } = await api.get('/library/folders', { signal });
    const problem = whyNoUploads(uploads) ?? checkFile(file, uploads);
    if (problem) throw new ApiError('http', problem);
    const track = await this.send(daemon, file, {
      signal,
      onProgress: (sent) => {
        this.change(id, { sent });
      },
    });

    const { path } = track;
    if (!batch.play) {
      await api.post('/library/queue', { body: { path, play: false } });
      return;
    }
    const queue = await api.get('/queue');
    const before = queue.items.findIndex((i) => i.id === batch.last);
    const position = (before < 0 ? (queue.current_index ?? -1) : before) + 1;
    const { items } = await api.post('/library/queue', {
      body: { path, position, play: batch.last === null },
    });
    batch.last = items.at(-1)?.id ?? null;
  }

  private change(id: number, part: Partial<UploadItem>): void {
    const items = this.state.items.map((i) => (i.id === id ? { ...i, ...part } : i));
    this.set({ ...this.state, items });
  }

  private drop(id: number): void {
    this.set({ ...this.state, items: this.state.items.filter((i) => i.id !== id) });
  }

  private set(state: UploadState): void {
    this.state = state;
    for (const listener of [...this.listeners]) listener();
  }
}

const uploaders = new WeakMap<DaemonStore, Uploader>();

/** The one for `store`, whichever component asks first. */
export function uploaderOf(store: DaemonStore): Uploader {
  let uploader = uploaders.get(store);
  if (!uploader) {
    uploader = new Uploader(store);
    uploaders.set(store, uploader);
  }
  return uploader;
}
