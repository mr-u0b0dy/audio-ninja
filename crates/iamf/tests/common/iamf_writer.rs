// SPDX-License-Identifier: Apache-2.0

//! A small IAMF writer for tests: 16-bit LPCM beds, objects and ambisonics
//! as a standalone IA Sequence (IAMF v2.0 OBU syntax). Test files include it
//! with `#[path]`; it is not part of the library.

#![allow(dead_code)]

/// What an audio element is. Channel lists give the channels in *coding*
/// order: coupled pairs first, then single channels.
#[derive(Clone, Debug)]
pub enum Kind {
    /// `loudspeaker_layout` value, and the coupled substreams.
    Bed { layout: u8, coupled: usize },
    /// A bed that says how to mix it down: its `dmixp_mode`.
    Mixable {
        layout: u8,
        coupled: usize,
        dmixp_mode: u8,
    },
    /// Ambisonics (ACN/SN3D), one substream per channel.
    Scene,
    /// One object at (azimuth to the left, elevation) in degrees.
    Object { azimuth: i32, elevation: i32 },
}

#[derive(Clone, Debug)]
pub struct Element {
    pub id: u8,
    pub kind: Kind,
    /// Samples per channel, -1.0..=1.0.
    pub channels: Vec<Vec<f32>>,
}

/// A layout with its integrated loudness (LKFS).
#[derive(Clone, Copy, Debug)]
pub enum Measured {
    /// `sound_system` value.
    Speakers(u8, f32),
    Binaural(f32),
}

#[derive(Clone, Debug)]
pub struct Mix {
    pub id: u8,
    /// Language tag and name.
    pub label: Option<(&'static str, &'static str)>,
    pub elements: Vec<u8>,
    pub loudness: Vec<Measured>,
}

pub const RATE: u32 = 48_000;
pub const FRAME: usize = 960;

/// `loudspeaker_layout` values.
pub const STEREO: u8 = 1;
pub const L5_1: u8 = 2;
pub const L7_1_4: u8 = 7;
pub const BINAURAL: u8 = 9;

fn leb(mut v: usize) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        out.push(if v > 0 { b | 0x80 } else { b });
        if v == 0 {
            return out;
        }
    }
}

fn q7_8(db: f32) -> [u8; 2] {
    ((db * 256.0).round() as i16).to_be_bytes()
}

fn obu(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![kind << 3];
    v.extend(leb(body.len()));
    v.extend_from_slice(body);
    v
}

/// A parameter definition whose blocks would carry their own timing; with
/// no blocks in the stream its default holds.
fn param(id: u8) -> Vec<u8> {
    let mut v = vec![id];
    v.extend(leb(RATE as usize));
    v.push(0x80);
    v
}

fn string(s: &str) -> Vec<u8> {
    [s.as_bytes(), &[0]].concat()
}

/// Substreams of an element: channels each carries.
fn substreams(e: &Element) -> Vec<usize> {
    match e.kind {
        Kind::Bed { coupled, .. } | Kind::Mixable { coupled, .. } => {
            let mut s = vec![2; coupled];
            s.resize(e.channels.len() - coupled, 1);
            s
        }
        _ => vec![1; e.channels.len()],
    }
}

/// Writes the stream. All channels must be equally long; the last frame is
/// padded with silence.
pub fn write(elements: &[Element], mixes: &[Mix]) -> Vec<u8> {
    let mut out = obu(31, b"iamf\x04\x04"); // Advanced-1: allows objects
    let mut codec = vec![0];
    codec.extend(b"ipcm");
    codec.extend(leb(FRAME));
    codec.extend([0, 0]); // roll distance
    codec.extend([1, 16]); // little endian, 16 bits
    codec.extend(RATE.to_be_bytes());
    out.extend(obu(0, &codec));

    let mut next = 0u8;
    let mut plan = Vec::new(); // (substream id, element, first channel, channels)
    for (i, e) in elements.iter().enumerate() {
        let subs = substreams(e);
        let kind = match e.kind {
            Kind::Bed { .. } | Kind::Mixable { .. } => 0u8,
            Kind::Scene => 1,
            Kind::Object { .. } => 2,
        };
        let mut b = vec![e.id, kind << 5, 0, subs.len() as u8];
        let mut first = 0;
        for n in &subs {
            b.push(next);
            plan.push((next, i, first, *n));
            first += n;
            next += 1;
        }
        if let Kind::Mixable { dmixp_mode, .. } = e.kind {
            b.extend([1, 1, 90]); // one parameter: demixing info, its id
            b.extend(leb(RATE as usize));
            b.push(0); // blocks have the timing below
            b.extend(leb(FRAME));
            b.extend(leb(FRAME));
            b.extend([dmixp_mode << 5, 0]); // the default, without blocks
        } else {
            b.push(0); // parameters
        }
        match e.kind {
            Kind::Bed { layout, coupled }
            | Kind::Mixable {
                layout, coupled, ..
            } => {
                b.extend([1 << 5, layout << 4, subs.len() as u8, coupled as u8]);
            }
            Kind::Scene => {
                b.extend([0, e.channels.len() as u8, subs.len() as u8]);
                b.extend(0..subs.len() as u8);
            }
            Kind::Object { .. } => b.extend([1, e.channels.len() as u8]),
        }
        out.extend(obu(1, &b));
    }

    let mut pid = 100u8;
    let mut id = || {
        pid += 1;
        pid
    };
    for m in mixes {
        let mut b = vec![m.id, u8::from(m.label.is_some())];
        if let Some((lang, name)) = m.label {
            b.extend(string(lang));
            b.extend(string(name));
        }
        b.push(1); // sub-mixes
        b.push(m.elements.len() as u8);
        for eid in &m.elements {
            let e = elements.iter().find(|e| e.id == *eid).expect("element");
            b.push(*eid);
            if m.label.is_some() {
                b.extend(string("element"));
            }
            b.push(0x40); // world-locked
            if let Kind::Object { azimuth, elevation } = e.kind {
                let mut ext = vec![1, 3]; // one parameter: polar
                ext.extend(param(id()));
                let bits =
                    ((azimuth as u32 & 0x1ff) << 15) | ((elevation as u32 & 0xff) << 7) | 0x7f;
                ext.extend(&bits.to_be_bytes()[1..]);
                b.extend(leb(ext.len()));
                b.extend(ext);
            } else {
                b.push(0);
            }
            b.extend(param(id()));
            b.extend(q7_8(0.0));
        }
        b.extend(param(id()));
        b.extend(q7_8(0.0));
        b.push(m.loudness.len() as u8);
        for l in &m.loudness {
            let (layout, lkfs) = match *l {
                Measured::Speakers(ss, lkfs) => (2 << 6 | ss << 2, lkfs),
                Measured::Binaural(lkfs) => (3 << 6, lkfs),
            };
            b.extend([layout, 0]);
            b.extend(q7_8(lkfs));
            b.extend(q7_8(-1.0));
        }
        out.extend(obu(2, &b));
    }

    let frames = elements[0].channels[0].len().div_ceil(FRAME);
    for f in 0..frames {
        for &(sid, e, first, n) in &plan {
            let mut body = if sid < 18 {
                Vec::new()
            } else {
                leb(sid.into())
            };
            for t in f * FRAME..(f + 1) * FRAME {
                for ch in &elements[e].channels[first..first + n] {
                    let x = ch.get(t).copied().unwrap_or(0.0);
                    body.extend(((x * 32_767.0).round() as i16).to_le_bytes());
                }
            }
            out.extend(obu(if sid < 18 { 6 + sid } else { 5 }, &body));
        }
    }
    out
}

/// A sine at `hz`, amplitude 0.25.
pub fn sine(hz: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| 0.25 * (std::f32::consts::TAU * hz * i as f32 / RATE as f32).sin())
        .collect()
}

/// One object playing a sine, in one mix.
pub fn object(azimuth: i32, elevation: i32, frames: usize) -> Vec<u8> {
    write(
        &[Element {
            id: 1,
            kind: Kind::Object { azimuth, elevation },
            channels: vec![sine(500.0, frames)],
        }],
        &[Mix {
            id: 1,
            label: None,
            elements: vec![1],
            loudness: vec![Measured::Speakers(0, -20.0)],
        }],
    )
}
