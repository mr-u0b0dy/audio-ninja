import { describe, expect, it } from 'vitest';

import {
  CONNECTION_STORAGE_KEY,
  LOCAL_DAEMON,
  homeDaemon,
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

describe('the daemon to start with', () => {
  const served = { address: 'http://192.168.1.20:8080', token: null };

  it('is the one that served the page, and else the one on this computer', () => {
    expect(homeDaemon(true, 'http://192.168.1.20:8080')).toEqual(served);
    expect(homeDaemon(false, 'tauri://localhost')).toEqual(LOCAL_DAEMON);
    expect(homeDaemon()).toEqual(LOCAL_DAEMON);
  });

  it('gives way to the saved one', () => {
    expect(loadConnection(undefined, served)).toEqual(served);
    saveConnection(localStorage, { ...served, token: 'abc' });
    expect(loadConnection(localStorage, served)).toEqual({ ...served, token: 'abc' });
    localStorage.removeItem(CONNECTION_STORAGE_KEY);
  });

  it('keeps port 80', () => {
    saveConnection(localStorage, { address: 'http://studio', token: null });
    expect(loadConnection(localStorage)?.address).toBe('http://studio');
    localStorage.removeItem(CONNECTION_STORAGE_KEY);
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
