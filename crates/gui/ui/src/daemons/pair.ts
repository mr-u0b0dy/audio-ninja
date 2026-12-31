/** What the pairing screen says for each way a try can fail. */
import { ApiError, inBrowser } from '../api';
import type { DaemonConnection } from '../api';
import { phoneApp } from '../phone';
import { hostOf } from './known';
import type { PairingCode } from './pairingCode';

export interface PairProblem {
  field: 'address' | 'code';
  message: string;
}

export const BAD_ADDRESS: PairProblem = {
  field: 'address',
  message: "That isn't an address. Type something like 192.168.1.20 or studio.local.",
};

/** Why this phone can't reach any computer, whichever one it is. */
export function phoneTrouble(): string | null {
  switch (phoneApp()?.network()) {
    case 'offline':
      return "This phone isn't on Wi-Fi. Connect it to the same Wi-Fi as the computer.";
    case 'blocked':
      return 'Android keeps Audio Ninja off your home network. Allow it in Android’s settings, under Nearby devices.';
    default:
      return null;
  }
}

export interface PairingTry {
  address: string;
  token: string | null;
  /** The code worked before, or came with the QR code: nobody mistyped it. */
  notTyped?: boolean;
}

export function explainPairing(
  error: unknown,
  { address, token, notTyped }: PairingTry,
  browser = inBrowser(),
): PairProblem {
  const host = hostOf(address);
  if (!(error instanceof ApiError)) return { field: 'address', message: 'Something went wrong.' };
  switch (error.kind) {
    case 'unauthorized':
      if (!token) return { field: 'code', message: `${host} needs its code.` };
      return {
        field: 'code',
        message: notTyped
          ? `The code of ${host} has changed. Get the new one in Settings on that computer.`
          : `${host} didn't accept that code. Check it on the computer running Audio Ninja.`,
      };
    case 'unreachable':
    case 'timeout':
      return { field: 'address', message: unreachable(host, address, browser) };
    default:
      return { field: 'address', message: `${error.message}.` };
  }
}

function unreachable(host: string, address: string, browser: boolean): string {
  // A daemon refuses pages it didn't serve, and a browser doesn't say that it did.
  if (browser) {
    return `Can't connect to ${host} from this page. Open ${address} in the browser instead.`;
  }
  const daemon = 'that the daemon is running, and that it allows control from other devices';
  if (!phoneApp()) return `Nothing answered at ${host}. Check the address, ${daemon}.`;
  return (
    phoneTrouble() ??
    `Nothing answered at ${host}. Check that the phone is on the same Wi-Fi as that computer, ${daemon}.`
  );
}

/**
 * Tries all addresses of a scanned code at once: a computer with a cable and Wi-Fi has two, and
 * the phone may reach only one. Throws `PairingFailed` when none works.
 */
export async function connectAnywhere(
  check: (daemon: DaemonConnection, signal: AbortSignal) => Promise<void>,
  { addresses, token }: PairingCode,
  signal: AbortSignal,
): Promise<DaemonConnection> {
  const others = new AbortController();
  const stop = () => {
    others.abort();
  };
  signal.addEventListener('abort', stop);
  const failed: PairingFailed[] = [];
  try {
    return await Promise.any(
      addresses.map(async (address) => {
        const daemon = { address, token };
        try {
          await check(daemon, others.signal);
        } catch (error) {
          failed.push(new PairingFailed(daemon, error));
          throw error;
        }
        return daemon;
      }),
    );
  } catch (error) {
    // One that answered says more than those that didn't.
    const telling = failed.find(({ cause }) => cause instanceof ApiError && cause.status > 0);
    throw telling ?? failed.find((f) => f.daemon.address === addresses[0]) ?? error;
  } finally {
    signal.removeEventListener('abort', stop);
    stop();
  }
}

export class PairingFailed extends Error {
  readonly daemon: DaemonConnection;
  constructor(daemon: DaemonConnection, cause: unknown) {
    super('no address of the code works', { cause });
    this.daemon = daemon;
  }
}
