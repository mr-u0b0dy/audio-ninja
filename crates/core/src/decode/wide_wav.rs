// SPDX-License-Identifier: Apache-2.0

//! WAV files of more than 18 channels, such as 22.2.
//!
//! Their header is a `WAVEFORMATEXTENSIBLE` with a mask of speakers, which
//! has names for 18. symphonia 0.6 refuses a file with more channels, but
//! takes it when the header says plain PCM or float. So it is shown that:
//! the first two bytes of the sub-format in place of the format tag.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};

use symphonia::core::io::MediaSource;

const EXTENSIBLE: u16 = 0xfffe;
const PCM: u16 = 1;
const FLOAT: u16 = 3;
/// The most channels that a mask names.
const MASK_CHANNELS: u16 = 18;
/// The `fmt ` chunk is looked for in this much of the file.
const HEAD: u64 = 4096;

/// `file` as symphonia can read it.
pub(super) fn source(mut file: File) -> io::Result<Box<dyn MediaSource>> {
    let mut head = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut head)?;
    file.rewind()?;
    Ok(match plain_tag(&head) {
        Some((at, tag)) => Box::new(Retagged {
            file,
            at: at as u64,
            tag: tag.to_le_bytes(),
        }),
        None => Box::new(file),
    })
}

/// Where the format tag is and what to put there, if the file needs it.
fn plain_tag(head: &[u8]) -> Option<(usize, u16)> {
    let u16_at = |i: usize| Some(u16::from_le_bytes(head.get(i..i + 2)?.try_into().ok()?));
    if !matches!(head.get(..4)?, b"RIFF" | b"RF64") || head.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut chunk = 12;
    loop {
        let len = u32::from_le_bytes(head.get(chunk + 4..chunk + 8)?.try_into().ok()?);
        let data = chunk + 8;
        if &head[chunk..chunk + 4] == b"fmt " {
            let sub_format = u16_at(data + 24)?;
            let wide = u16_at(data)? == EXTENSIBLE && u16_at(data + 2)? > MASK_CHANNELS;
            let takes = len == 40 && matches!(sub_format, PCM | FLOAT);
            return (wide && takes).then_some((data, sub_format));
        }
        // Chunks start at even positions.
        chunk = data.checked_add(usize::try_from(len).ok()?.checked_next_multiple_of(2)?)?;
    }
}

struct Retagged {
    file: File,
    at: u64,
    tag: [u8; 2],
}

impl Read for Retagged {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let from = self.file.stream_position()?;
        let n = self.file.read(buf)?;
        for (at, byte) in (self.at..).zip(self.tag) {
            if (from..from + n as u64).contains(&at) {
                buf[(at - from) as usize] = byte;
            }
        }
        Ok(n)
    }
}

impl Seek for Retagged {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.file.seek(pos)
    }
}

impl MediaSource for Retagged {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        self.file.metadata().ok().map(|m| m.len())
    }
}
