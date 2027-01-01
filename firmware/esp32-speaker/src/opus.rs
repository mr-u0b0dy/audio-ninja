// SPDX-License-Identifier: Apache-2.0

//! Xiph's Opus decoder (`components/opus`), which needs no floating point.

use core::ffi::{c_int, c_void};
use core::ptr::NonNull;

use audio_ninja_board_speaker::decoder::OpusDecode;

// As in opus.h.
extern "C" {
    fn opus_decoder_create(rate: i32, channels: c_int, error: *mut c_int) -> *mut c_void;
    fn opus_decode(
        decoder: *mut c_void,
        data: *const u8,
        len: i32,
        pcm: *mut i16,
        frame_size: c_int,
        decode_fec: c_int,
    ) -> c_int;
    fn opus_decoder_destroy(decoder: *mut c_void);
}

pub struct Opus {
    decoder: NonNull<c_void>,
    channels: usize,
}

// SAFETY: the decoder belongs to one thread at a time.
unsafe impl Send for Opus {}

impl OpusDecode for Opus {
    fn new(channels: usize) -> Option<Self> {
        let mut error = 0;
        // SAFETY: gives back null if it can't.
        let decoder = unsafe { opus_decoder_create(48_000, channels as c_int, &mut error) };
        NonNull::new(decoder).map(|decoder| Self { decoder, channels })
    }

    fn decode(&mut self, packet: &[u8], frames: usize, out: &mut [i16]) -> bool {
        if out.len() < frames * self.channels {
            return false;
        }
        // Without data it guesses.
        let data = if packet.is_empty() {
            core::ptr::null()
        } else {
            packet.as_ptr()
        };
        // SAFETY: reads the packet, and writes at most `frames` frames.
        let n = unsafe {
            opus_decode(
                self.decoder.as_ptr(),
                data,
                packet.len() as i32,
                out.as_mut_ptr(),
                frames as c_int,
                0,
            )
        };
        n == frames as c_int
    }
}

impl Drop for Opus {
    fn drop(&mut self) {
        // SAFETY: created by `new`, and nobody has it any more.
        unsafe { opus_decoder_destroy(self.decoder.as_ptr()) };
    }
}
