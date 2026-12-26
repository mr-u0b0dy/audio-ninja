/**
 * Sending a file to the daemon. Not `ApiClient`'s job: `fetch` can't say how much of a body has
 * gone, and a big file takes a while.
 */
import { API_PREFIX, ApiError, refusal } from './client';
import type { Schemas } from './client';
import type { DaemonConnection } from './connection';

export interface UploadOptions {
  /** How much has been sent, 0 to 1. */
  onProgress?: (part: number) => void;
  signal?: AbortSignal;
}

/**
 * Store `file` in the library's uploads folder. Failures are an `ApiError`; cancelling rejects
 * with the signal's own reason. A daemon that finds a file too large closes the connection, which
 * looks like a lost one: check the size first.
 */
export function uploadFile(
  { address, token }: DaemonConnection,
  file: File,
  { onProgress, signal }: UploadOptions = {},
): Promise<Schemas['LibraryTrack']> {
  return new Promise((resolve, reject) => {
    signal?.throwIfAborted();
    const xhr = new XMLHttpRequest();
    const cancel = () => {
      xhr.abort();
    };
    const finish = (settle: () => void) => {
      signal?.removeEventListener('abort', cancel);
      settle();
    };
    const fail = (error: unknown) => {
      finish(() => {
        reject(error as Error);
      });
    };

    xhr.upload.addEventListener('progress', (event) => {
      if (event.lengthComputable && event.total > 0) onProgress?.(event.loaded / event.total);
    });
    xhr.addEventListener('load', () => {
      if (xhr.status < 200 || xhr.status > 299) {
        fail(refusal(xhr.status, xhr.responseText));
        return;
      }
      const track = readTrack(xhr.responseText);
      if (track) {
        finish(() => {
          resolve(track);
        });
      } else {
        fail(new ApiError('not-a-daemon', "The answer didn't come from an Audio Ninja daemon"));
      }
    });
    xhr.addEventListener('error', () => {
      fail(new ApiError('unreachable', 'The connection to the daemon was lost'));
    });
    xhr.addEventListener('abort', () => {
      fail(signal?.reason);
    });
    signal?.addEventListener('abort', cancel);

    const query = new URLSearchParams({ name: file.name });
    xhr.open('POST', `${address}${API_PREFIX}/library/upload?${query.toString()}`);
    xhr.setRequestHeader('Content-Type', 'application/octet-stream');
    if (token) xhr.setRequestHeader('Authorization', `Bearer ${token}`);
    xhr.send(file);
  });
}

function readTrack(text: string): Schemas['LibraryTrack'] | null {
  try {
    const { track } = JSON.parse(text) as { track?: Schemas['LibraryTrack'] };
    return track ?? null;
  } catch {
    return null;
  }
}
