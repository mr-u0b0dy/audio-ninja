import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';

const config = JSON.parse(
  readFileSync(resolve(import.meta.dirname, '../../../tauri.conf.json'), 'utf8'),
) as { app: { security: Record<'csp' | 'devCsp', string> } };

/**
 * The daemon picker takes any address on the network, so requests may go to any host. Nothing else
 * may: no scripts, styles, frames, fonts or forms from outside the app.
 */
it('the desktop app may talk to any daemon, and load code only from itself', () => {
  expect(config.app.security.csp.split('; ')).toEqual([
    "default-src 'self'",
    "script-src 'self'",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob:",
    "connect-src 'self' ipc: http://ipc.localhost http: https: ws: wss:",
    "object-src 'none'",
    "base-uri 'self'",
    "frame-ancestors 'none'",
    "form-action 'none'",
  ]);
  const connect = /connect-src [^;]+/;
  expect(connect.exec(config.app.security.devCsp)?.[0]).toBe(
    connect.exec(config.app.security.csp)?.[0],
  );
});
