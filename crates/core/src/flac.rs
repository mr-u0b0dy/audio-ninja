// SPDX-License-Identifier: Apache-2.0

//! A small FLAC encoder (RFC 9639) for streaming: the 42-byte stream header
//! (`fLaC` + STREAMINFO) and independent frames.
//!
//! Frames use the variable block size strategy (the coded number is the
//! sample number), so blocks may differ in length. Each channel is coded
//! independently as a constant subframe, a fixed-predictor subframe (order
//! 0–4, partitioned Rice residual with 5-bit parameters) or, when that would
//! not be smaller, a verbatim subframe.

/// Smallest block allowed except for a stream's last.
pub const MIN_BLOCK: usize = 16;
pub const MAX_BLOCK: usize = 65_535;
const MAX_PARTITION_ORDER: u32 = 8;
const MAX_RICE: u32 = 30;

/// The stream header: `fLaC` and a STREAMINFO block (last-metadata-block
/// flag set), 42 bytes. Frame sizes, total samples and MD5 are "unknown".
pub fn stream_header(
    sample_rate: u32,
    channels: u32,
    bits: u32,
    min_block: u16,
    max_block: u16,
) -> [u8; 42] {
    let mut w = BitWriter::default();
    w.put(u64::from(u32::from_be_bytes(*b"fLaC")), 32);
    w.put(1, 1); // last metadata block
    w.put(0, 7); // STREAMINFO
    w.put(34, 24);
    w.put(min_block.into(), 16);
    w.put(max_block.into(), 16);
    w.put(0, 24);
    w.put(0, 24);
    w.put(sample_rate.into(), 20);
    w.put((channels - 1).into(), 3);
    w.put((bits - 1).into(), 5);
    w.put(0, 36);
    w.put(0, 64);
    w.put(0, 64);
    w.finish().try_into().expect("42 bytes")
}

/// Encodes frames of one stream.
pub struct FlacEncoder {
    sample_rate: u32,
    channels: usize,
    bits: u32,
    /// Samples (per channel) before the next frame.
    sample_number: u64,
}

impl FlacEncoder {
    /// `bits` is 8, 12, 16, 20, 24 or 32; 1–8 channels.
    pub fn new(sample_rate: u32, channels: usize, bits: u32) -> Self {
        assert!((1..=8).contains(&channels), "FLAC has 1 to 8 channels");
        assert!(
            bit_depth_code(bits).is_some(),
            "unsupported bit depth {bits}"
        );
        Self {
            sample_rate,
            channels,
            bits,
            sample_number: 0,
        }
    }

    pub fn header(&self, min_block: u16, max_block: u16) -> [u8; 42] {
        stream_header(
            self.sample_rate,
            self.channels as u32,
            self.bits,
            min_block,
            max_block,
        )
    }

    /// One frame from interleaved samples (already scaled to `bits`).
    pub fn encode_frame(&mut self, interleaved: &[i32]) -> Vec<u8> {
        let block = interleaved.len() / self.channels;
        assert!((1..=MAX_BLOCK).contains(&block), "block of {block} samples");
        let mut w = BitWriter::default();
        // Header.
        w.put(0x7FFC, 15); // sync code 0b111111111111100
        w.put(1, 1); // variable block size
        let (bs_code, bs_extra) = block_size_code(block);
        w.put(bs_code.into(), 4);
        let (sr_code, sr_extra) = sample_rate_code(self.sample_rate);
        w.put(sr_code.into(), 4);
        w.put((self.channels - 1) as u64, 4); // independent channels
        w.put(bit_depth_code(self.bits).expect("checked").into(), 3);
        w.put(0, 1);
        put_coded_number(&mut w, self.sample_number);
        if let Some((value, bits)) = bs_extra {
            w.put(value, bits);
        }
        if let Some((value, bits)) = sr_extra {
            w.put(value, bits);
        }
        let crc8 = crc8(w.bytes_so_far());
        w.put(crc8.into(), 8);
        // Subframes.
        let mut channel = vec![0i64; block];
        for ch in 0..self.channels {
            for (i, s) in channel.iter_mut().enumerate() {
                *s = interleaved[i * self.channels + ch] as i64;
            }
            write_subframe(&mut w, &channel, self.bits);
        }
        // Footer.
        w.align();
        let crc16 = crc16(w.bytes_so_far());
        w.put(crc16.into(), 16);
        self.sample_number += block as u64;
        w.finish()
    }
}

fn block_size_code(n: usize) -> (u8, Option<(u64, u32)>) {
    match n {
        192 => (1, None),
        576 => (2, None),
        1152 => (3, None),
        2304 => (4, None),
        4608 => (5, None),
        256 => (8, None),
        512 => (9, None),
        1024 => (10, None),
        2048 => (11, None),
        4096 => (12, None),
        8192 => (13, None),
        16384 => (14, None),
        32768 => (15, None),
        n if n <= 256 => (6, Some(((n - 1) as u64, 8))),
        n => (7, Some(((n - 1) as u64, 16))),
    }
}

fn sample_rate_code(rate: u32) -> (u8, Option<(u64, u32)>) {
    match rate {
        88_200 => (1, None),
        176_400 => (2, None),
        192_000 => (3, None),
        8_000 => (4, None),
        16_000 => (5, None),
        22_050 => (6, None),
        24_000 => (7, None),
        32_000 => (8, None),
        44_100 => (9, None),
        48_000 => (10, None),
        96_000 => (11, None),
        r if r <= 65_535 => (13, Some((r.into(), 16))),
        r if r % 10 == 0 && r / 10 <= 65_535 => (14, Some(((r / 10).into(), 16))),
        r if r % 1000 == 0 && r / 1000 <= 255 => (12, Some(((r / 1000).into(), 8))),
        _ => (0, None), // from STREAMINFO
    }
}

fn bit_depth_code(bits: u32) -> Option<u8> {
    Some(match bits {
        8 => 1,
        12 => 2,
        16 => 4,
        20 => 5,
        24 => 6,
        32 => 7,
        _ => return None,
    })
}

/// The UTF-8-like coded number (up to 36 bits).
fn put_coded_number(w: &mut BitWriter, n: u64) {
    if n < 0x80 {
        w.put(n, 8);
        return;
    }
    let extra = match n {
        0..=0x7FF => 1,
        0x800..=0xFFFF => 2,
        0x1_0000..=0x1F_FFFF => 3,
        0x20_0000..=0x3FF_FFFF => 4,
        0x400_0000..=0x7FFF_FFFF => 5,
        _ => 6,
    };
    // 110xxxxx, 1110xxxx, ... 11111110: extra + 1 leading ones.
    let prefix: u64 = (0xFF00u64 >> (extra + 1)) & 0xFF;
    w.put(prefix | (n >> (6 * extra)), 8);
    for i in (0..extra).rev() {
        w.put(0x80 | ((n >> (6 * i)) & 0x3F), 8);
    }
}

fn write_subframe(w: &mut BitWriter, x: &[i64], bits: u32) {
    let n = x.len();
    if x.iter().all(|&s| s == x[0]) {
        w.put(0, 1);
        w.put(0b000000, 6);
        w.put(0, 1);
        w.put_signed(x[0], bits);
        return;
    }
    let verbatim_bits = 8 + n as u64 * bits as u64;
    let mut best: Option<(u64, usize, Vec<i64>, Residual)> = None;
    for order in 0..=4usize.min(n.saturating_sub(1)) {
        let Some(res) = fixed_residual(x, order) else {
            continue;
        };
        let coded = plan_residual(&res, n, order);
        let total = 8 + order as u64 * bits as u64 + coded.bits;
        if best.as_ref().is_none_or(|b| total < b.0) {
            best = Some((total, order, res, coded));
        }
    }
    match best {
        Some((total, order, res, coded)) if total < verbatim_bits => {
            w.put(0, 1);
            w.put((0b001000 + order) as u64, 6);
            w.put(0, 1);
            for &s in &x[..order] {
                w.put_signed(s, bits);
            }
            write_residual(w, &res, n, order, &coded);
        }
        _ => {
            w.put(0, 1);
            w.put(0b000001, 6);
            w.put(0, 1);
            for &s in x {
                w.put_signed(s, bits);
            }
        }
    }
}

/// Residual of the fixed predictor of `order`, or `None` if a value falls
/// outside what FLAC allows (|r| < 2^31).
fn fixed_residual(x: &[i64], order: usize) -> Option<Vec<i64>> {
    let mut r = Vec::with_capacity(x.len() - order);
    for i in order..x.len() {
        let p = match order {
            0 => 0,
            1 => x[i - 1],
            2 => 2 * x[i - 1] - x[i - 2],
            3 => 3 * x[i - 1] - 3 * x[i - 2] + x[i - 3],
            _ => 4 * x[i - 1] - 6 * x[i - 2] + 4 * x[i - 3] - x[i - 4],
        };
        let e = x[i] - p;
        if e.abs() >= 1 << 31 {
            return None;
        }
        r.push(e);
    }
    Some(r)
}

struct Residual {
    order: u32,
    params: Vec<u32>,
    bits: u64,
}

fn fold(e: i64) -> u64 {
    if e >= 0 {
        (e as u64) << 1
    } else {
        ((-e as u64) << 1) - 1
    }
}

/// Bits and parameter for Rice-coding `part`.
fn best_rice(part: &[i64]) -> (u32, u64) {
    if part.is_empty() {
        return (0, 0);
    }
    let sum: u64 = part.iter().map(|&e| fold(e)).sum();
    let mean = sum / part.len() as u64;
    let guess = if mean == 0 {
        0
    } else {
        63 - mean.leading_zeros()
    };
    let cost = |k: u32| -> u64 { part.iter().map(|&e| (fold(e) >> k) + 1 + k as u64).sum() };
    let mut best = (0, u64::MAX);
    for k in guess.saturating_sub(1)..=(guess + 1).min(MAX_RICE) {
        let c = cost(k);
        if c < best.1 {
            best = (k, c);
        }
    }
    best
}

/// The partition order and Rice parameters that code `res` in fewest bits.
fn plan_residual(res: &[i64], block: usize, pred_order: usize) -> Residual {
    let mut best: Option<Residual> = None;
    for p in 0..=MAX_PARTITION_ORDER {
        let parts = 1usize << p;
        if !block.is_multiple_of(parts) || (block >> p) <= pred_order {
            break;
        }
        let per = block >> p;
        let mut params = Vec::with_capacity(parts);
        let mut bits = 2 + 4; // method, partition order
        let mut start = 0;
        for i in 0..parts {
            let len = if i == 0 { per - pred_order } else { per };
            let (k, c) = best_rice(&res[start..start + len]);
            params.push(k);
            bits += 5 + c;
            start += len;
        }
        if best.as_ref().is_none_or(|b| bits < b.bits) {
            best = Some(Residual {
                order: p,
                params,
                bits,
            });
        }
    }
    best.expect("partition order 0 always fits")
}

fn write_residual(
    w: &mut BitWriter,
    res: &[i64],
    block: usize,
    pred_order: usize,
    plan: &Residual,
) {
    w.put(0b01, 2); // 5-bit Rice parameters
    w.put(plan.order.into(), 4);
    let per = block >> plan.order;
    let mut start = 0;
    for (i, &k) in plan.params.iter().enumerate() {
        let len = if i == 0 { per - pred_order } else { per };
        w.put(k.into(), 5);
        for &e in &res[start..start + len] {
            let u = fold(e);
            w.put_unary(u >> k);
            if k > 0 {
                w.put(u & ((1 << k) - 1), k);
            }
        }
        start += len;
    }
}

/// CRC-8, polynomial x^8 + x^2 + x + 1, initial 0.
pub fn crc8(data: &[u8]) -> u8 {
    let mut crc = 0u8;
    for &b in data {
        crc ^= b;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 {
                (crc << 1) ^ 0x07
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// CRC-16, polynomial x^16 + x^15 + x^2 + 1, initial 0.
pub fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0u16;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x8005
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// MSB-first bit writer.
#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl BitWriter {
    fn put(&mut self, value: u64, bits: u32) {
        debug_assert!(bits <= 32 || bits == 36 || bits == 64);
        if bits > 32 {
            self.put(value >> 32, bits - 32);
            self.put(value & 0xFFFF_FFFF, 32);
            return;
        }
        if bits == 0 {
            return;
        }
        let v = if bits == 64 {
            value
        } else {
            value & ((1u64 << bits) - 1)
        };
        self.acc = (self.acc << bits) | v;
        self.n += bits;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
        self.acc &= (1u64 << self.n) - 1;
    }

    fn put_signed(&mut self, value: i64, bits: u32) {
        self.put(value as u64, bits);
    }

    fn put_unary(&mut self, zeros: u64) {
        let mut z = zeros;
        while z >= 32 {
            self.put(0, 32);
            z -= 32;
        }
        self.put(1, z as u32 + 1);
    }

    fn align(&mut self) {
        if self.n > 0 {
            self.put(0, 8 - self.n);
        }
    }

    /// Whole bytes written so far (the writer must be byte aligned).
    fn bytes_so_far(&self) -> &[u8] {
        debug_assert_eq!(self.n, 0);
        &self.out
    }

    fn finish(mut self) -> Vec<u8> {
        self.align();
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crcs() {
        // Check values for "123456789".
        assert_eq!(crc8(b"123456789"), 0xF4);
        assert_eq!(crc16(b"123456789"), 0xFEE8);
    }

    #[test]
    fn test_header_is_42_bytes_with_streaminfo() {
        let h = stream_header(48_000, 2, 24, 16, 960);
        assert_eq!(&h[..4], b"fLaC");
        assert_eq!(h[4], 0x80, "last block, STREAMINFO");
        assert_eq!(&h[5..8], &[0, 0, 34]);
        assert_eq!(&h[8..10], &16u16.to_be_bytes());
        assert_eq!(&h[10..12], &960u16.to_be_bytes());
        // 48000 = 0x0BB80 in 20 bits, then channels-1 = 1 (3 bits), bits-1 = 23 (5 bits).
        assert_eq!(&h[18..21], &[0x0B, 0xB8, 0x02 | 0x01]);
        assert_eq!(h[21] >> 4, 0x7, "low bits of bps-1 = 23");
    }

    #[test]
    fn test_coded_numbers() {
        let enc = |n| {
            let mut w = BitWriter::default();
            put_coded_number(&mut w, n);
            w.finish()
        };
        assert_eq!(enc(0x41), [0x41]);
        assert_eq!(enc(0x80), [0xC2, 0x80]);
        assert_eq!(enc(0x7FF), [0xDF, 0xBF]);
        assert_eq!(enc(0x800), [0xE0, 0xA0, 0x80]);
        // The RFC's example: 51 billion.
        assert_eq!(
            enc(51_000_000_000),
            [0xFE, 0xAF, 0x9F, 0xB5, 0xA3, 0xB8, 0x80]
        );
    }

    #[test]
    fn test_frame_header_fields() {
        let mut e = FlacEncoder::new(48_000, 2, 16);
        let f = e.encode_frame(&vec![0; 960 * 2]);
        assert_eq!(&f[..2], &[0xFF, 0xF9], "sync, variable blocking");
        assert_eq!(f[2], 0x7A, "uncommon 16-bit block size, 48 kHz");
        assert_eq!(f[3], 0x18, "2 independent channels, 16-bit");
        assert_eq!(f[4], 0, "sample number 0");
        assert_eq!(&f[5..7], &959u16.to_be_bytes());
        assert_eq!(f[7], crc8(&f[..7]));
        let n = f.len();
        assert_eq!(u16::from_be_bytes([f[n - 2], f[n - 1]]), crc16(&f[..n - 2]));
        // Silence codes as two constant subframes: tiny.
        assert!(n < 20, "{n} bytes");
        let g = e.encode_frame(&vec![0; 960 * 2]);
        assert_eq!(&g[4..6], &[0xCF, 0x80], "sample number 960");
    }
}
