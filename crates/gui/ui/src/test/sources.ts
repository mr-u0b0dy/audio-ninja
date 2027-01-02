/** What the Sources view needs of the daemon, for tests: the queue, library, receivers, inputs. */
import { ADDRESS } from './mockDaemon';
import type { MockDaemon } from './mockDaemon';
import type { Schemas } from '../api';

interface NoiseRequest {
  device: string;
  level: Schemas['NoiseReduction'];
}

export function track(
  path: string,
  part: Partial<Schemas['LibraryTrack']> = {},
): Schemas['LibraryTrack'] {
  const name = path.split('/').pop() ?? path;
  return {
    name,
    path,
    size_bytes: 1000,
    title: name.replace(/\.[^.]+$/, ''),
    status: 'ready',
    artist: null,
    album_artist: null,
    album: null,
    disc_number: null,
    track_number: null,
    duration_secs: 245,
    channels: 2,
    layout: 'stereo',
    sample_rate: 48000,
    codec: name.split('.').pop() ?? null,
    ...part,
  };
}

export function listing(
  path: string,
  part: Partial<Schemas['LibraryListing']> = {},
): Schemas['LibraryListing'] {
  const names = path.split('/').filter(Boolean);
  return {
    path,
    name: names.at(-1) ?? 'Library',
    parent: path ? names.slice(0, -1).join('/') : null,
    folders: [],
    albums: [],
    tracks: [],
    truncated: false,
    index: { scanning: false, tracks: 0 },
    ...part,
  };
}

/** What a search finds, with its totals. */
export function found(
  part: Partial<Pick<Schemas['LibrarySearch'], 'artists' | 'albums' | 'tracks'>> = {},
): Schemas['LibrarySearch'] {
  const all = { artists: [], albums: [], tracks: [], ...part };
  return {
    ...all,
    totals: {
      artists: all.artists.length,
      albums: all.albums.length,
      tracks: all.tracks.length,
    },
    index: { scanning: false, tracks: 10 },
  };
}

export interface SourcesDaemon extends MockDaemon {
  /** By library path. A path that isn't there answers 404. */
  listings: Record<string, Schemas['LibraryListing']>;
  library: Schemas['LibrarySettings'];
  artists: Schemas['LibraryArtist'][];
  albums: Schemas['LibraryAlbum'][];
  /** By what is searched for. Anything else finds nothing. */
  searches: Record<string, Schemas['LibrarySearch']>;
  inputs: Schemas['InputDeviceInfo'][];
  system: Schemas['SystemAudio'];
  /** The bodies of the changes asked for, by route. */
  bodies: Record<string, unknown[] | undefined>;
  /** The items of each playlist, by its id, which is also its name. */
  setPlaylist: (id: string, items: Schemas['QueueItem'][]) => void;
  /** Fill the queue with files, by title. */
  queueUp: (titles: string[], current?: number) => void;
}

export function addSources(mock: MockDaemon): SourcesDaemon {
  const daemon = Object.assign(mock, {
    listings: { '': listing('') } as SourcesDaemon['listings'],
    library: {
      folders: [],
      uploads: {
        enabled: true,
        available: true,
        path: '/data/uploads',
        max_file_mb: 500,
        max_total_mb: 5000,
        keep_days: 30,
        files: 0,
        used_bytes: 0,
        extensions: ['wav', 'flac', 'mp3', 'iamf'],
      },
      index: { scanning: false, tracks: 0 },
    } as Schemas['LibrarySettings'],
    artists: [] as SourcesDaemon['artists'],
    albums: [] as SourcesDaemon['albums'],
    searches: {} as SourcesDaemon['searches'],
    inputs: [] as Schemas['InputDeviceInfo'][],
    system: {
      available: false,
      method: null,
      device: null,
      guidance: 'This needs PipeWire or PulseAudio.',
    } as Schemas['SystemAudio'],
    bodies: {} as SourcesDaemon['bodies'],
    setPlaylist,
    queueUp(titles: string[], current?: number) {
      const items = titles.map((title) => ({ id: title, file: `/music/${title}.flac` }));
      setQueue(items, current === undefined ? null : (titles[current] ?? null));
    },
  });

  const lists = new Map<string, Schemas['Playlist']>();
  function setPlaylist(id: string, items: Schemas['QueueItem'][], name = id) {
    const revision = (lists.get(id)?.revision ?? 0) + 1;
    lists.set(id, { id, name, item_count: items.length, revision, items });
    showPlaylists();
    return lists.get(id);
  }
  const showPlaylists = () => {
    daemon.change('playlists', { playlists: [...lists.values()] });
  };
  function setQueue(items: Schemas['QueueItem'][], current = daemon.topics.queue.current) {
    const at = items.findIndex((i) => i.id === current);
    daemon.change('queue', {
      items,
      current: at < 0 ? null : current,
      current_index: at < 0 ? null : at,
    });
  }
  const refuse = (status: number, error: string) => ({ status, body: { error } });
  /** A handler that notes the body. */
  const on = (route: string, handler: (body: never) => { status?: number; body?: unknown }) => {
    daemon.on(route, (body) => {
      (daemon.bodies[route] ??= []).push(body);
      return handler(body as never);
    });
  };

  daemon.on('GET /library', (_, url) => {
    const found = daemon.listings[url?.searchParams.get('path') ?? ''];
    return found ? { body: found } : refuse(404, 'not in the library');
  });
  daemon.on('GET /library/search', (_, url) => {
    const limit = Number(url?.searchParams.get('limit') ?? 50);
    const all = daemon.searches[url?.searchParams.get('q') ?? ''] ?? found();
    const { artists, albums, tracks } = all;
    const some = {
      artists: artists.slice(0, limit),
      albums: albums.slice(0, limit),
      tracks: tracks.slice(0, limit),
    };
    return { body: { ...all, ...some } };
  });
  const shelf = (kind: 'artists' | 'albums') => {
    daemon.on(`GET /library/${kind}`, (_, url) => {
      const all = daemon[kind];
      const some = all.slice(0, Number(url?.searchParams.get('limit')));
      return { body: { [kind]: some, total: all.length, index: daemon.library.index } };
    });
  };
  shelf('artists');
  shelf('albums');
  daemon.on('GET /library/folders', () => ({ body: daemon.library }));
  daemon.on('GET /input/devices', () => ({ body: daemon.inputs }));
  daemon.on('GET /input/system', () => ({ body: daemon.system }));

  let added = 0;
  const insert = (item: Omit<Schemas['QueueItem'], 'id'>, position?: number) => {
    const { items } = daemon.topics.queue;
    const at = position ?? items.length;
    const whole = { id: `new-${++added}`, ...item };
    setQueue([...items.slice(0, at), whole, ...items.slice(at)]);
    return whole;
  };
  const play = (item: Schemas['QueueItem']) => {
    setQueue(daemon.topics.queue.items, item.id);
    daemon.change('transport', {
      file: item.file ?? item.library ?? null,
      transport_state: 'Playing',
    });
  };
  on('POST /library/queue', (body: { path: string; position?: number; play?: boolean }) => {
    const item = insert({ library: body.path }, body.position);
    if (body.play) play(item);
    return { status: 201, body: { items: [item], queue: daemon.topics.queue } };
  });
  on('POST /queue', ({ position, ...item }: Schemas['QueueItem'] & { position?: number }) => ({
    status: 201,
    body: { item: insert(item, position), queue: daemon.topics.queue },
  }));
  on('POST /queue/play', (body: { id?: string } | undefined) => {
    const { items } = daemon.topics.queue;
    const item = body?.id ? items.find((i) => i.id === body.id) : items[0];
    if (!item) return refuse(404, 'no such item');
    play(item);
    return { body: { item, queue: daemon.topics.queue } };
  });
  on('POST /queue/mode', (body: Partial<Schemas['QueueView']>) => {
    daemon.change('queue', body);
    return { body: daemon.topics.queue };
  });
  on('POST /playlists', ({ name, empty }: { name: string; empty?: boolean }) => {
    const same = [...lists.values()].find((p) => p.name.toLowerCase() === name.toLowerCase());
    const items = empty ? [] : daemon.topics.queue.items;
    return { status: 201, body: setPlaylist(same?.id ?? name, items, name) };
  });
  daemon.onAny('GET', /^\/playlists\/([^/]+)$/, (id) => ({ body: lists.get(id) }));
  daemon.onAny('DELETE', /^\/playlists\/([^/]+)$/, (id) => {
    lists.delete(id);
    showPlaylists();
    return { status: 204 };
  });
  daemon.onAny('DELETE', /^\/playlists\/(.+\/items\/.+)$/, (part) => {
    const [id = '', , item] = part.split('/');
    const items = lists.get(id)?.items.filter((i) => i.id !== item) ?? [];
    return { body: setPlaylist(id, items) };
  });
  on('POST /queue/move', ({ id, to }: { id: string; to: number }) => {
    const items = daemon.topics.queue.items.filter((i) => i.id !== id);
    const item = daemon.topics.queue.items.find((i) => i.id === id);
    if (item) items.splice(to, 0, item);
    setQueue(items);
    return { body: daemon.topics.queue };
  });
  on('DELETE /queue', () => {
    setQueue([], null);
    return { body: daemon.topics.queue };
  });
  daemon.onAny('DELETE', /^\/queue\/(.+)$/, (id) => {
    setQueue(daemon.topics.queue.items.filter((i) => i.id !== id));
    return { body: daemon.topics.queue };
  });
  on('POST /receivers/dlna', ({ enabled }: { enabled: boolean }) => {
    const { receivers } = daemon.topics.receivers;
    daemon.change('receivers', {
      receivers: receivers.map((r) => ({ ...r, enabled, state: enabled ? 'waiting' : 'off' })),
    });
    return { body: daemon.topics.receivers.receivers[0] };
  });
  on('POST /input/noise-reduction', ({ device, level }: NoiseRequest) => {
    daemon.inputs = daemon.inputs.map((d) =>
      d.name === device ? { ...d, noise_reduction: level } : d,
    );
    return { body: { device, level, playing: false } };
  });
  on('POST /transport/load-input', ({ device }: { device: string }) => {
    const live = {
      device,
      backlog_ms: 30,
      overruns: 0,
      underflows: 0,
      slipped_frames: 0,
      error: null,
      noise_reduction: null,
    };
    daemon.change('transport', { file: null, live });
    return { body: { success: true, status: 'loaded', device } };
  });
  return daemon;
}

/** `XMLHttpRequest` as far as an upload uses it, answered at once: stored under its own name. */
export class InstantXhr extends EventTarget {
  readonly upload = new EventTarget();
  status = 0;
  responseText = '';
  private url = '';
  open(_method: string, url: string) {
    this.url = url;
  }
  setRequestHeader() {
    // Not looked at.
  }
  send() {
    const name = new URL(this.url, ADDRESS).searchParams.get('name') ?? '';
    this.status = 201;
    this.responseText = JSON.stringify({ track: track(`uploads/${name}`) });
    queueMicrotask(() => this.dispatchEvent(new Event('load')));
  }
}
