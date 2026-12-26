/**
 * Internet radio stations, kept on this device: the daemon plays any address but has no list of
 * them. A station's name and format are learnt from the station itself, the first time it plays.
 */
export interface Station {
  url: string;
  name?: string;
  codec?: string;
  channels?: number;
}

export const STATIONS_STORAGE_KEY = 'audio-ninja.stations';

export function loadStations(storage: Pick<Storage, 'getItem'> | undefined): Station[] {
  let stored: unknown;
  try {
    stored = JSON.parse(storage?.getItem(STATIONS_STORAGE_KEY) ?? '[]');
  } catch {
    // Blocked storage or a damaged entry.
  }
  return (Array.isArray(stored) ? stored : []).flatMap((entry) => readEntry(entry) ?? []);
}

export function saveStations(
  storage: Pick<Storage, 'setItem'> | undefined,
  stations: readonly Station[],
): void {
  try {
    storage?.setItem(STATIONS_STORAGE_KEY, JSON.stringify(stations));
  } catch {
    // Kept until the app closes, like the theme choice.
  }
}

/** The address someone pasted, or what is wrong with it. */
export function readStationUrl(typed: string): { url: string } | { problem: string } {
  const text = typed.trim();
  if (!text) return { problem: 'Paste the address of a stream first.' };
  const address = /^[a-z][a-z\d+.-]*:\/\//i.test(text) ? text : `http://${text}`;
  const url = /\s/.test(address) || !URL.canParse(address) ? null : new URL(address);
  if (!url || !isWeb(url)) {
    return {
      problem: 'That isn’t an address. It should look like https://radio.example/stream.mp3',
    };
  }
  // An `.m3u8` is another kind of stream (HLS), which the daemon can't play either.
  if (/\.(m3u8?|pls|xspf)$/i.test(url.pathname)) {
    return {
      problem:
        'That is a playlist file. Open it in a text editor and paste the address inside it here.',
    };
  }
  return { url: url.href };
}

export function addStation(stations: readonly Station[], url: string): Station[] {
  return stations.some((s) => s.url === url) ? [...stations] : [...stations, { url }];
}

/** Keep what a station said about itself while it plays. The same list when that is nothing new. */
export function learnStation(
  stations: Station[],
  heard: { url: string; station: string | null; codec: string },
  channels: number,
): Station[] {
  const known = stations.find((s) => s.url === heard.url);
  if (!known) return stations;
  const now: Station = {
    ...known,
    ...(heard.station ? { name: heard.station } : {}),
    ...(heard.codec ? { codec: heard.codec } : {}),
    ...(channels > 0 ? { channels } : {}),
  };
  const same =
    now.name === known.name && now.codec === known.codec && now.channels === known.channels;
  return same ? stations : stations.map((s) => (s === known ? now : s));
}

const CHANNELS: Record<number, string> = { 1: 'mono', 2: 'stereo' };

export function describeStation({ url, name, codec, channels }: Station): {
  title: string;
  detail: string;
} {
  const known = [
    codec?.toUpperCase(),
    channels ? (CHANNELS[channels] ?? `${channels} channels`) : undefined,
  ].filter(Boolean);
  return {
    title: name ?? withoutScheme(new URL(url)),
    detail: known.length > 0 ? known.join(' · ') : 'Not played yet',
  };
}

/** Several stations often share a host. */
const withoutScheme = ({ host, pathname }: URL) => (host + pathname).replace(/\/$/, '');

const isWeb = ({ protocol }: URL) => protocol === 'http:' || protocol === 'https:';

function readEntry(entry: unknown): Station | null {
  if (!entry || typeof entry !== 'object' || !('url' in entry)) return null;
  const { url, name, codec, channels } = entry as Record<string, unknown>;
  if (typeof url !== 'string' || !URL.canParse(url) || !isWeb(new URL(url))) return null;
  return {
    url,
    ...(typeof name === 'string' ? { name } : {}),
    ...(typeof codec === 'string' ? { codec } : {}),
    ...(typeof channels === 'number' ? { channels } : {}),
  };
}
