// SPDX-License-Identifier: Apache-2.0

//! Finds the daemon with multicast DNS (RFC 6762, 6763): the one question a speaker has, and its answer.

use audio_ninja_proto::speaker_proto::VERSION;

/// Where the question goes, and where answers come from.
pub const GROUP: [u8; 4] = [224, 0, 0, 251];
pub const PORT: u16 = 5353;
/// What the daemon announces (`audio_ninja::sink::rtp::SERVICE_TYPE`).
const SERVICE: [&str; 3] = ["_audio-ninja", "_udp", "local"];

const PTR: u16 = 12;
const TXT: u16 = 16;
const SRV: u16 = 33;
const IN: u16 = 1;

/// A daemon that announced itself. Its address is the one the answer came from: of the addresses in the answer, some may
/// be on networks that the speaker isn't on.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    /// Its readable name.
    pub name: String,
    /// Its speaker port.
    pub port: u16,
}

/// "Who is an Audio Ninja daemon?"
pub fn question() -> Vec<u8> {
    let mut q = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in SERVICE {
        q.push(label.len() as u8);
        q.extend_from_slice(label.as_bytes());
    }
    q.push(0);
    q.extend_from_slice(&PTR.to_be_bytes());
    q.extend_from_slice(&IN.to_be_bytes());
    q
}

/// The daemon in a datagram from the group, if it holds the answer and the daemon speaks this version.
pub fn answer(datagram: &[u8]) -> Option<Found> {
    let mut r = Reader {
        all: datagram,
        at: 2,
    };
    let response = r.u16()? & 0x8000 != 0;
    let (questions, records) = (r.u16()?, [r.u16()?, r.u16()?, r.u16()?]);
    if !response {
        return None;
    }
    for _ in 0..questions {
        r.name()?;
        r.skip(4)?;
    }
    let (mut found, mut other_version) = (None, false);
    for _ in 0..records.iter().map(|n| u32::from(*n)).sum::<u32>() {
        let Some((name, kind, mut data)) = r.record() else {
            break;
        };
        let Some((instance, service)) = name.split_first() else {
            continue;
        };
        if !service.iter().eq(SERVICE.iter()) {
            continue;
        }
        match kind {
            // Priority and weight, then the port.
            SRV => {
                data.skip(4)?;
                found = Some(Found {
                    name: instance.clone(),
                    port: data.u16()?,
                });
            }
            TXT => {
                while let Some(text) = data.text() {
                    if let Some(v) = text.strip_prefix(b"proto=") {
                        other_version |= v != VERSION.to_string().as_bytes();
                    }
                }
            }
            _ => {}
        }
    }
    found.filter(|f| f.port != 0 && !other_version)
}

/// Reads on in a DNS message. `None` where it ends too soon.
#[derive(Clone)]
struct Reader<'a> {
    all: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let got = self.all.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(got)
    }

    fn skip(&mut self, n: usize) -> Option<()> {
        self.take(n).map(|_| ())
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }

    /// A length, and that many bytes.
    fn text(&mut self) -> Option<&'a [u8]> {
        let n = self.take(1)?[0];
        self.take(n.into())
    }

    /// The labels of a name, which may go on at an earlier place.
    fn name(&mut self) -> Option<Vec<String>> {
        let mut labels = Vec::new();
        let mut r = self.clone();
        let mut jumped = false;
        // No name is longer, so one that leads in a circle ends here.
        for _ in 0..128 {
            let n = r.take(1)?[0];
            match n {
                0 => {
                    if !jumped {
                        self.at = r.at;
                    }
                    return Some(labels);
                }
                1..=63 => labels.push(String::from_utf8_lossy(r.take(n.into())?).into_owned()),
                0xC0.. => {
                    let to = usize::from(n & 0x3F) << 8 | usize::from(r.take(1)?[0]);
                    if !jumped {
                        self.at = r.at;
                    }
                    jumped = true;
                    r.at = to;
                }
                _ => return None,
            }
        }
        None
    }

    /// Whose record it is, its type and its data.
    fn record(&mut self) -> Option<(Vec<String>, u16, Reader<'a>)> {
        let name = self.name()?;
        let kind = self.u16()?;
        self.skip(6)?; // class, time to live
        let n = self.u16()?.into();
        let data = Reader {
            all: self.all.get(..self.at + n)?,
            at: self.at,
        };
        self.skip(n)?;
        Some((name, kind, data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The daemon's answer to [`question`], as sent by the `mdns-sd` crate, with its addresses changed.
    const ANSWER: &[u8] = include_bytes!("../tests/mdns-answer.bin");

    #[test]
    fn test_finds_the_daemon_in_its_answer() {
        let found = Found {
            name: "Audio Ninja on den".into(),
            port: 4850,
        };
        assert_eq!(answer(ANSWER), Some(found));
    }

    #[test]
    fn test_another_version_or_service_is_none() {
        let replace = |from: &[u8], to: &[u8]| {
            let at = ANSWER.windows(from.len()).position(|w| w == from).unwrap();
            [&ANSWER[..at], to, &ANSWER[at + from.len()..]].concat()
        };
        assert_eq!(answer(&replace(b"proto=1", b"proto=2")), None);
        assert_eq!(answer(&replace(b"_audio-ninja", b"_audio-other")), None);
        assert_eq!(answer(&question()), None, "a question is no answer");
    }

    #[test]
    fn test_broken_answers_do_no_harm() {
        for n in 0..ANSWER.len() {
            answer(&ANSWER[..n]);
            for odd in [0, 1, 63, 64, 0xC0, 0xFF] {
                let mut b = ANSWER.to_vec();
                b[n] = odd;
                answer(&b);
            }
        }
        // A name that is its own end.
        let mut circle = ANSWER[..12].to_vec();
        circle.extend_from_slice(&[0xC0, 12]);
        assert_eq!(answer(&circle), None);
    }
}
