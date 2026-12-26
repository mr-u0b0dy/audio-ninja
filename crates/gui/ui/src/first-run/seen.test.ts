import { describe, expect, it } from 'vitest';

import { FIRST_RUN_STORAGE_KEY, loadSeen, saveSeen } from './seen';

describe('what a device remembers of the first setup', () => {
  const nothing = { connected: false, skipped: [] };

  it('adds up', () => {
    window.localStorage.clear();
    expect(loadSeen(window.localStorage)).toEqual(nothing);
    saveSeen(window.localStorage, { skip: 'http://a' });
    saveSeen(window.localStorage, { skip: 'http://a' });
    saveSeen(window.localStorage, { connected: true });
    expect(loadSeen(window.localStorage)).toEqual({ connected: true, skipped: ['http://a'] });
  });

  it('is nothing where storage is damaged or blocked', () => {
    window.localStorage.setItem(FIRST_RUN_STORAGE_KEY, '{"skipped": [1], "connected": "yes"');
    expect(loadSeen(window.localStorage)).toEqual(nothing);
    window.localStorage.setItem(FIRST_RUN_STORAGE_KEY, '{"skipped": [1], "connected": "yes"}');
    expect(loadSeen(window.localStorage)).toEqual(nothing);
    expect(loadSeen(undefined)).toEqual(nothing);
    saveSeen(undefined, { connected: true });
  });
});
