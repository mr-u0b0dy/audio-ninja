/** The daemons this device has connected to, with their codes, kept on the device. */
import { DEFAULT_PORT, homeDaemon, readAddress } from '../api/connection';
import type { DaemonConnection } from '../api';

export const KNOWN_STORAGE_KEY = 'audio-ninja.daemons';

/**
 * This computer first (in a browser, the daemon that served the page; on a phone nothing), then
 * the others in the order they were added.
 */
export function loadKnown(
  storage: Pick<Storage, 'getItem'> | undefined,
  current: DaemonConnection | null,
  home = homeDaemon(),
): DaemonConnection[] {
  let stored: unknown;
  try {
    stored = JSON.parse(storage?.getItem(KNOWN_STORAGE_KEY) ?? '[]');
  } catch {
    // Blocked storage or a damaged entry: the current daemon is still known.
  }
  const known = home ? [home] : [];
  for (const entry of Array.isArray(stored) ? stored : []) {
    const daemon = readEntry(entry);
    if (daemon) put(known, daemon);
  }
  // Its code is the one in use, whatever the list says.
  if (current) put(known, current);
  return known;
}

export function saveKnown(
  storage: Pick<Storage, 'setItem'> | undefined,
  known: readonly DaemonConnection[],
): void {
  try {
    storage?.setItem(KNOWN_STORAGE_KEY, JSON.stringify(known));
  } catch {
    // Kept until the app closes, like the theme choice.
  }
}

/** Add `daemon`, or give the one at its address the new code. */
export function remember(
  known: readonly DaemonConnection[],
  daemon: DaemonConnection,
): DaemonConnection[] {
  const next = [...known];
  put(next, daemon);
  return next;
}

export function forget(known: readonly DaemonConnection[], address: string): DaemonConnection[] {
  return known.filter((d) => d.address !== address);
}

function put(known: DaemonConnection[], daemon: DaemonConnection): void {
  const at = known.findIndex((d) => d.address === daemon.address);
  if (at < 0) known.push(daemon);
  else known[at] = daemon;
}

function readEntry(entry: unknown): DaemonConnection | null {
  if (!entry || typeof entry !== 'object' || !('address' in entry)) return null;
  const address = readAddress(entry.address);
  if (!address) return null;
  return {
    address,
    token: 'token' in entry && typeof entry.token === 'string' ? entry.token : null,
  };
}

export const isThisComputer = (address: string): boolean =>
  ['127.0.0.1', 'localhost', '[::1]'].includes(new URL(address).hostname);

/** The host as someone would type it: the usual port and `http://` say nothing. */
export function hostOf(address: string): string {
  const url = new URL(address);
  if (url.protocol === 'https:') return address;
  if (url.port === String(DEFAULT_PORT)) return url.hostname;
  // URL leaves out port 80, and without a port it would read as 8080.
  return url.port ? url.host : `${url.hostname}:80`;
}

/** The daemon has no name of its own yet, so it goes by where it is. */
export function daemonName(address: string): string {
  if (!isThisComputer(address)) return hostOf(address);
  const { port } = new URL(address);
  return port === String(DEFAULT_PORT) ? 'This computer' : `This computer, port ${port || '80'}`;
}
