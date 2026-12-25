// SPDX-License-Identifier: Apache-2.0
//! Time-sync datagrams.

#![no_main]
use audio_ninja::timesync::TimeSyncPacket;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(packet) = TimeSyncPacket::decode(data) {
        assert!(TimeSyncPacket::decode(&packet.encode()).is_ok());
    }
});
