import { expect, it } from 'vitest';

import type { Schemas } from '../../api';
import {
  captureDevices,
  checkFile,
  describeTrack,
  isAudioFile,
  nameOfPath,
  whyNoUploads,
} from './files';

const uploads: Schemas['LibrarySettings']['uploads'] = {
  enabled: true,
  available: true,
  path: '/data/uploads',
  max_file_mb: 500,
  max_total_mb: 5000,
  keep_days: 30,
  files: 0,
  used_bytes: 0,
  extensions: ['wav', 'flac'],
};
const MB = 1024 * 1024;

it('refuses a file before sending what the daemon would refuse', () => {
  expect(checkFile({ name: 'a.FLAC', size: 500 * MB }, uploads)).toBeNull();
  expect(checkFile({ name: 'a.flac', size: 500 * MB + 1 }, uploads)).toBe(
    'It is larger than 500 MB, the most this daemon takes',
  );
  expect(checkFile({ name: 'a.zip', size: 1 }, uploads)).toBe(
    'It isn’t a file type Audio Ninja plays',
  );
  expect(checkFile({ name: 'flac', size: 1 }, uploads)).not.toBeNull();
  expect(checkFile({ name: 'a.wav', size: 0 }, uploads)).toBe('It is empty');
});

it('knows whether files can be sent at all', () => {
  expect(whyNoUploads(uploads)).toBeNull();
  expect(whyNoUploads({ ...uploads, enabled: false })).toBe('This daemon takes no files.');
  expect(whyNoUploads({ ...uploads, available: false, error: 'read-only disk' })).toBe(
    'This daemon can’t take files: read-only disk',
  );
  expect(isAudioFile('/music/Album/a.WAV', uploads.extensions)).toBe(true);
  expect(isAudioFile('/music/Album.flac/cover', uploads.extensions)).toBe(false);
  expect([nameOfPath('/music/a.wav'), nameOfPath('C:\\Music\\b.wav')]).toEqual(['a.wav', 'b.wav']);
});

it('describes a track with what is known of it', () => {
  const track: Schemas['LibraryTrack'] = {
    name: '02 Low Water.flac',
    path: 'music/02 Low Water.flac',
    size_bytes: 1,
    title: 'Low Water',
    status: 'ready',
    artist: 'The Lowlands',
    album_artist: null,
    album: 'Tidal Lines',
    disc_number: null,
    track_number: 2,
    duration_secs: 245.6,
    channels: 6,
    layout: '5.1',
    sample_rate: 48000,
    codec: 'flac',
  };
  expect(describeTrack(track)).toBe('The Lowlands · FLAC 5.1 · 4:05');
  const bare = { artist: null, layout: null, duration_secs: null, codec: null };
  expect(describeTrack({ ...track, ...bare, status: 'unread' })).toBe('FLAC');
  expect(describeTrack({ ...track, ...bare, status: 'unreadable' })).toBe(
    'Can’t be opened as audio',
  );
});

it('lists the inputs that can be recorded, under their whole name', () => {
  const input = (name: string, device_type: string) => ({
    id: 'input_0',
    name,
    device_type,
    max_channels: 2,
    available: true,
    noise_reduction: null,
  });
  expect(
    captureDevices([
      // What the computer plays has a button of its own.
      input('System Audio Loopback', 'loopback'),
      input('Monitor of HDA Intel (Analog)', 'monitor'),
      input('USB Mic', 'microphone'),
    ]),
  ).toEqual(['Monitor of HDA Intel (Analog)', 'USB Mic']);
});
