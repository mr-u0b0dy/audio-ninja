import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../api';
import type { Schemas } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { setWidth } from '../test/viewport';
import { NowPlaying } from './NowPlaying';

let daemon: MockDaemon;
const user = userEvent.setup();

beforeEach(() => {
  daemon = new MockDaemon();
});

function load(state: Schemas['PlaybackStatus']['transport_state'] = 'Playing') {
  Object.assign(daemon.topics.transport, {
    file: '/music/Tidal Lines.flac',
    channels: 2,
    sample_rate: 44_100,
    transport_state: state,
  });
  Object.assign(daemon.topics.position, {
    position: 92 * 48_000,
    total_samples: 245 * 48_000,
    transport_state: state,
  });
}

function queue(count: number, current: number | null) {
  const items = Array.from({ length: count }, (_, i) => ({
    id: `q${i}`,
    file: `/music/Track ${i}.flac`,
  }));
  Object.assign(daemon.topics.queue, {
    items,
    current: current === null ? null : `q${current}`,
    current_index: current,
  });
}

function play(now: Partial<Schemas['NowPlaying']>) {
  Object.assign(daemon.topics.now_playing, { kind: 'file', ...now });
}

const art = (id: string) => ({
  id,
  url: `/api/v1/now-playing/artwork?id=${id}`,
  content_type: 'image/jpeg' as const,
});
const cover = () => document.querySelector('.cover img');

async function open(token: string | null = null) {
  const store = daemon.store({ token });
  render(
    <DaemonProvider store={store}>
      <NowPlaying />
    </DaemonProvider>,
  );
  await waitFor(() => {
    expect(store.getState().connection.phase).toBe('live');
    expect(store.getState().layout).toBeDefined();
  });
  return store;
}

const button = (name: string) => screen.getByRole('button', { name });

describe('what is playing', () => {
  it('has its title, source and format', async () => {
    load();
    await open();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Tidal Lines');
    expect(screen.getByText('FLAC file')).toBeInTheDocument();
    expect(screen.getByText('Stereo → your 2.0 room. 44.1 kHz.')).toBeInTheDocument();
  });

  it('has the names the daemon knows, and what it comes from', async () => {
    load();
    play({ title: 'Low Water', artist: 'The Lowlands' });
    await open();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Low Water');
    expect(screen.getByText('The Lowlands')).toBeInTheDocument();
    expect(screen.getByText('FLAC file')).toBeInTheDocument();
    expect(cover()).toBeNull();
  });

  it('is nothing: says so and leads to Sources, with the room at rest', async () => {
    await open();
    expect(screen.getByRole('heading', { name: 'Nothing playing' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open Sources' })).toHaveAttribute('href', '#/sources');
    expect(screen.getByRole('img', { name: 'Front left' })).toHaveClass('speaker--rest');
    expect(screen.queryByRole('slider', { name: 'Position' })).not.toBeInTheDocument();
  });
});

describe('the cover', () => {
  const created = vi.fn<(blob: Blob) => string>();
  const revoked = vi.fn<(url: string) => void>();

  beforeEach(() => {
    created.mockReset().mockImplementation(() => `blob:${created.mock.calls.length}`);
    revoked.mockReset();
    vi.stubGlobal(
      'URL',
      Object.assign(URL, { createObjectURL: created, revokeObjectURL: revoked }),
    );
    daemon.token = 'secret';
    daemon.on('GET /now-playing/artwork', (_, url) =>
      url?.searchParams.get('id') === 'gone' ? { status: 404 } : { picture: 'JPEG' },
    );
    load();
  });

  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it('is fetched with the code, and again when it changes', async () => {
    play({ title: 'One', artwork: art('one') });
    await open('secret');
    await waitFor(() => {
      expect(cover()).toHaveAttribute('src', 'blob:1');
    });
    act(() => {
      daemon.change('now_playing', { title: 'Two', artwork: art('two') });
    });
    await waitFor(() => {
      expect(cover()).toHaveAttribute('src', 'blob:2');
    });
    expect(revoked).toHaveBeenCalledExactlyOnceWith('blob:1');
    act(() => {
      daemon.change('now_playing', { title: 'Three', artwork: null });
    });
    expect(cover()).toBeNull();
  });

  it("leaves no gap when it can't be had or shown", async () => {
    play({ title: 'One', artwork: art('gone') });
    await open('secret');
    await waitFor(() => {
      expect(document.querySelector('.cover')).toBeNull();
    });
    act(() => {
      daemon.change('now_playing', { title: 'Two', artwork: art('broken') });
    });
    await waitFor(() => {
      expect(cover()).not.toBeNull();
    });
    fireEvent.error(cover() as Element);
    expect(document.querySelector('.cover')).toBeNull();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Two');
  });
});

describe('the transport', () => {
  it('pauses and plays the daemon', async () => {
    load();
    await open();
    await user.click(button('Pause'));
    await user.click(await screen.findByRole('button', { name: 'Play' }));
    expect(await screen.findByRole('button', { name: 'Pause' })).toBeEnabled();
    expect(daemon.requests).toContain('POST /transport/pause');
    expect(daemon.requests).toContain('POST /transport/play');
    expect(daemon.topics.transport.transport_state).toBe('Playing');
  });

  it('stops at the start, also while paused', async () => {
    load('Paused');
    daemon.on('POST /transport/stop', () => {
      daemon.change('transport', { transport_state: 'Stopped' });
      daemon.change('position', { transport_state: 'Stopped', position: 0 });
      return {};
    });
    await open();
    await user.click(button('Stop'));
    await waitFor(() => {
      expect(button('Stop')).toBeDisabled();
    });
    expect(screen.getByRole('slider', { name: 'Position' })).toHaveAttribute(
      'aria-valuetext',
      '0:00 of 4:05',
    );
    expect(button('Play')).toBeEnabled();
  });

  it('says why stop did not work', async () => {
    load();
    daemon.on('POST /transport/stop', () => ({ status: 500, body: { error: 'no engine' } }));
    await open();
    await user.click(button('Stop'));
    expect(await screen.findByRole('alert')).toHaveTextContent("Couldn't stop: no engine");
  });

  it('has nothing to stop when only the queue waits', async () => {
    queue(2, null);
    await open();
    expect(button('Play')).toBeEnabled();
    expect(button('Stop')).toBeDisabled();
  });

  it('skips through the queue as far as it goes', async () => {
    load();
    queue(3, 1);
    daemon.on('POST /queue/next', () => {
      daemon.change('queue', { current: 'q2', current_index: 2 });
      return { body: {} };
    });
    daemon.on('POST /queue/previous', () => ({ status: 502, body: { error: 'no such file' } }));
    await open();
    await user.click(button('Next'));
    await waitFor(() => {
      expect(button('Next')).toBeDisabled();
    });
    await user.click(button('Previous'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't play the previous one: no such file",
    );
  });

  it('starts over after the last one when the queue repeats', async () => {
    load();
    queue(3, 2);
    daemon.on('POST /queue/mode', (body) => {
      daemon.change('queue', body as object);
      return { body: {} };
    });
    await open();
    expect(button('Next')).toBeDisabled();
    await user.click(button('Repeat: off'));
    await waitFor(() => {
      expect(button('Next')).toBeEnabled();
    });
    await user.click(button('Repeat: the queue'));
    await user.click(await screen.findByRole('button', { name: 'Repeat: this one' }));
    expect(await screen.findByRole('button', { name: 'Repeat: off' })).toBeInTheDocument();
    expect(button('Next')).toBeDisabled();
  });

  it('turns shuffle on and off, and says when that fails', async () => {
    load();
    queue(3, 0);
    daemon.on('POST /queue/mode', (body) => {
      daemon.change('queue', body as object);
      return { body: {} };
    });
    await open();
    const shuffle = () => screen.findByRole('button', { name: 'Shuffle', pressed: true });
    expect(button('Shuffle')).toHaveAttribute('aria-pressed', 'false');
    await user.click(button('Shuffle'));
    daemon.on('POST /queue/mode', () => ({ status: 500, body: { error: 'no' } }));
    await user.click(await shuffle());
    expect(await screen.findByRole('alert')).toHaveTextContent("Couldn't change shuffle: no");
    expect(await shuffle()).toBeEnabled();
  });

  it('has nowhere to skip to without a queue', async () => {
    load();
    await open();
    expect(button('Next')).toBeDisabled();
    expect(button('Previous')).toBeDisabled();
  });

  it('changes the volume', async () => {
    load();
    await open();
    fireEvent.change(screen.getByRole('slider', { name: 'Volume' }), { target: { value: '-12' } });
    await waitFor(() => {
      expect(daemon.topics.config.processing.volume_db).toBe(-12);
    });
  });
});

describe('the position', () => {
  const slider = () => screen.getByRole('slider', { name: 'Position' });
  const seeks: number[] = [];

  beforeEach(() => {
    seeks.length = 0;
    daemon.on('POST /transport/seek', (body) => {
      const { position } = body as { position: number };
      seeks.push(position);
      daemon.change('position', { position });
      return {};
    });
  });

  it('goes where it is dragged once let go', async () => {
    load();
    await open();
    expect(slider()).toHaveAttribute('aria-valuetext', '1:32 of 4:05');
    fireEvent.input(slider(), { target: { value: '120' } });
    fireEvent.input(slider(), { target: { value: '180' } });
    expect(slider()).toHaveAttribute('aria-valuetext', '3:00 of 4:05');
    expect(seeks).toEqual([]);
    act(() => {
      slider().dispatchEvent(new Event('change'));
    });
    await waitFor(() => {
      expect(seeks).toEqual([180 * 48_000]);
    });
    expect(slider()).toHaveAttribute('aria-valuetext', '3:00 of 4:05');
  });

  it('follows the daemon after a drag that ends where it began', async () => {
    load();
    await open();
    fireEvent.input(slider(), { target: { value: '180' } });
    fireEvent.input(slider(), { target: { value: '93' } });
    fireEvent.pointerUp(slider());
    await waitFor(() => {
      expect(slider()).toHaveAttribute('aria-valuetext', '1:32 of 4:05');
    });
    expect(seeks).toEqual([]);
  });

  it('moves 5 seconds a key, and goes there once the key rests', async () => {
    load();
    await open();
    slider().focus();
    await user.keyboard('{ArrowRight}{ArrowRight}{ArrowRight}{ArrowLeft}');
    expect(slider()).toHaveAttribute('aria-valuetext', '1:42 of 4:05');
    await waitFor(() => {
      expect(seeks).toEqual([102 * 48_000]);
    });
  });

  it('follows the daemon again afterwards, also when the seek failed', async () => {
    load();
    daemon.on('POST /transport/seek', () => ({ status: 400, body: { error: 'not seekable' } }));
    await open();
    slider().focus();
    await user.keyboard('{ArrowRight}');
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't go to that place: not seekable",
    );
    await waitFor(() => {
      expect(slider()).toHaveAttribute('aria-valuetext', '1:32 of 4:05');
    });
  });

  it('is "Live" for what has no end', async () => {
    load();
    daemon.topics.transport.file = null;
    daemon.topics.transport.live = {
      device: 'USB Audio',
      backlog_ms: 5,
      overruns: 0,
      underflows: 0,
      slipped_frames: 0,
      error: null,
      noise_reduction: null,
    };
    await open();
    expect(screen.getByText('Live')).toBeInTheDocument();
    expect(screen.queryByRole('slider', { name: 'Position' })).not.toBeInTheDocument();
  });
});

describe('the room', () => {
  const left = (name: string) => screen.findByRole('img', { name });
  const metersOn = () => daemon.open.some((s) => s.topics.has('meters'));
  async function sound() {
    await waitFor(() => {
      expect(metersOn()).toBe(true);
    });
    act(() => {
      daemon.change('meters', {});
    });
  }

  it('lights up with the sound and rests when it stops', async () => {
    load();
    await open();
    await sound();
    expect(await left('Front left, playing')).toBeInTheDocument();
    act(() => {
      daemon.change('transport', { transport_state: 'Paused' });
    });
    expect(await left('Front left')).toHaveClass('speaker--rest');
    expect(metersOn()).toBe(false);
  });

  it('lights up for a test tone too', async () => {
    daemon.topics.speakers.test_tone = 'FL';
    await open();
    await sound();
    expect(await left('Front left, playing')).toBeInTheDocument();
  });

  it('shows the stereo zones by name', async () => {
    daemon.zones = ['http:kitchen', 'gone'];
    const kitchen = { id: 'http:kitchen', name: 'Kitchen', kind: 'dlna' };
    daemon.on('GET /sinks', () => ({ body: { sinks: [kitchen], default_sink: null, active: [] } }));
    await open();
    const zones = within(await screen.findByRole('list', { name: 'Stereo zones' }));
    await waitFor(() => {
      expect(zones.getAllByRole('listitem').map((li) => li.textContent)).toEqual([
        'Kitchen Stereo zone · DLNA',
        'gone Stereo zone',
      ]);
    });
  });

  it('says when there is no layout, and when it cannot be read', async () => {
    daemon.layout = null;
    const store = await open();
    expect(await screen.findByRole('link', { name: 'Open Room' })).toHaveAttribute(
      'href',
      '#/room',
    );

    daemon.on('GET /layout', () => ({ status: 500, body: { error: 'disk full' } }));
    await act(() => store.refresh('layout'));
    expect(screen.getByText(/disk full/)).toBeInTheDocument();
    const { layout } = new MockDaemon();
    daemon.on('GET /layout', () => ({ body: layout }));
    await user.click(button('Try again'));
    expect(await left('Front left')).toBeInTheDocument();
  });

  it('comes first on a phone', async () => {
    load();
    setWidth(375);
    await open();
    const room = screen.getByRole('region', { name: 'Room' });
    const title = screen.getByRole('heading', { level: 1 });
    expect(room.compareDocumentPosition(title)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    setWidth(1280);
    expect(
      screen
        .getByRole('region', { name: 'Room' })
        .compareDocumentPosition(screen.getByRole('heading', { level: 1 })),
    ).toBe(Node.DOCUMENT_POSITION_PRECEDING);
  });
});

describe('up next', () => {
  const items = () =>
    within(screen.getByRole('region', { name: 'Up next' }))
      .getAllByRole('listitem')
      .map((li) => li.textContent);

  it('has the three items after the current one, and how many wait', async () => {
    load();
    queue(6, 1);
    const radio = { id: 'r', url: 'http://radio.example/main', title: 'Radio Paradise' };
    const library = { id: 'l', library: 'music/An Album/Song.mp3', title: 'Song' };
    daemon.topics.queue.items.splice(3, 2, radio, library);
    await open();
    expect(items()).toEqual(['Track 2FLAC file', 'Radio ParadiseInternet radio', 'SongMP3 file']);
    expect(screen.getByRole('link', { name: 'Open queue, 4 waiting' })).toHaveAttribute(
      'href',
      '#/sources/queue',
    );
  });

  it('is not there at the end of the queue', async () => {
    load();
    queue(2, 1);
    await open();
    expect(screen.queryByRole('region', { name: 'Up next' })).not.toBeInTheDocument();
  });
});
