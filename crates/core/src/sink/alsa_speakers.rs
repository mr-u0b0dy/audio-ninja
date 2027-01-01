// SPDX-License-Identifier: Apache-2.0

//! What ALSA tells about the speakers behind a device: how many there are
//! and which channel is whose. cpal passes on neither.
//!
//! `default` and other devices of a sound server take any number of channels,
//! whatever plays them, so for those the server is asked.

use std::collections::hash_map::{Entry, HashMap};
use std::sync::Mutex;

use alsa::device_name::HintIter;
use alsa::pcm::{ChmapType, PCM};
use alsa::Direction;

use super::ChannelOrder;
use crate::system_audio;

/// What is known about one device's speakers.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Speakers {
    pub order: ChannelOrder,
    /// How many there are, where something tells.
    pub count: Option<usize>,
}

/// Sound cards seen before, by device name. What they have does not change,
/// and a card that is in use cannot be asked again.
static CARDS: Mutex<Option<HashMap<String, Speakers>>> = Mutex::new(None);

/// Devices that belong to a sound card name it.
fn is_card(name: &str) -> bool {
    name.contains("CARD=")
}

/// Ask the sound cards that are new. Has to run while cpal holds no device
/// open: most cards open only once.
pub(super) fn look_at_cards() {
    let mut cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
    let cards = cards.get_or_insert_with(HashMap::new);
    for name in listed().into_iter().filter(|n| is_card(n)) {
        if let Entry::Vacant(new) = cards.entry(name) {
            if let Some(speakers) = ask(new.key()) {
                new.insert(speakers);
            }
        }
    }
}

/// The speakers of the device cpal calls `name`.
pub(super) fn of(name: &str) -> Speakers {
    if is_card(name) {
        let cards = CARDS.lock().unwrap_or_else(|e| e.into_inner());
        return cards
            .as_ref()
            .and_then(|c| c.get(name).copied())
            .unwrap_or_default();
    }
    ask(name).unwrap_or_default()
}

/// "ALSA <-> PulseAudio PCM I/O Plugin", also as the slave of another one. Its
/// info has only the name it was opened by.
fn is_the_sound_server(pcm: &PCM) -> Option<bool> {
    let mut dump = alsa::Output::buffer_open().ok()?;
    pcm.dump(&mut dump).ok()?;
    let plugin = dump.to_string();
    Some(plugin.contains("PulseAudio") || plugin.contains("PipeWire"))
}

/// The devices that play on whatever the sound server plays on. No sound card is
/// opened to find them.
pub(crate) fn of_the_sound_server() -> Vec<String> {
    let usual = |name: &String| matches!(name.as_str(), "pipewire" | "pulse");
    let mut names = vec!["default".to_string()];
    names.extend(listed().into_iter().filter(usual));
    let server = |name: &String| {
        let pcm = PCM::new(name, Direction::Playback, true).ok();
        pcm.and_then(|p| is_the_sound_server(&p)) == Some(true)
    };
    names.into_iter().filter(server).collect()
}

/// BlueALSA's devices: each is a Bluetooth device, with its address in the name.
pub(crate) fn bluealsa() -> Vec<String> {
    let bluealsa = |name: &String| name.starts_with("bluealsa:");
    listed().into_iter().filter(bluealsa).collect()
}

/// The names of all devices that play, as ALSA lists them.
fn listed() -> Vec<String> {
    let Ok(hints) = HintIter::new_str(None, "pcm") else {
        return Vec::new();
    };
    hints
        .filter(|h| h.direction != Some(Direction::Capture))
        .filter_map(|h| h.name)
        .collect()
}

fn ask(name: &str) -> Option<Speakers> {
    let pcm = PCM::new(name, Direction::Playback, true).ok()?;
    if is_the_sound_server(&pcm)? {
        return Some(Speakers {
            order: ChannelOrder::Alsa,
            count: system_audio::default_output_channels(),
        });
    }
    let maps: Vec<(bool, String)> = pcm
        .query_chmaps()
        .map(|(kind, map)| (matches!(kind, ChmapType::Fixed), map.to_string()))
        .collect();
    Some(from_maps(&maps))
}

/// `maps`: each channel map the device offers, such as "FL FR RL RR FC LFE",
/// and whether it is fixed. One that can be chosen starts in ALSA's order.
fn from_maps(maps: &[(bool, String)]) -> Speakers {
    let widest = maps
        .iter()
        .map(|(fixed, map)| (map.split_whitespace().collect::<Vec<_>>(), fixed))
        .max_by_key(|(map, _)| map.len());
    let Some((map, fixed)) = widest else {
        return Speakers::default();
    };
    let centre = map.iter().position(|p| *p == "FC");
    // An interface whose channels are just numbers keeps them.
    let order = match centre {
        Some(c) if c >= 4 => ChannelOrder::Alsa,
        Some(_) if !fixed => ChannelOrder::Alsa,
        _ => ChannelOrder::Wave,
    };
    Speakers {
        order,
        count: Some(map.len()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn maps(maps: &[(bool, &str)]) -> Speakers {
        let maps: Vec<_> = maps.iter().map(|(f, m)| (*f, m.to_string())).collect();
        from_maps(&maps)
    }

    #[test]
    fn test_the_order_comes_from_the_card() {
        let analog = maps(&[(true, "FL FR"), (true, "FL FR RL RR FC LFE")]);
        assert_eq!((analog.order, analog.count), (ChannelOrder::Alsa, Some(6)));
        // USB cards have the order of WAVE files.
        let usb = maps(&[(true, "FL FR FC LFE RL RR")]);
        assert_eq!((usb.order, usb.count), (ChannelOrder::Wave, Some(6)));
        // HDMI offers many, and starts in ALSA's.
        let hdmi = maps(&[(false, "FL FR"), (false, "FL FR FC LFE RL RR SL SR")]);
        assert_eq!((hdmi.order, hdmi.count), (ChannelOrder::Alsa, Some(8)));
    }

    #[test]
    fn test_numbered_channels_stay_in_order() {
        let interface = maps(&[(true, "UNKNOWN UNKNOWN UNKNOWN UNKNOWN UNKNOWN UNKNOWN")]);
        assert_eq!(interface.order, ChannelOrder::Wave);
        assert_eq!(maps(&[]), Speakers::default());
        assert_eq!(of("no such device"), Speakers::default());
    }

    /// Runs the system calls; build machines have no sound card.
    #[test]
    fn test_looking_at_the_cards_does_not_fail() {
        look_at_cards();
        look_at_cards();
    }
}
