import { describe, expect, it } from 'vitest';

import type { Schemas } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { describeNowPlaying, formatTime, formatVolume, sliderToDb } from './nowPlaying';

const { transport: stopped, queue: empty } = new MockDaemon().topics;

function withFile(file: string) {
  return { ...stopped, file };
}
function withStream(part: Partial<Schemas['NetStreamStatus']>) {
  const stream: Schemas['NetStreamStatus'] = {
    url: 'http://radio.example:8000/main',
    state: 'playing',
    station: null,
    title: null,
    codec: 'mp3',
    buffered_ms: 2000,
    buffer_ms: 2000,
    reconnects: 0,
    underruns: 0,
    last_error: null,
    ...part,
  };
  return { ...stopped, stream };
}

describe('describeNowPlaying', () => {
  it('is null when nothing is loaded or known', () => {
    expect(describeNowPlaying(undefined, undefined)).toBeNull();
    expect(describeNowPlaying(stopped, empty)).toBeNull();
  });

  it('names files from either kind of path, and by their queue title', () => {
    expect(describeNowPlaying(withFile('/music/Tidal Lines.iamf'), empty)).toEqual({
      title: 'Tidal Lines',
      detail: 'IAMF file',
    });
    expect(describeNowPlaying(withFile('C:\\Music\\a.b.flac'), empty)?.title).toBe('a.b');
    expect(describeNowPlaying(withFile('/music/.hidden'), empty)).toEqual({
      title: '.hidden',
      detail: 'File',
    });
    const queue = {
      items: [{ id: '1', file: '/music/01.flac', title: 'Low Water' }],
      current: '1',
      current_index: 0,
      shuffle: false,
      repeat: 'off' as const,
    };
    expect(describeNowPlaying(withFile('/music/01.flac'), queue)?.title).toBe('Low Water');
    expect(describeNowPlaying(withFile('/music/other.flac'), queue)?.title).toBe('other');
    // A track of the music library is queued by its library path.
    const library = {
      ...queue,
      items: [{ id: '1', library: 'music/Tidal Lines/01.flac', title: 'Low Water' }],
    };
    expect(describeNowPlaying(withFile('/srv/Tidal Lines/01.flac'), library)?.title).toBe(
      'Low Water',
    );
    expect(describeNowPlaying(withFile('/srv/other.flac'), library)?.title).toBe('other');
  });

  it('names streams by what they send, and says when one is in trouble', () => {
    expect(describeNowPlaying(withStream({}), empty)).toEqual({
      title: 'radio.example',
      detail: 'Internet radio',
    });
    expect(describeNowPlaying(withStream({ station: 'Radio One', title: 'Song' }), empty)).toEqual({
      title: 'Song',
      detail: 'Radio One',
    });
    const failed = withStream({ station: 'Radio One', state: 'failed', last_error: 'HTTP 404' });
    expect(describeNowPlaying(failed, empty)).toEqual({
      title: 'Radio One',
      detail: 'Stopped: HTTP 404',
    });
  });

  it('says which phone or app sends the music', () => {
    const dlna = { id: 'dlna', label: 'DLNA / UPnP', enabled: true, state: 'active' as const };
    const sent = (track: object, name?: string) => ({
      policy: 'last_wins' as const,
      active: {
        receiver: 'dlna',
        sender: { address: '192.168.1.9', ...(name ? { name } : {}) },
        track,
      },
      receivers: [{ ...dlna, name: 'Living room', port: 49210 }],
    });
    const track = { title: 'Tidal Lines', artist: 'The Lowlands' };
    expect(describeNowPlaying(withStream({}), empty, sent(track, 'Pixel 9'))).toEqual({
      title: 'Tidal Lines',
      artist: 'The Lowlands',
      detail: 'DLNA / UPnP, from Pixel 9',
    });
    expect(describeNowPlaying(withStream({}), empty, sent({}))).toEqual({
      title: 'Unknown title',
      detail: 'DLNA / UPnP, from 192.168.1.9',
    });
    const failed = withStream({ state: 'failed', last_error: 'HTTP 404' });
    expect(describeNowPlaying(failed, empty, sent(track))?.detail).toBe('Stopped: HTTP 404');
    expect(describeNowPlaying(withFile('/music/a.flac'), empty, sent(track))?.title).toBe('a');
  });

  it('names a live input by its device', () => {
    const live = {
      device: 'USB Audio',
      backlog_ms: 5,
      overruns: 0,
      underflows: 0,
      slipped_frames: 0,
      error: null,
      noise_reduction: null,
    };
    expect(describeNowPlaying({ ...stopped, live }, empty)).toEqual({
      title: 'USB Audio',
      detail: 'Live input',
    });
  });
});

it('formats times and volume', () => {
  expect([0, 92.9, 3723, -1].map(formatTime)).toEqual(['0:00', '1:32', '1:02:03', '0:00']);
  expect([0, -14, -13.6, -0.2, -79, -80].map(formatVolume)).toEqual([
    '0 dB',
    '−14 dB',
    '−14 dB',
    '0 dB',
    '−79 dB',
    'Silent',
  ]);
  expect([-60, -59, 0].map(sliderToDb)).toEqual([-80, -59, 0]);
});
