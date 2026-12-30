import { expect, it } from 'vitest';

import type { Schemas } from '../../api';
import { receiverRows, whatTheySee } from './receiverRows';

const dlna: Schemas['Receiver'] = {
  id: 'dlna',
  label: 'DLNA / UPnP',
  enabled: false,
  state: 'off',
  name: 'Living room',
  port: 49210,
};
const view = (...receivers: Schemas['Receiver'][]): Schemas['ReceiversView'] => ({
  policy: 'last_wins',
  active: null,
  receivers,
});
const detail = (receiver: Partial<Schemas['Receiver']>, more: object = {}) =>
  receiverRows({ ...view({ ...dlna, ...receiver }), ...more }).find((r) => r.id === 'dlna');

it('says what each receiver is doing', () => {
  expect(detail({})).toMatchObject({ detail: 'Off', on: false, tone: 'quiet' });
  expect(detail({ enabled: true, state: 'waiting' })).toMatchObject({ detail: 'Ready', on: true });
  const active = {
    receiver: 'dlna',
    sender: { address: '192.168.1.9', name: 'Pixel 9' },
    track: {},
  };
  expect(detail({ enabled: true, state: 'active' }, { active })).toMatchObject({
    detail: 'Playing now, from Pixel 9',
    tone: 'live',
  });
  expect(
    detail({ enabled: true, state: 'error', last_error: 'port 49210 is in use' }),
  ).toMatchObject({ detail: 'Couldn’t start: port 49210 is in use', tone: 'problem' });
  expect(
    detail({
      enabled: true,
      state: 'waiting',
      warning: 'apps cannot find it, because it is not announced',
    }),
  ).toMatchObject({
    detail: 'On, but apps cannot find it, because it is not announced',
    tone: 'problem',
  });
});

it('lists the ones this build lacks, and says so', () => {
  expect(receiverRows(view(dlna)).map((r) => [r.label, r.on, r.detail])).toEqual([
    [
      'Spotify',
      null,
      'Plays through Spotify’s own player, on Linux. See “Play Spotify” in the documentation',
    ],
    ['AirPlay', null, 'AirPlay isn’t in this build'],
    ['DLNA / UPnP', false, 'Off'],
    ['Music Assistant', null, 'Snapcast and Sendspin servers can’t play to this build'],
  ]);
});

it('uses what the daemon has instead, also what this app has never heard of', () => {
  const airplay = { ...dlna, id: 'airplay', label: 'AirPlay 1', enabled: true };
  const rows = receiverRows(
    view(
      dlna,
      { ...airplay, state: 'waiting' },
      { ...dlna, id: 'snapcast', label: 'Snapcast' },
      { ...dlna, id: 'chromecast', label: 'Cast' },
    ),
  );
  expect(rows.map((r) => r.label)).toEqual([
    'Spotify',
    'AirPlay 1',
    'DLNA / UPnP',
    'Snapcast',
    'Cast',
  ]);
  expect(rows[1]?.detail).toBe('Ready. iPhones, iPads and Macs may not play to it');
});

it('says what the apps see and who wins', () => {
  const on = { ...dlna, enabled: true };
  expect(whatTheySee(view(on))).toBe(
    'These apps see Audio Ninja as “Living room”. Whoever starts playing last takes over.',
  );
  expect(whatTheySee({ ...view(on, { ...on, name: 'Den' }), policy: 'keep_playing' })).toBe(
    'These apps see Audio Ninja as “Living room” or “Den”. Whoever is playing keeps the speakers until they stop.',
  );
  expect(whatTheySee(view(dlna))).toBe(
    'Turn one on, and any phone or app on your network can play to these speakers, without a code.',
  );
});
