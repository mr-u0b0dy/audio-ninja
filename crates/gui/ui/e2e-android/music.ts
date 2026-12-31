/** A track with a cover: a FLAC file, which can have both and says silence in few words. */
import { deflateSync } from 'node:zlib';

import { chunk, uint } from './pictures';

const RATE = 48_000;
/** Samples in a block. */
const BLOCK = 4096;

export interface Tags {
  title: string;
  artist: string;
  /** The colour of the cover, `rrggbb`. */
  cover: string;
}

/** A minute of silence. */
export function track({ title, artist, cover }: Tags): Buffer {
  const picture = square(cover);
  const frames = Math.ceil((60 * RATE) / BLOCK);
  return Buffer.concat([
    Buffer.from('fLaC'),
    metadata(0, streamInfo(frames * BLOCK)),
    metadata(4, comments([`TITLE=${title}`, `ARTIST=${artist}`])),
    // 3 is the front cover; no description, size or colours.
    metadata(
      6,
      Buffer.concat([
        uint(3, 4),
        uint(9, 4),
        Buffer.from('image/png'),
        Buffer.alloc(20),
        uint(picture.length, 4),
        picture,
      ]),
      true,
    ),
    ...Array.from({ length: frames }, (_, at) => silence(at)),
  ]);
}

function metadata(kind: number, data: Buffer, last = false): Buffer {
  return Buffer.concat([Buffer.from([kind | (last ? 0x80 : 0)]), uint(data.length, 3), data]);
}

/** One channel, 16 bits. */
function streamInfo(samples: number): Buffer {
  const format = (BigInt(RATE) << 44n) | (15n << 36n) | BigInt(samples);
  const packed = Buffer.alloc(8);
  packed.writeBigUInt64BE(format);
  return Buffer.concat([uint(BLOCK, 2), uint(BLOCK, 2), Buffer.alloc(6), packed, Buffer.alloc(16)]);
}

function comments(list: string[]): Buffer {
  const text = (value: string) => {
    const length = Buffer.alloc(4);
    length.writeUInt32LE(Buffer.byteLength(value));
    return Buffer.concat([length, Buffer.from(value)]);
  };
  const count = Buffer.alloc(4);
  count.writeUInt32LE(list.length);
  return Buffer.concat([text(''), count, ...list.map(text)]);
}

/** The block `at`, in which every sample is 0. */
function silence(at: number): Buffer {
  // 4096 samples at 48 kHz, one channel of 16 bits. The number is written as UTF-8 does.
  const header = Buffer.concat([
    Buffer.from([0xff, 0xf8, 0xca, 0x08]),
    Buffer.from(String.fromCodePoint(at)),
  ]);
  const block = Buffer.concat([header, uint(crc(header, 8, 0x07), 1), Buffer.alloc(3)]);
  return Buffer.concat([block, uint(crc(block, 16, 0x8005), 2)]);
}

function crc(data: Buffer, bits: number, polynomial: number): number {
  const top = 1 << (bits - 1);
  let value = 0;
  for (const byte of data) {
    value ^= byte << (bits - 8);
    for (let i = 0; i < 8; i++) {
      value = ((value << 1) ^ (value & top ? polynomial : 0)) & (top * 2 - 1);
    }
  }
  return value;
}

/** A PNG of one colour, larger than the app shows covers. */
function square(colour: string): Buffer {
  const size = 1500;
  const line = Buffer.concat([
    Buffer.from([0]),
    ...Array<Buffer>(size).fill(Buffer.from(colour, 'hex')),
  ]);
  const header = Buffer.concat([uint(size, 4), uint(size, 4), Buffer.from([8, 2, 0, 0, 0])]);
  return Buffer.concat([
    Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.concat(Array<Buffer>(size).fill(line)))),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}
