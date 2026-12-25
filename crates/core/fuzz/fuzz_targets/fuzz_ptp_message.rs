// SPDX-License-Identifier: Apache-2.0
//! PTP messages (AES67 clock).

#![no_main]
use audio_ninja::ptp::Message;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(message) = Message::decode(data) {
        let _ = message.encode();
    }
});
