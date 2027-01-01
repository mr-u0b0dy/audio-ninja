// SPDX-License-Identifier: Apache-2.0

//! A broadcast to any number of Auracast speakers and earbuds (experimental,
//! Linux only, with the `auracast` feature).
//!
//! BlueZ and PipeWire make the broadcast, we set it up:
//!
//! 1. A file for WirePlumber tells PipeWire what to broadcast: one stream for
//!    the left side and one for the right, each an output of its own.
//! 2. BlueZ announces the broadcast's name, which PipeWire doesn't.
//! 3. PipeWire joins the two outputs to one ([`SINK_ID`]), which plays like an
//!    LE Audio speaker: as a stereo zone, unless chosen otherwise.
//!
//! Silence is played to it all the time, so that receivers find it and stay
//! with it while no music plays.

#[cfg(not(all(target_os = "linux", feature = "auracast")))]
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};

#[cfg(all(target_os = "linux", feature = "auracast"))]
mod bluez;
#[cfg(all(target_os = "linux", feature = "auracast"))]
mod linux;

#[cfg(all(target_os = "linux", feature = "auracast"))]
pub use linux::Broadcaster;

/// The output that is broadcast, while it is there.
pub const SINK_ID: &str = "bluetooth:auracast";

/// In characters, as the Public Broadcast Profile has it.
pub const NAME_LENGTH: std::ops::RangeInclusive<usize> = 4..=32;
/// In bytes, as the Core Specification has it.
pub const CODE_LENGTH: std::ops::RangeInclusive<usize> = 4..=16;

/// How good the sound is, by the names of the Public Broadcast Profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    /// 24 kHz, which every Auracast receiver can play.
    Standard,
    /// 48 kHz, which most speakers and earbuds can play and hearing aids often
    /// can't.
    #[default]
    High,
}

/// What is broadcast.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Broadcast {
    /// What receivers and phones list it as.
    pub name: String,
    /// What listeners have to enter; without it, anyone near can listen.
    pub code: Option<String>,
    pub quality: Quality,
}

/// Doesn't show the code.
impl std::fmt::Debug for Broadcast {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Broadcast")
            .field("name", &self.name)
            .field("encrypted", &self.code.is_some())
            .field("quality", &self.quality)
            .finish()
    }
}

pub fn check_name(name: &str) -> Result<(), String> {
    if !NAME_LENGTH.contains(&name.chars().count()) {
        return Err("the name has 4 to 32 characters".into());
    }
    if name.trim() != name || name.chars().any(char::is_control) {
        return Err("the name cannot start or end with a space, or have control characters".into());
    }
    Ok(())
}

pub fn check_code(code: &str) -> Result<(), String> {
    let usual = code.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    if !usual || code.trim() != code || !CODE_LENGTH.contains(&code.len()) {
        return Err(
            "the code has 4 to 16 letters without accents, digits or signs, \
             and no space at its start or end"
                .into(),
        );
    }
    Ok(())
}

/// How the broadcast goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    /// Receivers can find it.
    OnAir,
    /// It goes on trying.
    Problem(String),
}

/// Why this build can't broadcast at all.
pub fn unavailable() -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        Some("Only Linux lets programs broadcast with Auracast.")
    } else if !cfg!(feature = "auracast") {
        Some("This build can't broadcast. It has to be built with the auracast feature.")
    } else {
        None
    }
}

/// Where broadcasting isn't built in.
#[cfg(not(all(target_os = "linux", feature = "auracast")))]
pub struct Broadcaster;

#[cfg(not(all(target_os = "linux", feature = "auracast")))]
impl Broadcaster {
    pub fn start(_: Broadcast, _changed: bool, _before: Option<JoinHandle<()>>) -> Self {
        Self
    }

    pub fn stop(self, _forget: bool) -> Option<JoinHandle<()>> {
        None
    }

    pub fn state(&self) -> State {
        State::Problem(unavailable().unwrap_or_default().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_names_and_codes() {
        for good in ["Café", "Living room", &"x".repeat(32), "リビング"] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        for bad in ["", "abc", " Patio", "Patio ", "a\nbcd", &"x".repeat(33)] {
            assert!(check_name(bad).is_err(), "{bad:?}");
        }
        for good in ["1234", "Quiet please", "a\"b\\c{}", &"x".repeat(16)] {
            assert_eq!(check_code(good), Ok(()), "{good}");
        }
        for bad in ["", "abc", "1234 ", "Café", "a\tbcd", &"x".repeat(17)] {
            assert!(check_code(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn test_the_code_is_not_in_debug_output() {
        let b = Broadcast {
            name: "Patio".into(),
            code: Some("Quiet please".into()),
            quality: Quality::High,
        };
        assert!(!format!("{b:?}").contains("Quiet"));
    }
}
