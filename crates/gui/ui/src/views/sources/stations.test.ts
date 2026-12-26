import { expect, it } from 'vitest';

import {
  STATIONS_STORAGE_KEY,
  addStation,
  describeStation,
  learnStation,
  loadStations,
  readStationUrl,
  saveStations,
} from './stations';

const url = 'https://radio.example/main';

it('takes the address of a stream, and says what else it can’t take', () => {
  expect(readStationUrl(` ${url} `)).toEqual({ url });
  expect(readStationUrl('radio.example:8000/main')).toEqual({
    url: 'http://radio.example:8000/main',
  });
  expect(readStationUrl('')).toEqual({ problem: 'Paste the address of a stream first.' });
  expect(readStationUrl('two words')).toEqual({
    problem: 'That isn’t an address. It should look like https://radio.example/stream.mp3',
  });
  expect(readStationUrl('ftp://radio.example/a')).toHaveProperty('problem');
  for (const list of ['https://radio.example/listen.m3u', 'https://radio.example/a.PLS?x=1']) {
    expect(readStationUrl(list)).toEqual({
      problem:
        'That is a playlist file. Open it in a text editor and paste the address inside it here.',
    });
  }
});

it('keeps stations on this device, without double or damaged ones', () => {
  const kept = new Map<string, string>();
  const storage = {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
  };
  expect(loadStations(storage)).toEqual([]);
  const stations = addStation(addStation([], url), url);
  expect(stations).toEqual([{ url }]);
  saveStations(storage, stations);
  expect(loadStations(storage)).toEqual([{ url }]);
  kept.set(STATIONS_STORAGE_KEY, '[{"url":"ftp://x"},{"name":"no url"},7,{"url":"http://a/b"}]');
  expect(loadStations(storage)).toEqual([{ url: 'http://a/b' }]);
  kept.set(STATIONS_STORAGE_KEY, '{');
  expect(loadStations(storage)).toEqual([]);
  expect(loadStations(undefined)).toEqual([]);
});

it('learns what a station is called and sends once it plays', () => {
  const stations = [{ url }, { url: 'http://other.example/' }];
  const heard = { url, station: 'Radio One', codec: 'mp3' };
  const learnt = learnStation(stations, heard, 2);
  expect(learnt).toEqual([
    { url, name: 'Radio One', codec: 'mp3', channels: 2 },
    { url: 'http://other.example/' },
  ]);
  // Nothing new: the same list, so nothing is saved or drawn again.
  expect(learnStation(learnt, heard, 2)).toBe(learnt);
  expect(learnStation(learnt, { ...heard, url: 'http://unknown/' }, 2)).toBe(learnt);
  // While it connects, not everything is known. What was stays.
  expect(learnStation(learnt, { url, station: null, codec: '' }, 0)).toBe(learnt);
});

it('names a station by its address until it is known', () => {
  expect(describeStation({ url })).toEqual({
    title: 'radio.example/main',
    detail: 'Not played yet',
  });
  expect(describeStation({ url: 'http://radio.example:8000/' }).title).toBe('radio.example:8000');
  expect(describeStation({ url, name: 'Radio One', codec: 'flac', channels: 2 })).toEqual({
    title: 'Radio One',
    detail: 'FLAC · stereo',
  });
  expect(describeStation({ url, codec: 'mp3', channels: 6 }).detail).toBe('MP3 · 6 channels');
});
