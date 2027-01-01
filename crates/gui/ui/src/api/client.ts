/**
 * The daemon's HTTP API, typed from `crates/daemon/openapi.yaml`: paths, bodies and
 * answers come from `schema.d.ts` (`npm run api:types`), so a call the daemon doesn't
 * have fails to compile.
 */
import type { components, paths } from './schema';

export type Schemas = components['schemas'];

/** Everything the API serves is under this path, except the audio in `/stream/`. */
export const API_PREFIX = '/api/v1';

/** `load-url` waits up to 15 s for a station's first audio; the rest answer at once. */
const DEFAULT_TIMEOUT_MS = 20_000;

export const BAD_TOKEN = "That code has characters a daemon's code can't have";

export type ApiErrorKind =
  /** No answer: daemon off, wrong address, other network, or a refused web origin. */
  | 'unreachable'
  | 'timeout'
  /** The daemon wants its token, or this one is wrong. */
  | 'unauthorized'
  /** The daemon refused the request; `message` says why. */
  | 'http'
  /** Something answered, but not an Audio Ninja daemon. */
  | 'not-a-daemon';

export class ApiError extends Error {
  readonly kind: ApiErrorKind;
  /** The HTTP status, or 0 when nothing answered. */
  readonly status: number;

  constructor(kind: ApiErrorKind, message: string, status = 0, options?: ErrorOptions) {
    super(message, options);
    this.name = 'ApiError';
    this.kind = kind;
    this.status = status;
  }
}

type Method = 'get' | 'post' | 'put' | 'delete';
/** Not JSON calls: the events WebSocket (events.ts) and the raw audio stream. */
type NotCalls = '/events' | '/stream/{file}';

/** The paths that have method `M`. */
export type PathsWith<M extends Method> = {
  [P in keyof paths]: paths[P] extends Record<M, object> ? P : never;
}[Exclude<keyof paths, NotCalls>];

type Operation<P extends keyof paths, M extends Method> =
  paths[P] extends Record<M, infer O> ? O : never;
type Json<T> = T extends { content: { 'application/json': infer J } } ? J : undefined;
type Success<R> = { [S in keyof R]: S extends 200 | 201 | 202 | 204 ? Json<R[S]> : never }[keyof R];
/** What a call answers; `undefined` when the daemon sends no body. */
export type Answer<P extends keyof paths, M extends Method> =
  Operation<P, M> extends { responses: infer R } ? Success<R> : never;

type BodyOption<O> = O extends { requestBody: { content: { 'application/json': infer B } } }
  ? { body: B }
  : O extends { requestBody?: { content: { 'application/json': infer B } } }
    ? { body?: B }
    : O extends { requestBody: { content: { 'application/octet-stream': unknown } } }
      ? { body: Blob }
      : object;
type PathOption<O> = O extends { parameters: { path: infer P } } ? { path: P } : object;
type QueryOption<O> = O extends { parameters: { query: infer Q } }
  ? { query: Q }
  : O extends { parameters: { query?: infer Q } }
    ? [NonNullable<Q>] extends [never]
      ? object
      : { query?: Q }
    : object;

export interface CallOptions {
  signal?: AbortSignal;
  timeoutMs?: number;
}
type OptionsFor<O> = BodyOption<O> & PathOption<O> & QueryOption<O> & CallOptions;
/** The options argument may be left out when nothing in it is required. */
type Args<O> = object extends OptionsFor<O> ? [options?: OptionsFor<O>] : [options: OptionsFor<O>];

/** `OptionsFor` once the types have done their work. */
interface RawOptions extends CallOptions {
  body?: unknown;
  path?: unknown;
  query?: unknown;
}

export interface ApiClientOptions {
  /** The daemon's origin, such as `http://127.0.0.1:8080` (see `parseAddress`). */
  address: string;
  token?: string | null;
  /** Called when the daemon refuses the token, whichever call found out. */
  onUnauthorized?: (error: ApiError) => void;
  /** For tests. */
  fetch?: typeof globalThis.fetch;
}

export class ApiClient {
  readonly address: string;
  private readonly token: string | null;
  private readonly onUnauthorized: ((error: ApiError) => void) | undefined;
  private readonly fetch: typeof globalThis.fetch;

  constructor({ address, token, onUnauthorized, fetch }: ApiClientOptions) {
    this.address = address;
    this.token = token || null;
    this.onUnauthorized = onUnauthorized;
    // Called unbound, `fetch` throws "Illegal invocation" in browsers.
    this.fetch = fetch ?? ((input, init) => globalThis.fetch(input, init));
  }

  get<P extends PathsWith<'get'>>(
    path: P,
    ...[options]: Args<Operation<P, 'get'>>
  ): Promise<Answer<P, 'get'>> {
    return this.call('GET', path, options);
  }

  /** For an answer that is a file and not JSON, such as `/calibration/export`. */
  getText<P extends PathsWith<'get'>>(
    path: P,
    ...[options]: Args<Operation<P, 'get'>>
  ): Promise<string> {
    return this.call('GET', path, options, (response) => response.text());
  }

  /** For an answer that is a picture. */
  getBlob<P extends PathsWith<'get'>>(
    path: P,
    ...[options]: Args<Operation<P, 'get'>>
  ): Promise<Blob> {
    return this.call('GET', path, options, (response) => response.blob());
  }

  post<P extends PathsWith<'post'>>(
    path: P,
    ...[options]: Args<Operation<P, 'post'>>
  ): Promise<Answer<P, 'post'>> {
    return this.call('POST', path, options);
  }

  put<P extends PathsWith<'put'>>(
    path: P,
    ...[options]: Args<Operation<P, 'put'>>
  ): Promise<Answer<P, 'put'>> {
    return this.call('PUT', path, options);
  }

  delete<P extends PathsWith<'delete'>>(
    path: P,
    ...[options]: Args<Operation<P, 'delete'>>
  ): Promise<Answer<P, 'delete'>> {
    return this.call('DELETE', path, options);
  }

  /**
   * Every failure is an `ApiError`, except that cancelling through `signal` rejects
   * with the signal's own reason, as `fetch` does.
   */
  private async call<T>(
    method: string,
    path: string,
    options: RawOptions = {},
    read: (response: Response) => Promise<unknown> = readAnswer,
  ): Promise<T> {
    const { body, signal, timeoutMs = DEFAULT_TIMEOUT_MS } = options;
    const abort = new AbortController();
    let timedOut = false;
    const cancel = () => {
      abort.abort(signal?.reason);
    };
    const timer = setTimeout(() => {
      timedOut = true;
      abort.abort();
    }, timeoutMs);
    signal?.addEventListener('abort', cancel);

    try {
      signal?.throwIfAborted();
      const file = body instanceof Blob;
      const type = file ? 'application/octet-stream' : 'application/json';
      const headers = this.headers(body === undefined ? null : type);
      const response = await this.fetch(this.url(path, options), {
        method,
        headers,
        signal: abort.signal,
        ...(body === undefined ? {} : { body: file ? body : JSON.stringify(body) }),
      });
      if (!response.ok) throw refusal(response.status, await response.text());
      return (await read(response)) as T;
    } catch (cause) {
      if (signal?.aborted) throw signal.reason;
      const error = this.explain(cause, timedOut);
      if (error.kind === 'unauthorized') this.onUnauthorized?.(error);
      throw error;
    } finally {
      clearTimeout(timer);
      signal?.removeEventListener('abort', cancel);
    }
  }

  private headers(type: string | null): Record<string, string> {
    const headers: Record<string, string> = {};
    if (type) headers['Content-Type'] = type;
    if (this.token) {
      // A header can't carry these, and fetch would report them as a network failure.
      if (!/^[\x21-\x7e]+$/.test(this.token)) {
        throw new ApiError('unauthorized', BAD_TOKEN);
      }
      headers['Authorization'] = `Bearer ${this.token}`;
    }
    return headers;
  }

  private url(path: string, options: RawOptions): string {
    const params = (options.path ?? {}) as Record<string, unknown>;
    const query = (options.query ?? {}) as Record<string, unknown>;
    const filled = path.replace(/\{(\w+)\}/g, (_, name: string) =>
      encodeURIComponent(String(params[name])),
    );
    const search = new URLSearchParams();
    for (const [name, value] of Object.entries(query)) {
      if (value !== undefined && value !== null) search.set(name, String(value));
    }
    const suffix = search.size > 0 ? `?${search.toString()}` : '';
    return `${this.address}${API_PREFIX}${filled}${suffix}`;
  }

  private explain(cause: unknown, timedOut: boolean): ApiError {
    if (cause instanceof ApiError) return cause;
    const host = this.address.replace(/^https?:\/\//, '');
    if (timedOut) {
      return new ApiError('timeout', `The daemon at ${host} took too long to answer`, 0, { cause });
    }
    return new ApiError('unreachable', `Can't reach the daemon at ${host}`, 0, { cause });
  }
}

/** The daemon answers errors as `{"error": "..."}`, a line of text, or nothing. */
export function refusal(status: number, text: string): ApiError {
  let message = text.trim();
  try {
    const parsed: unknown = JSON.parse(text);
    if (parsed && typeof parsed === 'object' && 'error' in parsed) message = String(parsed.error);
  } catch {
    // Not JSON: a web server's error page is no message for people.
    if (message.startsWith('<')) message = '';
  }
  if (status === 401) {
    return new ApiError('unauthorized', message || 'The daemon asks for its code', status);
  }
  return new ApiError('http', message || `The daemon refused this (HTTP ${status})`, status);
}

async function readAnswer(response: Response): Promise<unknown> {
  const text = await response.text();
  if (text === '') return undefined;
  if (response.headers.get('content-type')?.includes('json')) {
    try {
      return JSON.parse(text);
    } catch {
      // Falls through: cut off, or not from a daemon.
    }
  }
  throw new ApiError(
    'not-a-daemon',
    'Something else answered at this address, not an Audio Ninja daemon',
    response.status,
  );
}
