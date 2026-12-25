import { act, renderHook, waitFor } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';

import { VIEW_IDS, href, navigate, parseRoute, useRoute } from './router';

afterEach(() => {
  window.location.hash = '';
});

describe('router', () => {
  it('reads every view and what follows it', () => {
    for (const view of VIEW_IDS) {
      expect(parseRoute(href(view))).toEqual({ view, rest: [] });
    }
    expect(parseRoute('#/room/edit')).toEqual({ view: 'room', rest: ['edit'] });
    const odd = href('sources', 'a/b c%');
    expect(parseRoute(odd)).toEqual({ view: 'sources', rest: ['a/b c%'] });
  });

  it('opens Now playing for an empty, unknown or broken address', () => {
    for (const hash of ['', '#', '#/', '#/nope', '#/nope/edit', '#/constructor']) {
      expect(parseRoute(hash)).toEqual({ view: 'now-playing', rest: [] });
    }
    expect(parseRoute('#/room/%E0%A4%A')).toEqual({ view: 'room', rest: ['%E0%A4%A'] });
  });

  it('follows links, code and the back button', async () => {
    const { result } = renderHook(() => useRoute());
    expect(result.current.view).toBe('now-playing');
    act(() => {
      navigate(href('sources'));
    });
    await waitFor(() => {
      expect(result.current.view).toBe('sources');
    });
    act(() => {
      navigate(href('room'), { replace: true });
    });
    await waitFor(() => {
      expect(result.current.view).toBe('room');
    });
    act(() => {
      window.history.back();
    });
    await waitFor(() => {
      expect(result.current.view).toBe('now-playing');
    });
  });
});
