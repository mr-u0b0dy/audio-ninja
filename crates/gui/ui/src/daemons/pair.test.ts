import { expect, it } from 'vitest';

import { ApiError } from '../api';
import { explainPairing } from './pair';

const daemon = { address: 'http://192.168.1.20:8080', token: null };
const silent = new ApiError('unreachable', "Can't reach the daemon");

it('a page in a browser can only control the daemon it came from', () => {
  expect(explainPairing(silent, daemon, true)).toEqual({
    field: 'address',
    message:
      "Can't connect to 192.168.1.20 from this page. Open http://192.168.1.20:8080 in the browser instead.",
  });
  expect(explainPairing(silent, daemon, false).message).toMatch(/^Nothing answered at/);
});
