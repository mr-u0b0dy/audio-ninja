import { expect, it } from 'vitest';

import { ApiError } from '../api';
import { connectAnywhere, explainPairing } from './pair';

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

it('tells a wrong code from one that has changed', () => {
  const no = new ApiError('unauthorized', 'the API token is wrong', 401);
  const message = (more: object) => explainPairing(no, { ...daemon, ...more }, false).message;
  expect(message({})).toMatch(/needs its code/);
  expect(message({ token: 'x' })).toMatch(/didn't accept that code/);
  expect(message({ token: 'x', notTyped: true })).toMatch(/has changed/);
});

it('of several addresses, the one that answered says why it failed', async () => {
  const addresses = ['http://10.0.0.5:8080', 'http://192.168.1.20:8080', 'http://10.1.0.5:8080'];
  const check = ({ address }: { address: string }) =>
    Promise.reject(
      address.includes('192')
        ? new ApiError('unauthorized', 'the API token is wrong', 401)
        : silent,
    );
  const { signal } = new AbortController();
  await expect(connectAnywhere(check, { addresses, token: 'x' }, signal)).rejects.toMatchObject({
    daemon: { address: addresses[1] },
    cause: { kind: 'unauthorized' },
  });
  const nobody = () => Promise.reject(silent);
  await expect(connectAnywhere(nobody, { addresses, token: 'x' }, signal)).rejects.toMatchObject({
    daemon: { address: addresses[0] },
  });
});
