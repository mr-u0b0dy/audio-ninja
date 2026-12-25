import { describe, expect, it } from 'vitest';

import {
  CONNECTION_STORAGE_KEY,
  LOCAL_DAEMON,
  loadConnection,
  parseAddress,
  saveConnection,
} from './connection';

describe('parseAddress', () => {
  it.each([
    ['192.168.1.20', 'http://192.168.1.20:8080'],
    [' studio.local ', 'http://studio.local:8080'],
    ['studio.local:9000', 'http://studio.local:9000'],
    ['localhost:80', 'http://localhost'],
    ['[fe80::1]', 'http://[fe80::1]:8080'],
    ['http://studio.local', 'http://studio.local:8080'],
    ['http://studio.local:8080/api/v1', 'http://studio.local:8080'],
    ['HTTP://Studio.local/', 'http://studio.local:8080'],
    ['https://audio.example.org', 'https://audio.example.org'],
    ['https://audio.example.org:8443/x?y#z', 'https://audio.example.org:8443'],
  ])('reads %s as %s', (typed, origin) => {
    expect(parseAddress(typed)).toBe(origin);
  });

  it.each([
    '',
    '   ',
    'two words',
    'ftp://studio.local',
    'http://',
    'studio:port',
    'me:pw@studio.local',
  ])('refuses "%s"', (typed) => {
    expect(parseAddress(typed)).toBeNull();
  });
});

describe('the saved connection', () => {
  const storageWith = (text: string | null) => ({ getItem: () => text });

  it('comes back as saved', () => {
    const connection = { address: 'http://studio.local:9000', token: 'abc' };
    saveConnection(localStorage, connection);
    expect(loadConnection(localStorage)).toEqual(connection);
    localStorage.removeItem(CONNECTION_STORAGE_KEY);
  });

  it.each([null, '', '{', '7', '{"address":"no good"}', '{"address":5}'])(
    'is the daemon on this computer when %s is stored',
    (text) => {
      expect(loadConnection(storageWith(text))).toEqual(LOCAL_DAEMON);
    },
  );

  it('survives blocked storage', () => {
    const blocked = () => {
      throw new Error('blocked');
    };
    expect(loadConnection({ getItem: blocked })).toEqual(LOCAL_DAEMON);
    expect(loadConnection(undefined)).toEqual(LOCAL_DAEMON);
    expect(() => {
      saveConnection({ setItem: blocked }, LOCAL_DAEMON);
    }).not.toThrow();
  });
});
