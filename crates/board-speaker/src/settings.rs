// SPDX-License-Identifier: Apache-2.0

//! What the setup page asks for, and the board keeps.

use audio_ninja_proto::speaker_proto::valid_id;
use serde::{Deserialize, Serialize};

/// The daemon's speaker port unless an address names another.
pub const DEFAULT_PORT: u16 = 4850;
const MAX_NAME: usize = 64;

/// The pins that an I2S DAC or amplifier is wired to, by GPIO number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pins {
    /// The bit clock: BCLK, BCK, SCK.
    pub bclk: u8,
    /// Left or right: LRC, LRCK, WS.
    pub ws: u8,
    /// The sound: DIN, SD.
    pub data: u8,
}

/// What differs between the chips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: &'static str,
    pub pins: Pins,
    /// Pins that are free on common boards and can put something out.
    free: &'static [u8],
}

/// Not here: 0 and 46 (input only or read at start), 3 and 45 (read at start), 19 and 20 (USB), 26 to 32 (the flash
/// memory), 33 to 37 (fast memory on many boards), 43 and 44 (the serial port).
pub const ESP32_S3: Chip = Chip {
    name: "ESP32-S3",
    pins: Pins {
        bclk: 5,
        ws: 6,
        data: 7,
    },
    free: &[
        1, 2, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 21, 38, 39, 40, 41, 42, 47, 48,
    ],
};

/// Not here: 0, 2, 5, 12 and 15 (read at start), 1 and 3 (the serial port), 6 to 11 (the flash memory), 34 to 39
/// (input only).
pub const ESP32: Chip = Chip {
    name: "ESP32",
    pins: Pins {
        bclk: 26,
        ws: 25,
        data: 22,
    },
    free: &[4, 13, 14, 16, 17, 18, 19, 21, 22, 23, 25, 26, 27, 32, 33],
};

/// What the speaker plays.
pub const ONE_SPEAKER: &str = "";
pub const STEREO: &str = "stereo_zone";

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub wifi_name: String,
    /// Empty for a Wi-Fi without one.
    pub wifi_password: String,
    /// Shown in the app. Empty: the id.
    pub name: String,
    /// The daemon as `ADDRESS` or `ADDRESS:PORT`. Empty: look for it.
    pub server: String,
    /// [`ONE_SPEAKER`] or [`STEREO`].
    pub plays: String,
    pub pins: Pins,
}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("wifi_name", &self.wifi_name)
            .field("name", &self.name)
            .field("server", &self.server)
            .field("plays", &self.plays)
            .field("pins", &self.pins)
            .finish_non_exhaustive()
    }
}

impl Settings {
    /// Of a board that nobody has set up.
    pub fn new(chip: &Chip) -> Self {
        Self {
            wifi_name: String::new(),
            wifi_password: String::new(),
            name: String::new(),
            server: String::new(),
            plays: ONE_SPEAKER.into(),
            pins: chip.pins,
        }
    }

    pub fn to_json(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("settings serialise")
    }

    /// What was kept, if it is whole and makes sense on this chip.
    pub fn from_json(kept: &[u8], chip: &Chip) -> Option<Self> {
        let kept: Self = serde_json::from_slice(kept).ok()?;
        kept.problems(chip).is_empty().then_some(kept)
    }

    /// The mode to ask the daemon for.
    pub fn mode(&self) -> Option<&str> {
        (self.plays != ONE_SPEAKER).then_some(self.plays.as_str())
    }

    /// Where the daemon is, if that was given: a host, and the port.
    pub fn server(&self) -> Option<(&str, u16)> {
        match self.server.split_once(':') {
            _ if self.server.is_empty() => None,
            Some((host, port)) => Some((host, port.parse().ok()?)),
            None => Some((&self.server, DEFAULT_PORT)),
        }
    }

    /// Take in the fields of the form. An empty password keeps the saved one, as long as the Wi-Fi is the same.
    pub fn take(&mut self, fields: &[(String, String)]) {
        let was = self.wifi_name.clone();
        let mut password = None;
        for (key, value) in fields {
            let pin = || value.trim().parse().unwrap_or(u8::MAX);
            match key.as_str() {
                "wifi_name" => self.wifi_name = value.clone(),
                "wifi_password" => password = Some(value.clone()),
                "name" => self.name = value.trim().into(),
                "server" => self.server = value.trim().into(),
                "plays" => self.plays = value.clone(),
                "bclk" => self.pins.bclk = pin(),
                "ws" => self.pins.ws = pin(),
                "data" => self.pins.data = pin(),
                _ => {}
            }
        }
        if let Some(password) = password.filter(|p| !p.is_empty() || was != self.wifi_name) {
            self.wifi_password = password;
        }
    }

    /// What is wrong, in words for the page.
    pub fn problems(&self, chip: &Chip) -> Vec<String> {
        let mut wrong = Vec::new();
        if !(1..=32).contains(&self.wifi_name.len()) {
            wrong.push("Choose your Wi-Fi.".into());
        }
        let password = &self.wifi_password;
        let good =
            password.is_empty() || ((8..=63).contains(&password.len()) && password.is_ascii());
        if !good {
            wrong.push("A Wi-Fi password has 8 to 63 letters, digits and signs.".into());
        }
        if self.name.len() > MAX_NAME {
            wrong.push("The name of the speaker is too long.".into());
        }
        let host = |h: &str| !h.is_empty() && valid_id(h);
        if !self.server.is_empty() && !self.server().is_some_and(|(h, port)| host(h) && port > 0) {
            wrong.push("The address of Audio Ninja looks like 192.168.1.20.".into());
        }
        if ![ONE_SPEAKER, STEREO].contains(&self.plays.as_str()) {
            wrong.push("Choose what it plays.".into());
        }
        let Pins { bclk, ws, data } = self.pins;
        for (label, pin) in [("BCLK", bclk), ("LRC", ws), ("DIN", data)] {
            if !chip.free.contains(&pin) {
                let free: Vec<String> = chip.free.iter().map(u8::to_string).collect();
                wrong.push(format!(
                    "{label} can't be on that pin of an {}. Free are {}.",
                    chip.name,
                    free.join(", ")
                ));
            }
        }
        if bclk == ws || ws == data || bclk == data {
            wrong.push("BCLK, LRC and DIN need a pin each.".into());
        }
        wrong
    }
}

/// The id that the daemon knows the speaker by: from the board's own address, so that it stays the same whatever the
/// speaker is called.
pub fn id(mac: [u8; 6]) -> String {
    format!("esp32-{:02x}{:02x}{:02x}", mac[3], mac[4], mac[5])
}

/// A password for the setup Wi-Fi from 10 random bytes, without letters that look alike.
pub fn password(random: [u8; 10]) -> String {
    const LETTERS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz23456789z";
    random
        .iter()
        .map(|b| char::from(LETTERS[usize::from(b % 32)]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(f: &[(&str, &str)]) -> Vec<(String, String)> {
        f.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn good() -> Settings {
        let mut s = Settings::new(&ESP32_S3);
        s.take(&fields(&[
            ("wifi_name", "Home"),
            ("wifi_password", "correct horse"),
        ]));
        s
    }

    #[test]
    fn test_from_the_form_and_kept() {
        let mut s = good();
        assert_eq!(s.problems(&ESP32_S3), [""; 0]);
        assert_eq!((s.mode(), s.server()), (None, None));
        s.take(&fields(&[
            ("name", " Living room left "),
            ("server", "192.168.1.20"),
            ("plays", STEREO),
            ("bclk", "15"),
            ("wifi_password", ""),
            ("wifi_name", "Home"),
            ("surprise", "x"),
        ]));
        assert_eq!(s.problems(&ESP32_S3), [""; 0]);
        assert_eq!(s.name, "Living room left");
        assert_eq!(s.wifi_password, "correct horse", "kept");
        assert_eq!(
            (s.mode(), s.server()),
            (Some(STEREO), Some(("192.168.1.20", 4850)))
        );
        assert_eq!(
            s.pins,
            Pins {
                bclk: 15,
                ws: 6,
                data: 7
            }
        );
        assert_eq!(
            Settings::from_json(&s.to_json(), &ESP32_S3).as_ref(),
            Some(&s)
        );
        assert!(!format!("{s:?}").contains("horse"), "not in the log");

        // Another Wi-Fi doesn't get the password of this one.
        s.take(&fields(&[("wifi_name", "Café"), ("wifi_password", "")]));
        assert_eq!(s.wifi_password, "");
    }

    #[test]
    fn test_says_what_is_wrong() {
        for (key, value, says) in [
            ("wifi_name", "", "Choose your Wi-Fi"),
            ("wifi_password", "short", "8 to 63"),
            ("server", "my server", "192.168.1.20"),
            ("server", "den:x", "192.168.1.20"),
            ("plays", "binaural", "what it plays"),
            ("bclk", "27", "BCLK can't be on that pin of an ESP32-S3"),
            ("ws", "", "LRC can't"),
            ("data", "5", "a pin each"),
        ] {
            let mut s = good();
            s.take(&fields(&[(key, value)]));
            let wrong = s.problems(&ESP32_S3).join(" ");
            assert!(wrong.contains(says), "{key}={value}: {wrong}");
        }
        assert_eq!(good().problems(&ESP32).len(), 3, "the pins of another chip");
        assert!(Settings::from_json(b"{}", &ESP32).is_none());
        for chip in [ESP32, ESP32_S3] {
            let mut s = Settings::new(&chip);
            s.wifi_name = "Home".into();
            assert_eq!(s.problems(&chip), [""; 0]);
        }
    }

    #[test]
    fn test_id_and_password() {
        let id = id([1, 2, 3, 0xA0, 0xB, 0xFF]);
        assert_eq!(id, "esp32-a00bff");
        assert!(valid_id(&id));
        let p = password([0, 31, 32, 255, 7, 8, 9, 10, 11, 12]);
        assert_eq!(p.len(), 10);
        assert!(p.bytes().all(|b| b.is_ascii_alphanumeric()));
    }
}
