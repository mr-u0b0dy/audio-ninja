import { describe, expect, it, vi } from 'vitest';

import { LOCAL_DAEMON } from '../api';
import {
  KNOWN_STORAGE_KEY,
  daemonName,
  forget,
  hostOf,
  loadKnown,
  remember,
  saveKnown,
} from './known';

const STUDIO = { address: 'http://192.168.1.20:8080', token: 'abc' };

function storageWith(value: string | null) {
  return { getItem: vi.fn(() => value) };
}

describe('known daemons', () => {
  it('start with this computer and the current daemon', () => {
    expect(loadKnown(undefined, LOCAL_DAEMON)).toEqual([LOCAL_DAEMON]);
    expect(loadKnown(undefined, STUDIO)).toEqual([LOCAL_DAEMON, STUDIO]);
  });

  it('start with the daemon that served the page in a browser', () => {
    expect(loadKnown(undefined, STUDIO, { ...STUDIO, token: null })).toEqual([STUDIO]);
  });

  it('come back as they were saved', () => {
    const setItem = vi.fn();
    saveKnown({ setItem }, [LOCAL_DAEMON, STUDIO]);
    const [key, text] = setItem.mock.calls[0] as [string, string];
    expect(key).toBe(KNOWN_STORAGE_KEY);
    expect(loadKnown(storageWith(text), LOCAL_DAEMON)).toEqual([LOCAL_DAEMON, STUDIO]);
  });

  it('survive damaged or blocked storage', () => {
    expect(loadKnown(storageWith('{nope'), LOCAL_DAEMON)).toEqual([LOCAL_DAEMON]);
    expect(loadKnown(storageWith('{"a":1}'), LOCAL_DAEMON)).toEqual([LOCAL_DAEMON]);
    const odd = JSON.stringify([null, 3, { address: 'ftp://x' }, { address: 5 }, STUDIO]);
    expect(loadKnown(storageWith(odd), LOCAL_DAEMON)).toEqual([LOCAL_DAEMON, STUDIO]);
    const blocked = {
      setItem: () => {
        throw new Error('blocked');
      },
    };
    expect(() => {
      saveKnown(blocked, [STUDIO]);
    }).not.toThrow();
  });

  it('keep one entry per address, with the newest code', () => {
    const renewed = { ...STUDIO, token: 'new' };
    expect(remember([LOCAL_DAEMON, STUDIO], renewed)).toEqual([LOCAL_DAEMON, renewed]);
    expect(loadKnown(storageWith(JSON.stringify([STUDIO])), renewed)).toEqual([
      LOCAL_DAEMON,
      renewed,
    ]);
    expect(forget([LOCAL_DAEMON, STUDIO], STUDIO.address)).toEqual([LOCAL_DAEMON]);
  });

  it('go by where they are', () => {
    expect(daemonName('http://127.0.0.1:8080')).toBe('This computer');
    expect(daemonName('http://[::1]:9000')).toBe('This computer, port 9000');
    expect(daemonName('http://studio.local:8080')).toBe('studio.local');
    expect(daemonName('http://studio.local:9000')).toBe('studio.local:9000');
    expect(hostOf('http://studio.local')).toBe('studio.local:80');
    expect(hostOf('https://audio.example')).toBe('https://audio.example');
  });
});
