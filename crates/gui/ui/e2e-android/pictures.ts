/** What the emulated phone's camera and network get to see. */
import { crc32, deflateSync } from 'node:zlib';

import { encodeQR } from 'qr';

const PIXELS = 12;

/** A QR code as a PNG file. */
export function qrPicture(text: string): Buffer {
  const rows = encodeQR(text, 'raw', { ecc: 'medium', border: 4 });
  const size = rows.length * PIXELS;
  const lines = rows.flatMap((row) => {
    const line = Buffer.from([0, ...row.flatMap((on) => Array<number>(PIXELS).fill(on ? 0 : 255))]);
    return Array<Buffer>(PIXELS).fill(line);
  });
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  // 8 bits of grey.
  header[8] = 8;
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.concat(lines))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

export function chunk(type: string, data: Buffer): Buffer {
  const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
  return Buffer.concat([uint(data.length, 4), body, uint(crc32(body), 4)]);
}

export function uint(value: number, bytes: number): Buffer {
  const buffer = Buffer.alloc(bytes);
  buffer.writeUIntBE(value, 0, bytes);
  return buffer;
}

/** The mDNS packet of a daemon on the computer `name`, as crates/daemon/src/pairing.rs sends it. */
export function announcement(name: string, address: string): Buffer {
  const { hostname, port } = new URL(address);
  const service = ['_audio-ninja', '_tcp', 'local'];
  const host = [`audio-ninja-${name}`, 'local'];
  const text = 'version=0.0.0';
  const record = (of: string[], type: number, data: Buffer) =>
    Buffer.concat([
      labels(of),
      uint(type, 2),
      uint(1, 2),
      uint(120, 4),
      uint(data.length, 2),
      data,
    ]);
  return Buffer.concat([
    // An answer (0x8400) with four records.
    ...[0, 0x8400, 0, 4, 0, 0].map((n) => uint(n, 2)),
    record(service, 12, labels([name, ...service])),
    record(
      [name, ...service],
      33,
      Buffer.concat([uint(0, 4), uint(Number(port), 2), labels(host)]),
    ),
    record([name, ...service], 16, Buffer.concat([uint(text.length, 1), Buffer.from(text)])),
    record(host, 1, Buffer.from(hostname.split('.').map(Number))),
  ]);
}

const labels = (parts: string[]) =>
  Buffer.concat([
    ...parts.flatMap((part) => [uint(part.length, 1), Buffer.from(part)]),
    Buffer.from([0]),
  ]);
