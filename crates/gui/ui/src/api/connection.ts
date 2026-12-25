/** Which daemon this client uses and the token for it, kept on this device. */

export interface DaemonConnection {
  /** The daemon's origin, such as `http://192.168.1.20:8080`. */
  address: string;
  /** The API token (`audio-ninja token show`); none is needed on the daemon's own computer. */
  token: string | null;
}

export const CONNECTION_STORAGE_KEY = 'audio-ninja.daemon';
export const DEFAULT_PORT = 8080;
export const LOCAL_DAEMON: DaemonConnection = {
  address: `http://127.0.0.1:${DEFAULT_PORT}`,
  token: null,
};

/**
 * The origin for what someone typed: `192.168.1.20`, `studio.local:9000`, `[fe80::1]` or a
 * whole URL. Plain names and `http://` get the daemon's port 8080 unless one is given;
 * `https://` (a reverse proxy) keeps 443. Null if it can't be an address.
 */
export function parseAddress(typed: string): string | null {
  const text = typed.trim();
  const hasScheme = /^[a-z][a-z\d+.-]*:\/\//i.test(text);
  const candidate = hasScheme ? text : `http://${text}`;
  if (/\s/.test(candidate) || !URL.canParse(candidate)) return null;
  const url = new URL(candidate);
  if ((url.protocol !== 'http:' && url.protocol !== 'https:') || url.username || url.password) {
    return null;
  }
  // URL drops a port that is the scheme's default, so look for a typed one here.
  const authority = candidate.replace(/^[^/]*\/\//, '').split(/[/?#]/, 1)[0] ?? '';
  const typedPort = /:(\d+)$/.exec(authority)?.[1];
  if (url.protocol === 'http:' && typedPort === undefined) url.port = String(DEFAULT_PORT);
  return url.origin;
}

export function loadConnection(storage: Pick<Storage, 'getItem'> | undefined): DaemonConnection {
  try {
    const stored: unknown = JSON.parse(storage?.getItem(CONNECTION_STORAGE_KEY) ?? 'null');
    if (stored && typeof stored === 'object' && 'address' in stored) {
      const address = typeof stored.address === 'string' ? parseAddress(stored.address) : null;
      const token = 'token' in stored && typeof stored.token === 'string' ? stored.token : null;
      if (address) return { address, token };
    }
  } catch {
    // Blocked storage or a damaged entry: start from this computer's daemon.
  }
  return LOCAL_DAEMON;
}

export function saveConnection(
  storage: Pick<Storage, 'setItem'> | undefined,
  { address, token }: DaemonConnection,
): void {
  try {
    storage?.setItem(CONNECTION_STORAGE_KEY, JSON.stringify({ address, token }));
  } catch {
    // Kept until the app closes, like the theme choice.
  }
}
