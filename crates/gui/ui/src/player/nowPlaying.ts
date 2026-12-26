/** What is playing, in words. Kept apart from the components so that it is easy to test. */
import type { Schemas } from '../api';

export interface NowPlaying {
  title: string;
  /** Where it comes from, or what a stream is doing. */
  detail: string;
  artist?: string;
  /** Which cover the daemon has for it. */
  artwork?: string;
}

/** Null when nothing is loaded. The daemon knows names and covers best, when it says (`playing`). */
export function describeNowPlaying(
  transport: Schemas['PlaybackStatus'] | undefined,
  queue: Schemas['QueueView'] | undefined,
  receivers?: Schemas['ReceiversView'],
  playing?: Schemas['NowPlaying'],
): NowPlaying | null {
  const now = describeSource(transport, queue, receivers);
  if (!now || !playing?.title) return now;
  const { title, artist, artwork } = playing;
  return {
    title,
    detail: now.detail,
    ...(artist ? { artist } : {}),
    ...(artwork ? { artwork: artwork.id } : {}),
  };
}

function describeSource(
  transport: Schemas['PlaybackStatus'] | undefined,
  queue: Schemas['QueueView'] | undefined,
  receivers?: Schemas['ReceiversView'],
): NowPlaying | null {
  if (!transport) return null;
  const { live, stream, file } = transport;
  if (receivers?.active && (live ?? stream)) {
    const { receiver, sender, track } = receivers.active;
    const through = receivers.receivers.find((r) => r.id === receiver)?.label ?? receiver;
    const trouble = stream?.state === 'failed' || stream?.state === 'buffering';
    return {
      title: track.title ?? stream?.title ?? 'Unknown title',
      detail:
        (trouble && streamState(stream)) || `${through}, from ${sender.name ?? sender.address}`,
      ...(track.artist ? { artist: track.artist } : {}),
    };
  }
  if (live) return { title: live.device, detail: 'Live input' };
  if (stream) {
    const station = stream.station ?? hostOf(stream.url);
    return {
      title: stream.title ?? station,
      detail: streamState(stream) ?? (stream.title ? station : 'Internet radio'),
    };
  }
  if (file === null) return null;
  const named = nameOfFile(file);
  const queued = queue?.items.find((item) => item.id === queue.current && isTheFile(item, file));
  return { ...named, title: queued?.title ?? named.title };
}

/** Whether a queue item is the file the daemon has loaded. */
export function isTheFile(item: Schemas['QueueItem'], file: string): boolean {
  if (item.file === file) return true;
  // A library path ends in the file's name; where the folder is, only the daemon knows.
  return Boolean(item.library && nameOfFile(item.library).title === nameOfFile(file).title);
}

export function nameOfFile(path: string): NowPlaying {
  // The daemon may run on another system than this one: both kinds of separator count.
  const name = path.split(/[\\/]/).pop() || path;
  const [, base, extension] = /^(.+)\.([^.]+)$/.exec(name) ?? [];
  return { title: base ?? name, detail: extension ? `${extension.toUpperCase()} file` : 'File' };
}

function streamState(stream: Schemas['NetStreamStatus']): string | null {
  switch (stream.state) {
    case 'connecting':
      return 'Connecting to the station';
    case 'buffering':
      return 'Buffering';
    case 'reconnecting':
      return 'Lost the station. Trying again';
    case 'ended':
      return 'The station stopped sending';
    case 'failed':
      return stream.last_error ? `Stopped: ${stream.last_error}` : 'The station failed';
    case 'playing':
      return null;
  }
}

function hostOf(url: string): string {
  return URL.canParse(url) ? new URL(url).hostname : url;
}

/** `1:32`, `1:02:03`. */
export function formatTime(seconds: number): string {
  const whole = Math.max(0, Math.floor(seconds));
  const s = String(whole % 60).padStart(2, '0');
  const minutes = Math.floor(whole / 60);
  if (minutes < 60) return `${minutes}:${s}`;
  return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, '0')}:${s}`;
}

/** The daemon's lowest volume, which is silent. */
export const SILENT_DB = -80;
/** The slider's lowest step. Nobody needs to aim between this and silence. */
export const SLIDER_MIN_DB = -60;

/** The slider's lowest step means silent. */
export function sliderToDb(value: number): number {
  return value <= SLIDER_MIN_DB ? SILENT_DB : value;
}

export function formatVolume(db: number): string {
  if (db <= SILENT_DB) return 'Silent';
  const rounded = Math.round(db);
  return `${rounded < 0 ? '−' : ''}${Math.abs(rounded)} dB`;
}
