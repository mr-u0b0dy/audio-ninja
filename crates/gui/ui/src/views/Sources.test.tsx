import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../api';
import type { DaemonConnection, Schemas } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { InstantXhr, addSources, found, listing, track } from '../test/sources';
import type { SourcesDaemon } from '../test/sources';
import { setWidth } from '../test/viewport';
import { Sources } from './Sources';
import { STATIONS_STORAGE_KEY } from './sources/stations';

let daemon: SourcesDaemon;
const user = userEvent.setup();

beforeEach(() => {
  daemon = addSources(new MockDaemon());
  window.localStorage.clear();
  vi.stubGlobal('XMLHttpRequest', InstantXhr);
});
afterEach(() => {
  vi.unstubAllGlobals();
  window.location.hash = '';
});

async function open(connection: Partial<DaemonConnection> = {}) {
  const store = daemon.store(connection);
  render(
    <DaemonProvider store={store}>
      <Sources />
    </DaemonProvider>,
  );
  await waitFor(() => {
    expect(store.getState().connection.phase).toBe('live');
    expect(daemon.requests).toContain('GET /library');
  });
  await act(async () => {
    await Promise.resolve();
  });
  return store;
}

const button = (name: string | RegExp) => screen.getByRole('button', { name });
const part = (name: string) => within(screen.getByRole('region', { name }));
const titles = (list: string) =>
  part('Queue')
    .getAllByRole('button', { name: /^Move / })
    .map((b) => b.getAttribute('aria-label')?.replace('Move ', ''))
    .join(list);

describe('phones and apps', () => {
  const dlna: Schemas['Receiver'] = {
    id: 'dlna',
    label: 'DLNA / UPnP',
    enabled: false,
    state: 'off',
    name: 'Living room',
    port: 49210,
  };
  beforeEach(() => {
    daemon.topics.receivers.receivers = [dlna];
  });

  it('turns a receiver on, and says what is not in this build', async () => {
    await open();
    const phones = part('Phones and apps');
    const box = phones.getByRole('switch', { name: 'DLNA / UPnP' });
    expect(box).not.toBeChecked();
    expect(box).toHaveAccessibleDescription('Off');
    expect(phones.getByText('AirPlay isn’t in this build')).toBeInTheDocument();
    expect(phones.getAllByRole('switch')).toHaveLength(1);
    await user.click(box);
    expect(daemon.bodies['POST /receivers/dlna']).toEqual([{ enabled: true }]);
    await waitFor(() => {
      expect(box).toBeChecked();
    });
    expect(box).toHaveAccessibleDescription('Ready');
    expect(phones.getByText(/These apps see Audio Ninja as “Living room”/)).toBeInTheDocument();
  });

  it('says when the daemon refuses', async () => {
    daemon.on('POST /receivers/dlna', () => ({
      status: 409,
      body: { error: 'cannot listen on port 49210' },
    }));
    await open();
    await user.click(screen.getByRole('switch'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't turn DLNA / UPnP on: cannot listen on port 49210",
    );
    expect(screen.getByRole('switch')).not.toBeChecked();
    await user.click(button('Dismiss'));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
  });
});

describe('capture', () => {
  const mic = {
    id: 'input_1',
    name: 'USB Mic (2- Scarlett)',
    device_type: 'microphone',
    max_channels: 2,
    available: true,
    noise_reduction: 'off' as const,
  };

  it('takes noise out of the input that is chosen, and says what that does', async () => {
    daemon.inputs = [{ ...mic, id: 'input_0', name: 'Line In' }, mic];
    await open();
    await user.selectOptions(
      await screen.findByRole('combobox', { name: 'Input' }),
      'USB Mic (2- Scarlett)',
    );
    const noise = screen.getByRole('combobox', { name: 'Reduce background noise' });
    expect(noise).toHaveValue('off');
    await user.selectOptions(noise, 'Strong, for voices only');
    expect(daemon.bodies['POST /input/noise-reduction']).toEqual([
      { device: 'USB Mic (2- Scarlett)', level: 'strong' },
    ]);
    await waitFor(() => {
      expect(noise).toHaveValue('strong');
    });
    expect(noise).toHaveAccessibleDescription(/music is taken out too/);
    // The other input keeps its own.
    await user.selectOptions(screen.getByRole('combobox', { name: 'Input' }), 'Line In');
    expect(noise).toHaveValue('off');
  });

  it('plays the input that is chosen', async () => {
    daemon.inputs = [{ ...mic, id: 'input_0', name: 'Line In' }, mic];
    await open();
    const input = await screen.findByRole('combobox', { name: 'Input' });
    await user.selectOptions(input, 'USB Mic (2- Scarlett)');
    await user.click(button('Play this input'));
    expect(daemon.bodies['POST /transport/load-input']).toEqual([
      { device: 'USB Mic (2- Scarlett)' },
    ]);
    await waitFor(() => {
      expect(daemon.requests).toContain('POST /transport/play');
    });
  });

  it('plays what the computer plays, and says what is left to do', async () => {
    daemon.system = {
      available: true,
      method: 'virtual_output',
      device: 'Audio Ninja',
      guidance: 'Choose “Audio Ninja” in the sound settings.',
    };
    await open();
    await user.click(await screen.findByRole('button', { name: 'Play the computer’s sound' }));
    expect(screen.getByText('Choose “Audio Ninja” in the sound settings.')).toBeInTheDocument();
    expect(daemon.bodies['POST /transport/load-input']).toEqual([{ device: 'system' }]);
    await waitFor(() => {
      expect(daemon.requests).toContain('POST /transport/play');
    });
  });

  it('says why it can’t play what the computer plays', async () => {
    await open();
    expect(await screen.findByText('This needs PipeWire or PulseAudio.')).toBeInTheDocument();
    expect(
      screen.queryByRole('button', { name: 'Play the computer’s sound' }),
    ).not.toBeInTheDocument();
  });

  it('says when there is none, and whose inputs they are', async () => {
    await open({ address: 'http://10.0.0.2:8080' });
    const capture = within(
      await screen.findByRole('region', { name: 'The computer running Audio Ninja' }),
    );
    expect(capture.getByText(/^No line in, microphone/)).toBeInTheDocument();
    expect(capture.queryByRole('button')).not.toBeInTheDocument();
  });

  it('can try again when the inputs could not be read', async () => {
    daemon.on('GET /input/devices', () => ({ status: 500, body: { error: 'no sound system' } }));
    await open();
    const capture = within(await screen.findByRole('region', { name: 'This computer' }));
    expect(capture.getByText(/no sound system/)).toBeInTheDocument();
    daemon.on('GET /input/devices', () => ({ body: [mic] }));
    await user.click(capture.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByRole('option', { name: mic.name })).toBeInTheDocument();
  });
});

describe('internet radio', () => {
  const url = 'https://radio.example/main';

  it('adds a station, plays it after what plays, and learns its name', async () => {
    daemon.queueUp(['One', 'Two'], 0);
    await open();
    const radio = part('Internet radio');
    expect(radio.getByText(/^No stations yet/)).toBeInTheDocument();
    await user.type(radio.getByLabelText('Add a station'), 'ftp://nope{Enter}');
    expect(radio.getByRole('alert')).toHaveTextContent('That isn’t an address');
    await user.clear(radio.getByLabelText('Add a station'));
    await user.type(radio.getByLabelText('Add a station'), `${url}{Enter}`);
    expect(radio.queryByRole('alert')).not.toBeInTheDocument();
    expect(radio.getByText('Not played yet')).toBeInTheDocument();

    await user.click(radio.getByRole('button', { name: 'Play radio.example/main' }));
    expect(daemon.bodies['POST /queue']).toEqual([
      { url, title: 'radio.example/main', position: 1 },
    ]);
    const id = daemon.topics.queue.items[1]?.id;
    expect(daemon.bodies['POST /queue/play']).toEqual([{ id }]);

    const stream = {
      url,
      state: 'playing' as const,
      station: 'Radio One',
      title: null,
      codec: 'mp3',
      buffered_ms: 2000,
      buffer_ms: 2000,
      reconnects: 0,
      underruns: 0,
      last_error: null,
    };
    act(() => {
      daemon.change('transport', { file: null, stream, channels: 2, transport_state: 'Playing' });
    });
    expect(await radio.findByText('Radio One')).toBeInTheDocument();
    expect(radio.getByText('Playing now')).toBeInTheDocument();
    act(() => {
      daemon.change('transport', { stream: null, transport_state: 'Stopped' });
    });
    expect(radio.getByText('MP3 · stereo')).toBeInTheDocument();
    expect(window.localStorage.getItem(STATIONS_STORAGE_KEY)).toContain('Radio One');

    // It is in the queue already.
    await user.click(radio.getByRole('button', { name: 'Play Radio One' }));
    expect(daemon.bodies['POST /queue']).toHaveLength(1);
    expect(daemon.bodies['POST /queue/play']).toHaveLength(2);

    await user.click(radio.getByRole('button', { name: 'Remove Radio One' }));
    expect(window.localStorage.getItem(STATIONS_STORAGE_KEY)).toBe('[]');
  });

  it('leaves nothing in the queue when a station does not answer', async () => {
    window.localStorage.setItem(STATIONS_STORAGE_KEY, JSON.stringify([{ url }]));
    daemon.on('POST /queue/play', () => ({ status: 502, body: { error: 'HTTP 404' } }));
    await open();
    await user.click(button('Play radio.example/main'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't play radio.example/main: HTTP 404",
    );
    expect(daemon.topics.queue.items).toEqual([]);
  });
});

describe('search, artists and albums', () => {
  const lowlands = {
    name: 'The Lowlands',
    path: 'artist:0000000000000001',
    album_count: 1,
    track_count: 2,
  };
  const tidal = {
    name: 'Tidal Lines',
    path: 'album:0000000000000002',
    artist: 'The Lowlands',
    track_count: 2,
    duration_secs: 490,
  };
  const water = track('music/a/01.flac', {
    title: 'Low Water',
    artist: 'The Lowlands',
    album: 'Tidal Lines',
  });
  const field = () => screen.getByRole('searchbox', { name: 'Search your music' });
  const library = () => part('Music library');
  beforeEach(() => {
    daemon.artists = [lowlands];
    daemon.albums = [tidal, { ...tidal, name: 'Hits', path: 'album:03', artist: null }];
    daemon.searches = {
      low: found({ artists: [lowlands], albums: [tidal], tracks: [water] }),
    };
    daemon.listings = {
      '': listing('', { folders: [{ name: 'Music', path: 'music', available: true }] }),
      [lowlands.path]: listing(lowlands.path, { name: lowlands.name, albums: [tidal] }),
      [tidal.path]: listing(tidal.path, { name: tidal.name, tracks: [water] }),
    };
  });

  it('finds them, plays one, and comes back to what was found', async () => {
    await open();
    await screen.findByRole('button', { name: 'Open Music, Folder' });
    await user.type(field(), ' low ');
    expect(await screen.findByText('1 artist, 1 album, 1 track')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Open Music, Folder' })).toBeNull();
    await user.click(button('Play Low Water, The Lowlands · Tidal Lines · 4:05'));
    await user.click(button('Add Low Water to the queue'));
    expect(daemon.bodies['POST /library/queue']).toEqual([
      { path: water.path, position: 0, play: true },
      { path: water.path, play: false },
    ]);

    await user.click(button('Open The Lowlands, 1 album · 2 tracks'));
    await user.click(await screen.findByRole('button', { name: /^Play all in The Lowlands/ }));
    await user.click(button('Open Tidal Lines, The Lowlands · 2 tracks'));
    expect(await screen.findByRole('heading', { name: 'Tidal Lines' })).toHaveFocus();
    await user.click(button('Add Tidal Lines to the queue'));
    expect(daemon.bodies['POST /library/queue']?.slice(2)).toEqual([
      { path: lowlands.path, position: 1, play: true },
      { path: tidal.path, play: false },
    ]);
    await user.click(button('Back'));
    await screen.findByRole('heading', { name: 'The Lowlands' });
    await user.click(button('Back to the search'));
    expect(await screen.findByText('1 artist, 1 album, 1 track')).toBeInTheDocument();
    expect(field()).toHaveValue(' low ');

    await user.clear(field());
    expect(await screen.findByRole('button', { name: 'Open Music, Folder' })).toBeInTheDocument();
  });

  it('asks once the typing stops, and starts anew from inside an album', async () => {
    await open();
    await user.click(await screen.findByRole('radio', { name: 'Albums' }));
    await user.click(await screen.findByRole('button', { name: /^Open Tidal Lines/ }));
    await screen.findByRole('heading', { name: 'Tidal Lines' });
    await user.type(field(), 'nix');
    expect(await screen.findByText('Nothing found for “nix”.')).toBeInTheDocument();
    const asked = daemon.requests.filter((r) => r.startsWith('GET /library/search'));
    expect(asked).toHaveLength(1);
    expect(screen.getByRole('heading', { name: 'Music library' })).toBeInTheDocument();
  });

  it('adds what was found to a playlist', async () => {
    daemon.setPlaylist('Evening', []);
    await open();
    await user.type(field(), 'low');
    await user.selectOptions(await screen.findByLabelText('+ adds to'), 'Evening');
    daemon.onAny('POST', /^\/playlists\/(.+)\/items$/, (id) => ({
      status: 201,
      body: { items: [], playlist: { id, name: id, item_count: 1, revision: 2 } },
    }));
    await user.click(button('Add Low Water to Evening'));
    expect(await screen.findByText('Low Water added to Evening')).toBeInTheDocument();
  });

  it('shows more of a kind when asked', async () => {
    const artists = Array.from({ length: 60 }, (_, i) => ({
      ...lowlands,
      name: `Artist ${i}`,
      path: `artist:${i}`,
    }));
    daemon.searches.artist = found({ artists });
    await open();
    await user.type(field(), 'artist');
    const rows = () => library().getAllByRole('button', { name: /^Open Artist/ });
    await user.click(await screen.findByRole('button', { name: 'More artists, 55 left' }));
    await waitFor(() => {
      expect(rows()).toHaveLength(60);
    });
    expect(screen.queryByRole('button', { name: /^More artists/ })).toBeNull();
  });

  it('lists artists and albums, and opens them', async () => {
    daemon.albums = Array.from({ length: 101 }, (_, i) => ({
      ...tidal,
      name: `Album ${i}`,
      path: `album:${i}`,
      artist: null,
    }));
    await open();
    await user.click(await screen.findByRole('radio', { name: 'Artists' }));
    await user.click(
      await screen.findByRole('button', { name: 'Open The Lowlands, 1 album · 2 tracks' }),
    );
    await screen.findByRole('heading', { name: 'The Lowlands' });
    await user.click(button('All artists'));
    await user.click(await screen.findByRole('radio', { name: 'Albums' }));
    await screen.findByRole('button', { name: 'Open Album 0, Several artists · 2 tracks' });
    await user.click(button('Show more, 1 left'));
    expect(await screen.findByRole('button', { name: /^Open Album 100/ })).toBeInTheDocument();
  });

  it('says when it is still reading, and when there is nothing by tags', async () => {
    daemon.library.index = { scanning: true, tracks: 1 };
    daemon.artists = [];
    await open();
    await user.click(await screen.findByRole('radio', { name: 'Artists' }));
    expect(
      await screen.findByText('Still looking through your music: 1 track so far.'),
    ).toBeInTheDocument();
    daemon.library.index = { scanning: false, tracks: 1 };
    expect(
      await screen.findByText(/^No artists yet/, undefined, { timeout: 3000 }),
    ).toBeInTheDocument();
  });

  it('says why a search failed, and tries again', async () => {
    const works = daemon.searches;
    daemon.on('GET /library/search', () => ({ status: 500, body: { error: 'no luck' } }));
    await open();
    await user.type(field(), 'low');
    expect(await screen.findByText(/^Couldn’t search: no luck/)).toBeInTheDocument();
    daemon.on('GET /library/search', () => ({ body: works.low }));
    await user.click(button('Try again'));
    expect(await screen.findByText('1 artist, 1 album, 1 track')).toBeInTheDocument();
  });

  it('has nothing to search without music', async () => {
    const uploads = { name: 'Uploads', path: 'uploads', available: true };
    daemon.listings = { '': listing('', { folders: [uploads] }) };
    await open();
    await screen.findByText(/^No music folders yet/);
    expect(screen.queryByRole('searchbox')).toBeNull();
  });
});

describe('the music library', () => {
  const album = 'music/Tidal Lines';
  beforeEach(() => {
    daemon.listings = {
      '': listing('', {
        folders: [
          { name: 'Music', path: 'music', available: true },
          { name: 'NAS', path: 'nas', available: false },
        ],
      }),
      music: listing('music', {
        name: 'Music',
        folders: [{ name: 'Tidal Lines', path: album, available: true }],
      }),
      [album]: listing(album, {
        tracks: [
          track(`${album}/01.flac`, { title: 'Low Water', artist: 'The Lowlands' }),
          track(`${album}/02.flac`, { title: 'Broken', status: 'unreadable' }),
        ],
      }),
    };
  });

  it('opens folders and goes back', async () => {
    await open();
    expect(
      await screen.findByRole('button', { name: 'Open NAS, Not available now' }),
    ).toBeDisabled();
    await user.click(button('Open Music, Folder'));
    await user.click(await screen.findByRole('button', { name: 'Open Tidal Lines, Folder' }));
    const heading = await screen.findByRole('heading', { name: 'Tidal Lines' });
    expect(heading).toHaveFocus();
    expect(button('Play Low Water, The Lowlands · FLAC stereo · 4:05')).toBeEnabled();
    expect(button('Play Broken, Can’t be opened as audio')).toBeDisabled();
    await user.click(button('Back'));
    await user.click(await screen.findByRole('button', { name: 'All folders' }));
    expect(await screen.findByRole('heading', { name: 'Music library' })).toBeInTheDocument();
  });

  it('plays a track now or adds it, and the same for a whole folder', async () => {
    daemon.queueUp(['One', 'Two'], 0);
    await open();
    await user.click(await screen.findByRole('button', { name: 'Open Music, Folder' }));
    await user.click(await screen.findByRole('button', { name: 'Open Tidal Lines, Folder' }));
    await user.click(await screen.findByRole('button', { name: 'Add Low Water to the queue' }));
    expect(await screen.findByText('Low Water added to the queue')).toBeInTheDocument();
    await user.click(button(/^Play Low Water/));
    await user.click(button('Play all in Tidal Lines'));
    const path = `${album}/01.flac`;
    expect(daemon.bodies['POST /library/queue']).toEqual([
      { path, play: false },
      { path, position: 1, play: true },
      { path: album, position: 2, play: true },
    ]);
  });

  it('says why a track did not play', async () => {
    daemon.on('POST /library/queue', () => ({
      status: 404,
      body: { error: 'not in the library' },
    }));
    await open();
    await user.click(await screen.findByRole('button', { name: 'Open Music, Folder' }));
    await user.click(await screen.findByRole('button', { name: 'Open Tidal Lines, Folder' }));
    await user.click(await screen.findByRole('button', { name: /^Play Low Water/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't play Low Water: not in the library",
    );
  });

  it('is empty: says how to add music', async () => {
    const uploads = { name: 'Uploads', path: 'uploads', available: true };
    daemon.listings = { '': listing('', { folders: [uploads] }) };
    await open();
    expect(await screen.findByText(/^No music folders yet/)).toBeInTheDocument();
    expect(button('Open Uploads, Folder')).toBeEnabled();
  });

  it('finds its way back from a folder that is gone', async () => {
    delete daemon.listings.music;
    await open();
    await user.click(await screen.findByRole('button', { name: 'Open Music, Folder' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Couldn’t open this folder: not in the library',
    );
    await user.click(button('All folders'));
    expect(await screen.findByRole('button', { name: 'Open Music, Folder' })).toBeEnabled();
  });

  it('shows a big folder a part at a time', async () => {
    const tracks = Array.from({ length: 150 }, (_, i) => track(`music/${i}.flac`));
    daemon.listings.music = listing('music', { name: 'Music', tracks });
    await open();
    await user.click(await screen.findByRole('button', { name: 'Open Music, Folder' }));
    await user.click(await screen.findByRole('button', { name: 'Show more, 50 left' }));
    expect(button(/^Play 149,/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Show more/ })).not.toBeInTheDocument();
  });
});

describe('the queue', () => {
  it('has what plays on top and the rest below it', async () => {
    daemon.queueUp(['One', 'Two', 'Three', 'Four'], 1);
    daemon.change('transport', { file: '/music/Two.flac', transport_state: 'Playing' });
    await open();
    const queue = part('Queue');
    expect(queue.getByText('Playing').parentElement).toHaveTextContent('PlayingTwoFLAC file');
    expect(titles(' ')).toBe('Three Four');
    expect(queue.getByText('Drag to reorder. Drop files here to add them.')).toBeInTheDocument();
    await user.click(queue.getByRole('button', { name: 'Show what came before, 1' }));
    expect(titles(' ')).toBe('One Three Four');
    await user.click(queue.getByRole('button', { name: 'Play One, FLAC file' }));
    expect(daemon.bodies['POST /queue/play']).toEqual([{ id: 'One' }]);
  });

  it('takes items out, one or all', async () => {
    daemon.queueUp(['One', 'Two', 'Three']);
    await open();
    await user.click(button('Remove Two'));
    await waitFor(() => {
      expect(titles(' ')).toBe('One Three');
    });
    await user.click(button('Clear the queue'));
    expect(await screen.findByText(/^The queue is empty/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Clear the queue' })).not.toBeInTheDocument();
  });

  it('moves with the arrow keys, and the keyboard stays with the row', async () => {
    daemon.queueUp(['One', 'Two', 'Three', 'Four'], 0);
    daemon.change('transport', { file: '/music/One.flac' });
    await open();
    button('Move Two').focus();
    await user.keyboard('{ArrowDown}');
    expect(titles(' ')).toBe('Three Two Four');
    expect(button('Move Two')).toHaveFocus();
    expect(await screen.findByText('Two, 2 of 3')).toBeInTheDocument();
    await user.keyboard('{ArrowDown}{ArrowDown}');
    // The places are the whole queue's, where One is first.
    expect(daemon.bodies['POST /queue/move']).toEqual([
      { id: 'Two', to: 2 },
      { id: 'Two', to: 3 },
    ]);
    expect(daemon.topics.queue.items.map((i) => i.id).join(' ')).toBe('One Three Four Two');
  });

  it('moves by dragging the handle', async () => {
    daemon.queueUp(['One', 'Two', 'Three']);
    await open();
    // Rows of 60 px, one under the other. jsdom has no layout.
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (
      this: Element,
    ) {
      const at =
        this.tagName === 'LI' ? [...(this.parentElement?.children ?? [])].indexOf(this) : 0;
      return new DOMRect(0, 100 + at * 60, 300, 60);
    });
    // jsdom has it, but knows no pointer that a test made up.
    Element.prototype.setPointerCapture = vi.fn();
    const handle = button('Move One');
    fireEvent.pointerDown(handle, { button: 0, clientY: 130 });
    fireEvent.pointerMove(handle, { clientY: 200 });
    // Drawn elsewhere, but not moved in the page before it is let go.
    expect(titles(' ')).toBe('One Two Three');
    const shifts = () =>
      part('Queue')
        .getAllByRole('listitem')
        .map((row) => row.style.transform);
    expect(shifts()).toEqual(['translateY(70px)', 'translateY(-60px)', '']);
    expect(daemon.bodies['POST /queue/move']).toBeUndefined();
    fireEvent.pointerUp(handle);
    expect(shifts()).toEqual(['', '', '']);
    await waitFor(() => {
      expect(daemon.topics.queue.items.map((i) => i.id).join(' ')).toBe('Two One Three');
    });
    fireEvent.pointerDown(button('Move Two'), { button: 0, clientY: 130 });
    fireEvent.pointerMove(button('Move Two'), { clientY: 500 });
    fireEvent.pointerCancel(button('Move Two'));
    expect(titles(' ')).toBe('Two One Three');
    expect(daemon.bodies['POST /queue/move']).toHaveLength(1);
    vi.restoreAllMocks();
  });

  it('puts the row back when the daemon refuses', async () => {
    daemon.queueUp(['One', 'Two']);
    daemon.on('POST /queue/move', () => ({ status: 404, body: { error: 'no such item' } }));
    await open();
    button('Move One').focus();
    await user.keyboard('{ArrowDown}');
    expect(await screen.findByRole('alert')).toHaveTextContent("Couldn't move One: no such item");
    expect(titles(' ')).toBe('One Two');
  });

  it('opens at the queue from a link', async () => {
    window.location.hash = '#/sources/queue';
    await open();
    expect(screen.getByRole('heading', { name: 'Queue' })).toHaveFocus();
  });
});

describe('files', () => {
  const file = (name: string) => new File(['sound'], name);

  it('sends the files that are picked and plays the first', async () => {
    await open({ address: 'http://10.0.0.2:8080' });
    const input = screen.getByLabelText<HTMLInputElement>('Files to send');
    expect(input.accept).toContain('.flac');
    await user.upload(input, [file('a.flac'), file('b.flac')]);
    await waitFor(() => {
      expect(daemon.bodies['POST /library/queue']).toEqual([
        { path: 'uploads/a.flac', position: 0, play: true },
        { path: 'uploads/b.flac', position: 1, play: false },
      ]);
    });
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'Sending files' })).not.toBeInTheDocument();
    });
  });

  it('adds the files that are dropped, and says which were not sent', async () => {
    await open();
    const dataTransfer = { types: ['Files'], files: [file('a.zip'), file('b.flac')] };
    const queue = screen.getByRole('region', { name: 'Queue' });
    fireEvent.dragOver(queue, { dataTransfer });
    expect(queue.closest('.sources')).toHaveClass('sources--over');
    fireEvent.drop(queue, { dataTransfer });
    expect(queue.closest('.sources')).not.toHaveClass('sources--over');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "a.zip wasn't sent. It isn’t a file type Audio Ninja plays",
    );
    await waitFor(() => {
      expect(daemon.bodies['POST /library/queue']).toEqual([
        { path: 'uploads/b.flac', play: false },
      ]);
    });
    await user.click(button('Dismiss a.zip'));
    expect(screen.queryByRole('region', { name: 'Sending files' })).not.toBeInTheDocument();
  });

  it('says when the daemon takes none', async () => {
    daemon.library.uploads.enabled = false;
    await open();
    expect(await screen.findByText('This daemon takes no files.')).toBeInTheDocument();
    expect(button('Open file')).toBeDisabled();
    expect(screen.queryByText(/Drop files here/)).not.toBeInTheDocument();
  });

  describe('in the desktop app', () => {
    type Drop = (event: { payload: { type: string; paths?: string[] } }) => void;
    let drop: Drop;
    const invoke = vi.fn();
    beforeEach(() => {
      invoke.mockReset().mockResolvedValue('/home/me/Low Water.flac');
      vi.stubGlobal('__TAURI__', {
        core: { invoke },
        webview: {
          getCurrentWebview: () => ({
            onDragDropEvent: (handler: Drop) => {
              drop = handler;
              return Promise.resolve(() => undefined);
            },
          }),
        },
      });
    });
    const held = (paths: string[]) => {
      act(() => {
        drop({ payload: { type: 'drop', paths } });
      });
    };

    it('plays a file of this computer where it is, without a copy', async () => {
      daemon.library.uploads.enabled = false;
      await open();
      await user.click(button('Open file'));
      expect(invoke).toHaveBeenCalledWith('select_file');
      await waitFor(() => {
        expect(daemon.bodies['POST /queue']).toEqual([
          { file: '/home/me/Low Water.flac', position: 0 },
        ]);
        expect(daemon.bodies['POST /queue/play']).toHaveLength(1);
      });
      held(['/home/me/b.wav', '/home/me/notes.txt']);
      await waitFor(() => {
        expect(daemon.bodies['POST /queue']?.[1]).toEqual({ file: '/home/me/b.wav' });
      });
      expect(await screen.findByRole('alert')).toHaveTextContent('Some of that isn’t a file type');
    });

    it('sends files to another computer through the page, not from a drop', async () => {
      await open({ address: 'http://10.0.0.2:8080' });
      held(['/home/me/b.wav']);
      expect(await screen.findByRole('alert')).toHaveTextContent('use Open file');
      expect(screen.queryByText(/Drop files here/)).not.toBeInTheDocument();
      await user.click(button('Open file'));
      expect(invoke).not.toHaveBeenCalled();
    });
  });
});

it('keeps what it knows, but changes nothing, while the daemon is away', async () => {
  daemon.queueUp(['One']);
  await open();
  daemon.up = false;
  act(() => {
    daemon.drop();
  });
  await waitFor(() => {
    expect(button('Open file')).toBeDisabled();
  });
  expect(button('Move One')).toBeDisabled();
  expect(button('Remove One')).toBeDisabled();
  expect(button(/^Play One/)).toBeDisabled();
  expect(button('Clear the queue')).toBeDisabled();
});

it('has everything on a phone, without the talk of dropping files', async () => {
  setWidth(375);
  daemon.queueUp(['One']);
  await open();
  expect(screen.getAllByRole('region').map((r) => r.getAttribute('aria-labelledby'))).toEqual([
    'sources-library',
    'sources-playlists',
    'sources-radio',
    'sources-phones',
    'sources-capture',
    'sources-queue',
  ]);
  expect(part('Queue').getByText('Drag to reorder.')).toBeInTheDocument();
});

describe('shuffle and repeat', () => {
  it('can be set at the queue, which says what comes after it', async () => {
    daemon.queueUp(['One', 'Two'], 0);
    daemon.change('transport', { file: '/music/One.flac', transport_state: 'Playing' });
    await open();
    const queue = part('Queue');
    await user.click(queue.getByRole('button', { name: 'Repeat: off' }));
    expect(await queue.findByText('Then the queue starts over.')).toBeInTheDocument();
    await user.click(queue.getByRole('button', { name: 'Shuffle' }));
    expect(await queue.findByText('Then the queue starts over, mixed again.')).toBeInTheDocument();
    await user.click(queue.getByRole('button', { name: 'Repeat: the queue' }));
    expect(await queue.findByText('What plays repeats until you press Next.')).toBeInTheDocument();
    expect(daemon.bodies['POST /queue/mode']).toEqual([
      { repeat: 'all' },
      { shuffle: true },
      { repeat: 'one' },
    ]);
  });
});

describe('playlists', () => {
  const song = (id: string) => ({ id, library: `music/${id}.flac`, title: id });

  it('are made from the queue, and a name that is taken replaces', async () => {
    daemon.queueUp(['One', 'Two'], 0);
    await open();
    expect(part('Playlists').getByText(/^No playlists yet/)).toBeInTheDocument();
    await user.click(button('Save the queue as a playlist'));
    const name = screen.getByLabelText('Save the queue as');
    expect(name).toHaveFocus();
    expect(button('Save')).toBeDisabled();
    await user.type(name, ' Road trip {Enter}');
    expect(await screen.findByText('Saved as “Road trip”.')).toBeInTheDocument();
    expect(
      part('Playlists').getByRole('button', { name: 'Open Road trip, 2 tracks' }),
    ).toBeEnabled();

    await user.click(button('Save the queue as a playlist'));
    await user.type(screen.getByLabelText('Save the queue as'), 'road trip');
    expect(screen.getByText(/^“Road trip” is there already/)).toBeInTheDocument();
    await user.click(button('Replace'));
    await waitFor(() => {
      expect(daemon.bodies['POST /playlists']).toEqual([
        { name: 'Road trip', replace: false, empty: false },
        { name: 'road trip', replace: true, empty: false },
      ]);
    });
  });

  it('open, play from any track, and lose one', async () => {
    daemon.setPlaylist('Evening', [song('One'), song('Two')]);
    const plays: unknown[] = [];
    daemon.on('POST /playlists/Evening/play', (body) => {
      plays.push(body);
      return { body: {} };
    });
    daemon.on('POST /playlists/Evening/queue', () => ({ status: 201, body: {} }));
    await open();
    await user.click(button('Play Evening'));
    await user.click(button('Open Evening, 2 tracks'));
    const evening = part('Evening');
    expect(evening.getByRole('heading', { name: 'Evening' })).toHaveFocus();
    await user.click(await evening.findByRole('button', { name: 'Play Two, FLAC file' }));
    await user.click(evening.getByRole('button', { name: 'Play all in Evening' }));
    expect(plays).toEqual([{}, { item: 'Two' }, {}]);
    await user.click(evening.getByRole('button', { name: 'Add Evening to the queue' }));
    expect(await evening.findByText('Evening added to the queue')).toBeInTheDocument();
    await user.click(evening.getByRole('button', { name: 'Remove One' }));
    await waitFor(() => {
      expect(evening.queryByRole('button', { name: 'Remove One' })).not.toBeInTheDocument();
    });
    await user.click(evening.getByRole('button', { name: 'All playlists' }));
    expect(button('Open Evening, 1 track')).toBeInTheDocument();
  });

  it('move a track, rename and delete', async () => {
    daemon.setPlaylist('Evening', [song('One'), song('Two')]);
    daemon.setPlaylist('Morning', []);
    const sent: unknown[] = [];
    const note = (body: unknown) => {
      sent.push(body);
      return { body: {} };
    };
    daemon.on('POST /playlists/Evening/move', note);
    daemon.on('PUT /playlists/Evening', note);
    await open();
    expect(button('Play Morning')).toBeDisabled();
    await user.click(button('Open Evening, 2 tracks'));
    (await screen.findByRole('button', { name: 'Move One' })).focus();
    await user.keyboard('{ArrowDown}');
    expect(await screen.findByText('One, 2 of 2')).toBeInTheDocument();

    await user.click(button('Rename'));
    const name = screen.getByLabelText('New name');
    await user.clear(name);
    await user.type(name, 'morning{Enter}');
    expect(screen.getByText('“Morning” is there already.')).toBeInTheDocument();
    await user.type(name, 's{Enter}');
    await waitFor(() => {
      expect(screen.queryByLabelText('New name')).not.toBeInTheDocument();
    });
    expect(sent).toEqual([{ id: 'One', to: 1 }, { name: 'mornings' }]);

    await user.click(button('Delete'));
    await user.click(button('Delete playlist'));
    expect(await screen.findByRole('heading', { name: 'Playlists' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Open Evening/ })).not.toBeInTheDocument();
  });

  it('take what + adds in the library, once one is chosen', async () => {
    daemon.listings = {
      '': listing('', { folders: [{ name: 'Music', path: 'music', available: true }] }),
      music: listing('music', { name: 'Music', tracks: [track('music/One.flac')] }),
    };
    const sent: unknown[] = [];
    daemon.on('POST /playlists/Evening/items', (body) => {
      sent.push(body);
      return { status: 201, body: {} };
    });
    await open();
    await user.click(await screen.findByRole('button', { name: 'Open Music, Folder' }));
    await screen.findByRole('button', { name: 'Add One to the queue' });
    expect(screen.queryByLabelText('+ adds to')).not.toBeInTheDocument();

    await user.type(screen.getByLabelText('New playlist'), 'Evening{Enter}');
    await user.selectOptions(await screen.findByLabelText('+ adds to'), 'Evening');
    await user.click(button('Add One to Evening'));
    expect(await screen.findByText('One added to Evening')).toBeInTheDocument();
    expect(sent).toEqual([{ library: 'music/One.flac' }]);
  });
});
