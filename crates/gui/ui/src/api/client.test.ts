import { afterEach, beforeEach, describe, expect, expectTypeOf, it, vi } from 'vitest';

import { ApiClient, ApiError } from './client';
import type { Schemas } from './client';

const ADDRESS = 'http://127.0.0.1:8080';

function clientAnswering(answer: () => Response | Promise<Response>, token?: string) {
  const fetch = vi.fn<typeof globalThis.fetch>(async () => answer());
  const onUnauthorized = vi.fn();
  const api = new ApiClient({ address: ADDRESS, token: token ?? null, fetch, onUnauthorized });
  const sent = () => {
    const [url, init] = fetch.mock.calls[0] ?? [];
    return { url, method: init?.method, headers: init?.headers, body: init?.body };
  };
  return { api, fetch, sent, onUnauthorized };
}

const failure = (call: Promise<unknown>) =>
  call.then(
    () => {
      throw new Error('the call succeeded');
    },
    (error: unknown) => error as ApiError,
  );

describe('ApiClient', () => {
  it('gets JSON, typed from the OpenAPI file', async () => {
    const status = { status: 'running', version: '0.1.0', uptime_secs: 5 };
    const { api, sent } = clientAnswering(() => Response.json(status));
    const answer = await api.get('/status');
    expect(answer).toEqual(status);
    expectTypeOf(answer).toEqualTypeOf<Schemas['StatusResponse']>();
    expect(sent()).toEqual({
      url: `${ADDRESS}/api/v1/status`,
      method: 'GET',
      headers: {},
      body: undefined,
    });
  });

  it('sends the token and a JSON body', async () => {
    const { api, sent } = clientAnswering(() => new Response(null), 's3cret');
    expect(await api.post('/transport/seek', { body: { position: 42 } })).toBeUndefined();
    expect(sent()).toEqual({
      url: `${ADDRESS}/api/v1/transport/seek`,
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: 'Bearer s3cret' },
      body: '{"position":42}',
    });
  });

  it('fills in and escapes path parameters', async () => {
    const { api, sent } = clientAnswering(() => new Response(null, { status: 204 }));
    await api.delete('/streams/{name}', { path: { name: 'living room/2' } });
    expect(sent().url).toBe(`${ADDRESS}/api/v1/streams/living%20room%2F2`);
  });

  it('sends PUT with its body', async () => {
    const { api, sent } = clientAnswering(() => Response.json({ id: 'sofa' }));
    await api.put('/layouts/{id}', { path: { id: 'sofa' }, body: { name: 'Sofa' } });
    expect(sent().url).toBe(`${ADDRESS}/api/v1/layouts/sofa`);
    expect(sent().init).toMatchObject({ method: 'PUT', body: '{"name":"Sofa"}' });
  });

  it('refuses unknown paths and missing bodies at compile time', () => {
    const { api } = clientAnswering(() => new Response(null));
    // Never called: `tsc` checks the @ts-expect-error lines.
    const wrong = () => {
      // @ts-expect-error no such path
      void api.get('/nope');
      // @ts-expect-error play is a POST
      void api.get('/transport/play');
      // @ts-expect-error the body is required
      void api.post('/transport/load-file');
      // @ts-expect-error events are a WebSocket, not a call
      void api.get('/events');
    };
    expect(wrong).toBeTypeOf('function');
  });

  it("passes on the daemon's own message", async () => {
    const { api, onUnauthorized } = clientAnswering(() =>
      Response.json({ error: 'no file loaded' }, { status: 409 }),
    );
    const error = await failure(api.post('/transport/play'));
    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ kind: 'http', status: 409, message: 'no file loaded' });
    expect(onUnauthorized).not.toHaveBeenCalled();
  });

  it.each([
    ['plain text', 'missing field `position`', 'missing field `position`'],
    ['no body', '', 'The daemon refused this (HTTP 422)'],
    ['an HTML page', '<html>nope</html>', 'The daemon refused this (HTTP 422)'],
  ])('explains an error with %s', async (_, body, message) => {
    const { api } = clientAnswering(() => new Response(body, { status: 422 }));
    expect(await failure(api.get('/status'))).toMatchObject({ kind: 'http', message });
  });

  it('reports a refused token to its owner', async () => {
    const { api, onUnauthorized } = clientAnswering(
      () => Response.json({ error: 'the API token is wrong' }, { status: 401 }),
      'old',
    );
    const error = await failure(api.get('/status'));
    expect(error).toMatchObject({ kind: 'unauthorized', message: 'the API token is wrong' });
    expect(onUnauthorized).toHaveBeenCalledExactlyOnceWith(error);
  });

  it("doesn't send a token that can't be one", async () => {
    const { api, fetch } = clientAnswering(() => new Response(null), 'two words');
    expect(await failure(api.get('/status'))).toMatchObject({ kind: 'unauthorized' });
    expect(fetch).not.toHaveBeenCalled();
  });

  it('says when nothing answers', async () => {
    const { api } = clientAnswering(() => Promise.reject(new TypeError('Failed to fetch')));
    expect(await failure(api.get('/status'))).toMatchObject({
      kind: 'unreachable',
      status: 0,
      message: "Can't reach the daemon at 127.0.0.1:8080",
    });
  });

  it.each([
    ['a web page', () => new Response('<html>', { headers: { 'content-type': 'text/html' } })],
    [
      'cut-off JSON',
      () => new Response('{"a":', { headers: { 'content-type': 'application/json' } }),
    ],
  ])('says when %s answers instead of a daemon', async (_, answer) => {
    const { api } = clientAnswering(answer);
    expect(await failure(api.get('/status'))).toMatchObject({ kind: 'not-a-daemon' });
  });

  describe('that never answers', () => {
    beforeEach(() => {
      vi.useFakeTimers();
    });
    afterEach(() => {
      vi.useRealTimers();
    });

    const hanging = new ApiClient({
      address: ADDRESS,
      fetch: (_, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener('abort', () => {
            reject(init.signal?.reason as Error);
          });
        }),
    });

    it('gives up after the timeout', async () => {
      const error = failure(hanging.get('/status', { timeoutMs: 500 }));
      await vi.advanceTimersByTimeAsync(500);
      expect(await error).toMatchObject({ kind: 'timeout' });
      expect(vi.getTimerCount()).toBe(0);
    });

    it("rejects with the caller's reason when cancelled", async () => {
      const abort = new AbortController();
      const error = failure(hanging.get('/status', { signal: abort.signal }));
      abort.abort(new Error('left the page'));
      expect(await error).toEqual(new Error('left the page'));
      expect(vi.getTimerCount()).toBe(0);
    });
  });
});
