import { encodeQR } from 'qr';
import { decodeQR } from 'qr/decode.js';
import { expect, it } from 'vitest';

import { readPairingCode, writePairingCode } from './pairingCode';

const PAIRING = {
  addresses: ['http://192.168.100.200:8080', 'http://10.10.10.10:8080', 'http://172.16.200.1:8080'],
  token: '3f9c2a7e5b1d4c8fa06e92d17b3c5a4e8d2f1b6c9a0e7d3f5b8c1a4e6d9f2b7c',
};

it('comes out of the QR code as it went in', () => {
  const PIXELS = 4;
  const rows = encodeQR(writePairingCode(PAIRING), 'raw', { ecc: 'medium', border: 4 });
  const size = rows.length * PIXELS;
  const data = new Uint8ClampedArray(size * size * 4).fill(255);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const dark = rows[Math.floor(y / PIXELS)]?.[Math.floor(x / PIXELS)];
      if (dark) data.fill(0, (y * size + x) * 4, (y * size + x) * 4 + 3);
    }
  }
  expect(readPairingCode(decodeQR({ width: size, height: size, data }))).toEqual(PAIRING);
  // Larger is hard to scan from a screen.
  expect(rows.length).toBeLessThanOrEqual(61);
});

it('keeps every kind of address and code', () => {
  for (const pairing of [
    { addresses: ['http://192.168.1.20'], token: 'a+b&c=d/é' },
    { addresses: ['http://[fd00::20]:9000', 'https://music.example.com'], token: null },
  ]) {
    expect(readPairingCode(writePairingCode(pairing))).toEqual(pairing);
  }
});

it('takes nothing else for its code', () => {
  for (const text of [
    '',
    'https://example.com/?at=192.168.1.20&code=x',
    'WIFI:T:WPA;S:home;P:secret;;',
    'audio-ninja://pair?code=x',
    'audio-ninja://pair?at=not an address&code=x',
  ]) {
    expect(readPairingCode(text)).toBeNull();
  }
  const many = Array.from({ length: 99 }, (_, n) => `at=192.168.1.${n}`).join('&');
  expect(readPairingCode(`audio-ninja://pair?${many}`)?.addresses).toHaveLength(4);
});
