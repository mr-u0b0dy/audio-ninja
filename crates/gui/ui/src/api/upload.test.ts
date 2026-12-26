import { beforeEach, expect, it, vi } from 'vitest';

import { ApiError } from './client';
import { uploadFile } from './upload';

const file = new File(['sound'], 'Low Water & co.flac');
const connection = { address: 'http://10.0.0.2:8080', token: 'abc' };

/** One request, answered by the test. */
class FakeXhr extends EventTarget {
  static last: FakeXhr;
  readonly upload = new EventTarget();
  readonly headers: Record<string, string> = {};
  method = '';
  url = '';
  body: unknown;
  status = 0;
  responseText = '';
  aborted = false;
  constructor() {
    super();
    FakeXhr.last = this;
  }
  open(method: string, url: string) {
    this.method = method;
    this.url = url;
  }
  setRequestHeader(name: string, value: string) {
    this.headers[name] = value;
  }
  send(body: unknown) {
    this.body = body;
  }
  abort() {
    this.aborted = true;
    this.dispatchEvent(new Event('abort'));
  }
  answer(status: number, body: unknown) {
    this.status = status;
    this.responseText = typeof body === 'string' ? body : JSON.stringify(body);
    this.dispatchEvent(new Event('load'));
  }
}

beforeEach(() => {
  vi.stubGlobal('XMLHttpRequest', FakeXhr);
  return () => {
    vi.unstubAllGlobals();
  };
});

it('sends the file itself, with the code, and says how far it is', async () => {
  const progress = vi.fn();
  const sent = uploadFile(connection, file, { onProgress: progress });
  const xhr = FakeXhr.last;
  expect([xhr.method, xhr.url]).toEqual([
    'POST',
    'http://10.0.0.2:8080/api/v1/library/upload?name=Low+Water+%26+co.flac',
  ]);
  expect(xhr.headers).toEqual({
    'Content-Type': 'application/octet-stream',
    Authorization: 'Bearer abc',
  });
  expect(xhr.body).toBe(file);
  xhr.upload.dispatchEvent(
    new ProgressEvent('progress', { lengthComputable: true, loaded: 2, total: 5 }),
  );
  expect(progress).toHaveBeenCalledWith(0.4);
  xhr.answer(201, { track: { path: 'uploads/Low Water & co.flac' } });
  await expect(sent).resolves.toEqual({ path: 'uploads/Low Water & co.flac' });
});

it('passes on why the daemon refused it', async () => {
  const sent = uploadFile(connection, file);
  FakeXhr.last.answer(415, { error: 'it does not open as audio' });
  await expect(sent).rejects.toMatchObject({ kind: 'http', message: 'it does not open as audio' });

  const other = uploadFile({ ...connection, token: null }, file);
  expect(FakeXhr.last.headers).not.toHaveProperty('Authorization');
  FakeXhr.last.answer(200, '<html>');
  await expect(other).rejects.toMatchObject({ kind: 'not-a-daemon' });
});

it('fails when the connection breaks, and stops when asked to', async () => {
  const sent = uploadFile(connection, file);
  FakeXhr.last.dispatchEvent(new Event('error'));
  await expect(sent).rejects.toBeInstanceOf(ApiError);
  await expect(sent).rejects.toMatchObject({ kind: 'unreachable' });

  const stop = new AbortController();
  const stopped = uploadFile(connection, file, { signal: stop.signal });
  stop.abort(new Error('changed my mind'));
  await expect(stopped).rejects.toThrow('changed my mind');
  expect(FakeXhr.last.aborted).toBe(true);
});
