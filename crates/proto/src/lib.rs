// SPDX-License-Identifier: Apache-2.0

//! What Audio Ninja and its network speakers say to each other, and how their clocks agree.
//!
//! The daemon, the speaker program, the Android app and the firmware of small boards share this crate. The first three
//! use it through `audio_ninja`, which has the same modules.

pub mod battery;
pub mod clock;
pub mod speaker_proto;
pub mod timesync;
