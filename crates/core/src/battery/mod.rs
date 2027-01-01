// SPDX-License-Identifier: Apache-2.0

//! How full the batteries of speakers are, by sink id.
//!
//! Only what a speaker or the system reports is here, never a guess: an output
//! that isn't in [`all`] has no battery, or doesn't say.
//!
//! | Outputs | Where it comes from |
//! |---|---|
//! | `rtp:` | the speaker's own hello ([`crate::speaker_proto`]) |
//! | `cpal:` on Linux | BlueZ, for BlueALSA's devices and for what the sound server plays on |
//! | `cpal:` on Windows | the battery that Windows keeps for the Bluetooth device |
//! | `cpal:` on macOS | `system_profiler`, which lists what the Mac knows |
//!
//! A system's device is found by its Bluetooth address (on Windows by its
//! container), not by its name. Snapcast, Sendspin, AES67, DLNA and Google Cast
//! have no message for a battery.
//!
//! LE Audio devices come through the same three readers once they are outputs
//! (roadmap C7). A pair of earbuds is then two devices with an address each:
//! [`lowest`] is for those.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::sink::rtp;

#[cfg(all(target_os = "linux", feature = "audio-backends"))]
#[path = "linux.rs"]
mod system;
#[cfg(all(target_os = "macos", feature = "audio-backends"))]
#[path = "macos.rs"]
mod system;
#[cfg(all(target_os = "windows", feature = "audio-backends"))]
#[path = "windows.rs"]
mod system;

/// What a battery says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    /// 0 to 100.
    pub percent: u8,
    /// `None` where that isn't reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
}

impl Charge {
    /// `None` for what can't be a percentage: some devices send 255 for "unknown".
    pub fn new(percent: impl TryInto<u8>, charging: Option<bool>) -> Option<Self> {
        let percent = percent.try_into().ok().filter(|p| *p <= 100)?;
        Some(Self { percent, charging })
    }
}

/// The battery of a speaker that has several, such as one in each earbud: the
/// one that is empty first.
pub fn lowest(parts: impl IntoIterator<Item = Charge>) -> Option<Charge> {
    parts.into_iter().min_by_key(|c| c.percent)
}

/// A charge, and when it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Battery {
    pub percent: u8,
    pub charging: Option<bool>,
    /// Milliseconds since 1970.
    pub updated_at: u64,
}

impl Battery {
    pub fn now(Charge { percent, charging }: Charge) -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        Self {
            percent,
            charging,
            updated_at: since.map_or(0, |d| d.as_millis() as u64),
        }
    }

    /// The same without the time, to tell whether there is news.
    pub fn charge(&self) -> Charge {
        Charge {
            percent: self.percent,
            charging: self.charging,
        }
    }
}

/// The outputs of this computer, as last read.
static OUTPUTS: Mutex<BTreeMap<String, Battery>> = Mutex::new(BTreeMap::new());

fn outputs() -> MutexGuard<'static, BTreeMap<String, Battery>> {
    OUTPUTS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Ask the system about the Bluetooth outputs of this computer. Waits for the
/// answer, which takes up to a few seconds on a Mac.
pub fn refresh() {
    #[cfg(all(
        any(target_os = "linux", target_os = "macos", target_os = "windows"),
        feature = "audio-backends"
    ))]
    {
        let read = system::charges().into_iter();
        let read = read.map(|(id, charge)| (id, Battery::now(charge)));
        *outputs() = read.collect();
    }
}

/// Every battery that is known now, by sink id.
pub fn all() -> BTreeMap<String, Battery> {
    let mut all = outputs().clone();
    if let Some(server) = rtp::installed() {
        all.extend(server.batteries());
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_only_a_percentage_is_a_charge() {
        assert_eq!(Charge::new(100, None).unwrap().percent, 100);
        assert_eq!(Charge::new(255, None), None);
        assert_eq!(Charge::new(-1, None), None);
        assert_eq!(Charge::new(300, Some(true)), None);
    }

    #[test]
    fn test_the_earbud_that_is_empty_first_counts() {
        let parts = [80, 15, 60].map(|p| Charge::new(p, None).unwrap());
        assert_eq!(lowest(parts).unwrap().percent, 15);
        assert_eq!(lowest([]), None);
    }

    /// Runs the system calls; build machines have no Bluetooth speaker.
    #[test]
    fn test_asking_the_system_finds_nothing_that_is_not_there() {
        refresh();
        assert_eq!(all(), BTreeMap::new());
    }
}
