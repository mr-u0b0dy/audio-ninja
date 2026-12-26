/** What the pairing screen says for each way a try can fail. */
import { ApiError, inBrowser } from '../api';
import { hostOf } from './known';

export interface PairProblem {
  field: 'address' | 'code';
  message: string;
}

export const BAD_ADDRESS: PairProblem = {
  field: 'address',
  message: "That isn't an address. Type something like 192.168.1.20 or studio.local.",
};

export function explainPairing(
  error: unknown,
  { address, token }: { address: string; token: string | null },
  browser = inBrowser(),
): PairProblem {
  const host = hostOf(address);
  if (!(error instanceof ApiError)) return { field: 'address', message: 'Something went wrong.' };
  switch (error.kind) {
    case 'unauthorized':
      return {
        field: 'code',
        message: token
          ? `${host} didn't accept that code. Check it on the computer running Audio Ninja.`
          : `${host} needs its code.`,
      };
    case 'unreachable':
    case 'timeout':
      return {
        field: 'address',
        // A daemon refuses pages it didn't serve, and a browser doesn't say that it did.
        message: browser
          ? `Can't connect to ${host} from this page. Open ${address} in the browser instead.`
          : `Nothing answered at ${host}. Check the address, that the daemon is running, and that it allows control from other devices.`,
      };
    default:
      return { field: 'address', message: `${error.message}.` };
  }
}
