// SPDX-License-Identifier: Apache-2.0

//! Whatever the computer is playing, as a live input.
//!
//! - **Linux**: an output called "Audio Ninja" on the sound server (PipeWire or
//!   PulseAudio). What is sent to it is captured, and plays nowhere else.
//!   What other outputs play is there too, as "Monitor of …" ([`monitors`]).
//! - **Windows**: WASAPI loopback capture of the default output, which goes
//!   on playing.
//! - **macOS**: has no such capture, so a virtual device such as BlackHole
//!   has to be installed; it is found by its name.
//!
//! Audio Ninja must not capture what it plays itself, or the sound goes
//! round in circles. On Linux its own streams are kept off the captured
//! output (`pulse`); elsewhere the input says which output it captures
//! ([`LiveInput::captures`]) and the engine refuses to play there.

use serde::Serialize;

use crate::input::{InputDevice, InputError};
use crate::live::LiveInput;

#[cfg(all(target_os = "linux", feature = "audio-backends"))]
mod pulse;

/// What to ask for to capture what the computer plays.
pub const DEVICE: &str = "system";
/// Its name in the list of inputs.
pub const DEVICE_NAME: &str = "System Audio Loopback";

/// True for what stands for capturing what the computer plays.
pub fn is_system(device: &str) -> bool {
    device == DEVICE || device == DEVICE_NAME
}

/// How what the computer plays is captured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// An output of our own that the computer's sound is sent to.
    VirtualOutput,
    /// What the computer's default output plays.
    Loopback,
    /// Another program's virtual device.
    VirtualDevice,
}

/// Whether what the computer plays can be captured, and what the user has
/// to do for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SystemAudio {
    pub available: bool,
    pub method: Option<Method>,
    /// The output that is captured.
    pub device: Option<String>,
    /// What is left for the user to do, or why it is not available.
    pub guidance: String,
}

impl SystemAudio {
    #[cfg_attr(
        any(not(feature = "audio-backends"), target_os = "android"),
        allow(dead_code)
    )]
    fn ready(method: Method, device: String, guidance: String) -> Self {
        Self {
            available: true,
            method: Some(method),
            device: Some(device),
            guidance,
        }
    }

    fn missing(guidance: impl Into<String>) -> Self {
        Self {
            available: false,
            method: None,
            device: None,
            guidance: guidance.into(),
        }
    }
}

pub fn status() -> SystemAudio {
    system::status()
}

/// Start capturing, as [`crate::input::open_live_input`] does.
pub fn open(sample_rate: u32, target_ms: u32) -> Result<LiveInput, InputError> {
    system::open(sample_rate, target_ms)
}

/// Inputs that capture what one output plays (Linux).
pub fn monitors() -> Vec<InputDevice> {
    system::monitors()
}

/// How many channels the sound server's default output has, unless that is our
/// own (Linux).
#[cfg(all(target_os = "linux", feature = "audio-backends"))]
pub(crate) fn default_output_channels() -> Option<usize> {
    pulse::default_output_channels()
}

/// The address of the Bluetooth device that our own sound goes to through the
/// sound server; while nothing plays, of its default output (Linux).
#[cfg(all(target_os = "linux", feature = "audio-backends"))]
pub(crate) fn bluetooth_address() -> Option<String> {
    pulse::bluetooth_address()
}

/// The Bluetooth outputs of the sound server, and playing on one (Linux).
#[cfg(all(target_os = "linux", feature = "audio-backends"))]
pub(crate) use pulse::bluetooth::{bluetooth_outputs, play_on, set_key, BluetoothOutput, Fill};

/// The two sides of an Auracast broadcast, and joining them (Linux).
#[cfg(all(target_os = "linux", feature = "auracast"))]
pub(crate) use pulse::{
    bluetooth::Playback,
    broadcast::{join, part, sides, suspend, Sides, KEY as AURACAST},
};

/// Capture one of [`monitors`], by its id or name. `None` if it is no
/// such input.
pub fn open_monitor(
    device: &str,
    sample_rate: u32,
    target_ms: u32,
) -> Option<Result<LiveInput, InputError>> {
    system::open_monitor(device, sample_rate, target_ms)
}

/// Remove what a daemon that was killed left behind (Linux: its output).
pub fn clean_up() {
    system::clean_up();
}

/// Remove our own output, for a daemon that is about to exit (Linux).
pub fn shut_down() {
    system::shut_down();
}

#[cfg(all(target_os = "linux", feature = "audio-backends"))]
mod system {
    use super::*;

    pub fn status() -> SystemAudio {
        match pulse::check() {
            Ok(()) => SystemAudio::ready(
                Method::VirtualOutput,
                pulse::OUTPUT_LABEL.into(),
                format!(
                    "While it plays, this computer has an output called “{0}”. Choose it in the \
                     sound settings, for everything or for one program: what plays there plays \
                     through {0}, and not on the computer's own speakers.",
                    pulse::OUTPUT_LABEL
                ),
            ),
            Err(_) => SystemAudio::missing(
                "Playing everything this computer plays needs PipeWire or PulseAudio, run by the \
                 same user as Audio Ninja.",
            ),
        }
    }

    pub use pulse::{clean_up, monitors, open, open_monitor, shut_down};
}

#[cfg(all(target_os = "windows", feature = "audio-backends"))]
mod system {
    use super::*;

    pub fn status() -> SystemAudio {
        match crate::input::loopback_output() {
            Some(name) => {
                let guidance = format!(
                    "Everything that plays on “{name}”, the default output of this computer, \
                     also plays through Audio Ninja. That output itself goes on playing: turn \
                     its speakers down, or make an output without speakers the default. Audio \
                     Ninja can't play on the same output."
                );
                SystemAudio::ready(Method::Loopback, name, guidance)
            }
            None => SystemAudio::missing("This computer has no sound output to capture."),
        }
    }

    pub fn open(sample_rate: u32, target_ms: u32) -> Result<LiveInput, InputError> {
        crate::input::open_loopback(sample_rate, target_ms)
    }

    pub use super::no_monitors::{clean_up, monitors, open_monitor, shut_down};
}

#[cfg(all(target_os = "macos", feature = "audio-backends"))]
mod system {
    use super::*;

    fn devices() -> Found {
        find_virtual(
            &crate::input::input_names(),
            &crate::sink::aggregate_devices(),
        )
    }

    pub fn status() -> SystemAudio {
        devices().status()
    }

    pub fn open(sample_rate: u32, target_ms: u32) -> Result<LiveInput, InputError> {
        let found = devices();
        let Some(name) = &found.device else {
            return Err(InputError::DeviceNotFound(found.status().guidance));
        };
        crate::input::open_live_input(Some(name), sample_rate, target_ms)
    }

    pub use super::no_monitors::{clean_up, monitors, open_monitor, shut_down};
}

#[cfg(not(all(
    any(target_os = "linux", target_os = "windows", target_os = "macos"),
    feature = "audio-backends"
)))]
mod system {
    use super::*;

    const NOT_HERE: &str = "This build can't capture what the computer plays.";

    pub fn status() -> SystemAudio {
        SystemAudio::missing(NOT_HERE)
    }

    pub fn open(_sample_rate: u32, _target_ms: u32) -> Result<LiveInput, InputError> {
        Err(InputError::BackendError(NOT_HERE.into()))
    }

    pub use super::no_monitors::{clean_up, monitors, open_monitor, shut_down};
}

/// Where there are no "Monitor of …" inputs and nothing of ours to remove.
#[cfg(not(all(target_os = "linux", feature = "audio-backends")))]
mod no_monitors {
    use super::*;

    pub fn monitors() -> Vec<InputDevice> {
        Vec::new()
    }

    pub fn open_monitor(_: &str, _: u32, _: u32) -> Option<Result<LiveInput, InputError>> {
        None
    }

    pub fn clean_up() {}

    pub fn shut_down() {}
}

/// Virtual devices that play into an input, by how their names start.
#[cfg(any(test, all(target_os = "macos", feature = "audio-backends")))]
const VIRTUAL_DEVICES: [&str; 5] = [
    "blackhole",
    "loopback audio",
    "soundflower",
    "vb-cable",
    "background music",
];

/// True for the input side of a virtual device that programs play to.
#[cfg(any(test, all(target_os = "macos", feature = "audio-backends")))]
pub(crate) fn is_virtual_device(name: &str) -> bool {
    let name = name.to_lowercase();
    VIRTUAL_DEVICES.iter().any(|v| name.starts_with(v))
}

/// What a Mac has to capture with.
#[cfg(any(test, all(target_os = "macos", feature = "audio-backends")))]
#[derive(Debug, PartialEq)]
struct Found {
    device: Option<String>,
    /// Aggregate devices with inputs, which may have a virtual one in them.
    aggregates: Vec<String>,
}

#[cfg(any(test, all(target_os = "macos", feature = "audio-backends")))]
fn find_virtual(inputs: &[String], aggregates: &[String]) -> Found {
    Found {
        device: inputs.iter().find(|n| is_virtual_device(n)).cloned(),
        aggregates: inputs
            .iter()
            .filter(|n| aggregates.contains(n))
            .cloned()
            .collect(),
    }
}

#[cfg(any(test, all(target_os = "macos", feature = "audio-backends")))]
impl Found {
    fn status(&self) -> SystemAudio {
        if let Some(name) = &self.device {
            let guidance = format!(
                "Choose “{name}” as the output in System Settings → Sound: what plays there \
                 plays through Audio Ninja, and not on the Mac's own speakers. Choose another \
                 output for Audio Ninja itself."
            );
            return SystemAudio::ready(Method::VirtualDevice, name.clone(), guidance);
        }
        let mut guidance = String::from(
            "macOS only lets a virtual sound device capture what the Mac plays. Install one, \
             such as BlackHole (free), then choose it as the output in System Settings → Sound.",
        );
        if !self.aggregates.is_empty() {
            guidance += &format!(
                " If “{}” has such a device in it, play that input instead.",
                self.aggregates.join("” or “")
            );
        }
        SystemAudio::missing(guidance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn test_finds_a_virtual_device() {
        let found = find_virtual(&names(&["MacBook Pro Microphone", "BlackHole 2ch"]), &[]);
        assert_eq!(found.device.as_deref(), Some("BlackHole 2ch"));
        let status = found.status();
        assert!(status.available);
        assert_eq!(status.method, Some(Method::VirtualDevice));
        assert_eq!(status.device.as_deref(), Some("BlackHole 2ch"));
        assert!(status.guidance.contains("“BlackHole 2ch”"));
    }

    #[test]
    fn test_says_what_to_install_without_one() {
        let status = find_virtual(&names(&["MacBook Pro Microphone"]), &[]).status();
        assert!(!status.available);
        assert_eq!(status.device, None);
        assert!(status.guidance.contains("BlackHole"));
        assert!(!status.guidance.contains("in it"));
    }

    /// An aggregate device is only suggested: it may be two microphones. One
    /// without inputs is of no use.
    #[test]
    fn test_mentions_aggregate_devices() {
        let inputs = names(&["MacBook Pro Microphone", "Desk"]);
        let status = find_virtual(&inputs, &names(&["Desk", "Both speakers"])).status();
        assert!(!status.available);
        assert!(status.guidance.contains("“Desk”"), "{}", status.guidance);
        assert!(!status.guidance.contains("Both speakers"));
    }

    #[test]
    fn test_both_names_mean_system_audio() {
        assert!(is_system("system"));
        assert!(is_system(DEVICE_NAME));
        assert!(!is_system("Monitor of Speakers"));
    }

    /// Asks the real system; build machines may have no sound at all.
    #[test]
    fn test_asking_the_system_does_not_fail() {
        let status = status();
        assert!(!status.guidance.is_empty());
        assert_eq!(status.available, status.device.is_some());
        assert_eq!(status.available, status.method.is_some());
        for m in monitors() {
            assert_eq!(m.device_type, "monitor");
        }
    }
}
