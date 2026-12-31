/**
 * What the QR code in Settings holds: `audio-ninja://pair?at=192.168.1.20:8080&code=…`, with an
 * `at` for each address the computer has. It is as secret as the code in it.
 */
import { parseAddress } from '../api/connection';

export interface PairingCode {
  /** Where the daemon may be reached, the likeliest first. */
  addresses: readonly string[];
  token: string | null;
}

const START = 'audio-ninja://pair?';
/** Whoever made the code, the phone doesn't try a whole network. */
const MAX_ADDRESSES = 4;

export function writePairingCode({ addresses, token }: PairingCode): string {
  const parts = addresses.slice(0, MAX_ADDRESSES).map((address) => `at=${short(address)}`);
  if (token) parts.push(`code=${encodeURIComponent(token)}`);
  return START + parts.join('&');
}

/** Null for anything else that a camera can find. */
export function readPairingCode(text: string): PairingCode | null {
  if (!text.startsWith(START)) return null;
  const parts = new URLSearchParams(text.slice(START.length));
  const addresses = parts
    .getAll('at')
    .slice(0, MAX_ADDRESSES)
    .map(parseAddress)
    .filter((address) => address !== null);
  return addresses.length > 0 ? { addresses, token: parts.get('code') || null } : null;
}

/** Fewer characters make a code that is easier to scan. */
function short(address: string): string {
  const { protocol, host, port } = new URL(address);
  if (protocol !== 'http:') return address;
  return port ? host : `${host}:80`;
}
