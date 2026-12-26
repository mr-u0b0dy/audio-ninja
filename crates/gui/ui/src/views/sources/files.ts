/** Files, tracks and inputs in words, and the checks before a file is sent. */
import type { Schemas } from '../../api';
import { formatTime } from '../../player/nowPlaying';

export type Uploads = Schemas['LibrarySettings']['uploads'];

/** Why the daemon would refuse this file, or null. */
export function checkFile(
  { name, size }: Pick<File, 'name' | 'size'>,
  { max_file_mb: limit, extensions }: Pick<Uploads, 'max_file_mb' | 'extensions'>,
): string | null {
  if (!isAudioFile(name, extensions)) return 'It isn’t a file type Audio Ninja plays';
  if (size === 0) return 'It is empty';
  if (size > limit * 1024 * 1024) {
    return `It is larger than ${limit} MB, the most this daemon takes`;
  }
  return null;
}

/** Why no file can be sent at all, or null. */
export function whyNoUploads({ enabled, available, error }: Uploads): string | null {
  if (!enabled) return 'This daemon takes no files.';
  if (!available) return `This daemon can’t take files${error ? `: ${error}` : '.'}`;
  return null;
}

/** The daemon may run on another system than this one: both kinds of separator count. */
export const nameOfPath = (path: string): string => path.split(/[\\/]/).pop() || path;

/** By its extension, as the daemon does. */
export function isAudioFile(path: string, extensions: readonly string[]): boolean {
  const extension = extensionOf(nameOfPath(path));
  return extension !== null && extensions.includes(extension.toLowerCase());
}

const extensionOf = (name: string) => /.\.([^.]+)$/.exec(name)?.[1] ?? null;

/** "The Lowlands · FLAC 5.1 · 4:05", as far as it is known. */
export function describeTrack(track: Schemas['LibraryTrack']): string {
  const { status, artist, codec, name, layout, duration_secs: seconds } = track;
  if (status === 'unreadable') return 'Can’t be opened as audio';
  const format = [(codec ?? extensionOf(name) ?? '').toUpperCase(), layout].filter(Boolean);
  const length = seconds === null ? null : formatTime(seconds);
  return [artist, format.join(' '), length].filter(Boolean).join(' · ');
}

/**
 * The inputs a daemon can play, by the names `load-input` takes. `id` is "name (type)"; `name` is
 * cut at the first bracket. The "loopback" entry stands for capturing everything the computer
 * plays, which no build can do yet (roadmap D1).
 */
export function captureDevices(devices: readonly Schemas['InputDeviceInfo'][]): string[] {
  return devices
    .filter((d) => d.available && !d.id.endsWith('(loopback)'))
    .map((d) => d.id.replace(/ \([^()]*\)$/, ''));
}
