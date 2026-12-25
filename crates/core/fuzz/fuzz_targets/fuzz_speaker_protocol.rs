// SPDX-License-Identifier: Apache-2.0
//! Native speaker protocol: control messages and media packets.

#![no_main]
use audio_ninja::speaker_proto::{decode_control, encode_control, MediaPacket};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(control) = decode_control(data) {
        // Whatever decodes must encode again.
        let _ = encode_control(&control);
    }
    if let Ok(packet) = MediaPacket::decode(data) {
        let mut out = Vec::new();
        packet.encode(&mut out);
        assert!(MediaPacket::decode(&out).is_ok());
    }
});
