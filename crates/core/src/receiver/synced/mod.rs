// SPDX-License-Identifier: Apache-2.0

//! Playing in step with a server that stamps its audio: what the Snapcast
//! ([`super::snapcast`]) and Sendspin ([`super::sendspin`]) players share.
//!
//! The server says when each chunk is heard on its own clock. A player
//! learns how that clock relates to ours, keeps the chunks as they came
//! ([`schedule`]) and decodes each ([`chunks`]) shortly before it is due.
//! What comes out is a series of [`Event`]s on our clock: the daemon
//! (`receivers/playout.rs` there) hands them to the engine.

pub mod chunks;
pub mod schedule;

use super::TrackInfo;
use crate::artwork::Artwork;

/// How loud the player is, as servers count it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    /// 0–100: how loud it seems, not its amplitude.
    pub percent: u8,
    /// Kept apart from the volume, which comes back on unmuting.
    pub muted: bool,
}

/// What a player's connection tells whoever plays its audio.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Audio starts, in this format, after nothing or a [`Event::Stop`].
    Start {
        rate: u32,
        channels: usize,
    },
    /// Interleaved frames that follow on from the last ones, handed over
    /// [`schedule::LEAD_NS`] before they are heard.
    Frames(Vec<f32>),
    /// The audio has ended, paused or jumped: drop what is not heard yet.
    Stop,
    /// The server set the volume.
    Volume(Volume),
    Track(TrackInfo),
    /// The cover from now on, or that there is none.
    Artwork(Option<Artwork>),
    /// What the server calls itself.
    Server(String),
}

/// What the player's connection is told from this side. Dropping its
/// sender ends the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// The volume was changed here.
    Volume(Volume),
    /// Something else is played here now.
    Leave,
}

/// Exponent of the volume curve: 50 % sounds about half as loud. It is
/// the one the Sendspin specification gives.
const CURVE: f32 = 1.5;
/// Silence, dB.
const SILENT_DB: f32 = -80.0;

/// The level of a 0–100 volume: 100 is 0 dB, 0 is silent.
pub fn percent_to_db(percent: u8) -> f32 {
    if percent == 0 {
        return SILENT_DB;
    }
    20.0 * CURVE * (f32::from(percent.min(100)) / 100.0).log10()
}

/// The nearest 0–100 volume for a level in dB.
pub fn db_to_percent(db: f32) -> u8 {
    if db <= SILENT_DB {
        return 0;
    }
    let percent = 100.0 * 10f32.powf(db / (20.0 * CURVE));
    percent.round().clamp(1.0, 100.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_volume_curve() {
        assert_eq!(percent_to_db(100), 0.0);
        assert_eq!(percent_to_db(200), 0.0, "never above full");
        assert_eq!(percent_to_db(0), -80.0);
        assert!((percent_to_db(50) + 9.03).abs() < 0.01);
        for p in 0..=100 {
            assert_eq!(db_to_percent(percent_to_db(p)), p);
        }
        assert_eq!(db_to_percent(6.0), 100);
        assert_eq!(db_to_percent(-79.0), 1, "quiet, but not silent");
    }
}
