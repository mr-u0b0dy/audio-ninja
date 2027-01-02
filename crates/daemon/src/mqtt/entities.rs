// SPDX-License-Identifier: Apache-2.0

//! What Home Assistant is shown: the topics, the discovery message, the
//! state of each entity, and what its commands mean. Nothing here talks to
//! the broker.
//!
//! Home Assistant's MQTT discovery has no media player, so the player is a
//! set of entities: a sensor for the state, buttons, a number for the volume
//! and a select for the source. The state sensor carries the same as
//! attributes, named as a media player's, for a Universal media player to use.

use std::collections::BTreeMap;

use audio_ninja::receiver::synced::db_to_percent;
use serde_json::{json, Map, Value};

use crate::audio_engine::{EngineSnapshot, PlayState};
use crate::now_playing::NowPlaying;
use crate::queue::Repeat;
use crate::receivers::ReceiversView;

/// The source that plays the queue.
pub const QUEUE_SOURCE: &str = "Play queue";
/// What Home Assistant takes as "unknown".
const UNKNOWN: &str = "None";
/// Home Assistant refuses the whole message if this is not a URL.
const PROJECT_URL: &str = "https://github.com/mr-u0b0dy/audio-ninja";
/// Longest state Home Assistant accepts, in characters.
const MAX_STATE: usize = 255;
/// Named as a media player's.
const REPEATS: [Repeat; 3] = [Repeat::Off, Repeat::All, Repeat::One];
/// Most live inputs offered as sources.
const MAX_INPUTS: usize = 64;

/// The topics under the base topic.
#[derive(Clone, Debug, PartialEq)]
pub struct Topics {
    base: String,
}

impl Topics {
    pub fn new(base: &str) -> Self {
        Self { base: base.into() }
    }

    pub fn at(&self, rest: &str) -> String {
        format!("{}/{rest}", self.base)
    }

    /// `online`, or `offline`, which the broker sets when it loses the daemon.
    pub fn availability(&self) -> String {
        self.at("availability")
    }

    /// The picture itself, or nothing.
    pub fn cover(&self) -> String {
        self.at("cover")
    }

    /// Whether there is one.
    pub fn cover_availability(&self) -> String {
        self.at("cover/availability")
    }

    /// Everything a command can arrive on.
    pub fn command_filters(&self) -> [String; 2] {
        [self.at("+/set"), self.at("receivers/+/set")]
    }

    /// The command `payload` on `topic` stands for. `None` for a topic that
    /// is not a command's.
    pub fn command(&self, topic: &str, payload: &[u8]) -> Option<Result<Command, String>> {
        let name = topic
            .strip_prefix(&self.base)?
            .strip_prefix('/')?
            .strip_suffix("/set")?;
        let bad = |what: &str| format!("{what} expected on {topic}");
        let Ok(text) = std::str::from_utf8(payload).map(str::trim) else {
            return Some(Err(bad("text")));
        };
        let receiver = name.strip_prefix("receivers/");
        Some(match (name, receiver) {
            ("transport", _) => match text {
                "play" => Ok(Command::Play),
                "pause" => Ok(Command::Pause),
                "stop" => Ok(Command::Stop),
                _ => Err(bad("play, pause or stop")),
            },
            ("volume", _) => match text.parse::<f32>() {
                Ok(v) if (0.0..=100.0).contains(&v) => Ok(Command::Volume(v.round() as u8)),
                _ => Err(bad("0 to 100")),
            },
            ("source", _) if !text.is_empty() => Ok(Command::Source(text.into())),
            ("source", _) => Err(bad("a source")),
            ("shuffle", _) => match text {
                "ON" => Ok(Command::Shuffle(true)),
                "OFF" => Ok(Command::Shuffle(false)),
                _ => Err(bad("ON or OFF")),
            },
            ("repeat", _) => REPEATS
                .into_iter()
                .find(|r| r.name() == text)
                .map(Command::Repeat)
                .ok_or_else(|| bad("off, all or one")),
            (_, Some(id)) => match text {
                "ON" => Ok(Command::Receiver(id.into(), true)),
                "OFF" => Ok(Command::Receiver(id.into(), false)),
                _ => Err(bad("ON or OFF")),
            },
            _ => return None,
        })
    }
}

/// Something Home Assistant, or anyone on the broker, asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Play,
    Pause,
    Stop,
    /// 0 to 100.
    Volume(u8),
    /// [`QUEUE_SOURCE`], or the name of a live input.
    Source(String),
    /// Mix the queue, or give it its order back.
    Shuffle(bool),
    Repeat(Repeat),
    /// Turn this receiver on or off.
    Receiver(String, bool),
}

/// The sources offered: the queue, then the live inputs.
pub fn sources(inputs: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out = vec![QUEUE_SOURCE.to_string()];
    for name in inputs {
        let fits = !name.trim().is_empty() && name.chars().count() <= MAX_STATE;
        if fits && name != UNKNOWN && !out.contains(&name) && out.len() <= MAX_INPUTS {
            out.push(name);
        }
    }
    out
}

/// What the entities are made from.
pub struct Now<'a> {
    pub snap: &'a EngineSnapshot,
    pub receivers: &'a ReceiversView,
    pub playing: &'a NowPlaying,
    /// The queue loaded what is loaded.
    pub from_queue: bool,
    /// The queue is mixed, and what repeats.
    pub mode: (bool, Repeat),
    pub sources: &'a [String],
}

impl Now<'_> {
    /// Where the audio comes from, in words.
    fn source(&self) -> Option<String> {
        let s = self.snap;
        if let Some(a) = &self.receivers.active {
            let r = self.receivers.receivers.iter().find(|r| r.id == a.receiver);
            return Some(r.map_or(a.receiver, |r| r.label).into());
        }
        if self.from_queue {
            return Some(QUEUE_SOURCE.into());
        }
        if let Some(l) = &s.live {
            return Some(l.device.chars().take(MAX_STATE).collect());
        }
        if s.stream.is_some() {
            return Some("Internet stream".into());
        }
        s.file.as_ref().map(|_| "File".into())
    }

    /// The payload of each state topic. The ones that Home Assistant keeps a
    /// history of and that never rest are in [`Now::measurements`].
    pub fn states(&self, t: &Topics) -> BTreeMap<String, String> {
        let state = match self.snap.state {
            PlayState::Playing => "playing",
            PlayState::Paused => "paused",
            PlayState::Stopped => "stopped",
        };
        let volume = db_to_percent(self.snap.processing.volume_db);
        let source = self.source();
        let chosen = source.as_ref().filter(|s| self.sources.contains(s));
        let NowPlaying {
            title,
            artist,
            album,
            ..
        } = self.playing;
        let text = |t: &Option<String>| match t {
            Some(t) if !t.is_empty() => t.chars().take(MAX_STATE).collect(),
            _ => UNKNOWN.to_string(),
        };
        let (shuffle, repeat) = self.mode;
        // Named as a media player's attributes.
        let attributes = json!({
            "media_title": title,
            "media_artist": artist,
            "media_album_name": album,
            "volume_level": f64::from(volume) / 100.0,
            "source": source,
            "source_list": self.sources,
            "shuffle": shuffle,
            "repeat": repeat,
        });
        let mut out = BTreeMap::from([
            (t.at("state"), state.to_string()),
            (t.at("attributes"), attributes.to_string()),
            (t.at("title"), text(title)),
            (t.at("artist"), text(artist)),
            (t.at("volume"), volume.to_string()),
            (t.at("shuffle"), if shuffle { "ON" } else { "OFF" }.into()),
            (t.at("repeat"), repeat.name().into()),
            (
                t.at("source"),
                chosen.cloned().unwrap_or_else(|| UNKNOWN.into()),
            ),
        ]);
        for r in &self.receivers.receivers {
            let on = if r.enabled { "ON" } else { "OFF" };
            out.insert(t.at(&format!("receivers/{}", r.id)), on.into());
        }
        out
    }

    /// The diagnostic sensors.
    pub fn measurements(&self, t: &Topics) -> BTreeMap<String, String> {
        let error = self.snap.timeline_error_ms.filter(|e| e.is_finite());
        BTreeMap::from([
            (
                t.at("sync_error_ms"),
                error.map_or(UNKNOWN.into(), |e| format!("{e:.2}")),
            ),
            (t.at("underruns"), self.snap.underruns.to_string()),
        ])
    }
}

/// The topic of the discovery message. `id` is this daemon's.
pub fn discovery_topic(prefix: &str, id: &str) -> String {
    format!("{prefix}/device/{id}/config")
}

/// One message that describes the device and all its entities.
pub fn discovery(t: &Topics, id: &str, sources: &[String], receivers: &ReceiversView) -> Value {
    let mut components = Map::new();
    let mut add = |key: &str, platform: &str, name: &str, rest: Value| {
        let mut c = json!({
            "platform": platform,
            "name": name,
            "unique_id": format!("{id}_{key}"),
        });
        if let (Some(c), Value::Object(rest)) = (c.as_object_mut(), rest) {
            c.extend(rest);
        }
        components.insert(key.into(), c);
    };

    add(
        "playback",
        "sensor",
        "Playback",
        json!({
            "device_class": "enum",
            "options": ["playing", "paused", "stopped"],
            "state_topic": t.at("state"),
            "json_attributes_topic": t.at("attributes"),
            "icon": "mdi:speaker-multiple",
        }),
    );
    for (key, name, icon) in [
        ("title", "Title", "mdi:music-note"),
        ("artist", "Artist", "mdi:account-music"),
    ] {
        let rest = json!({ "state_topic": t.at(key), "icon": icon });
        add(key, "sensor", name, rest);
    }
    // Without a cover the entity is unavailable: Home Assistant has no other
    // way to show no picture. Some covers are PNG or WebP. The type can't
    // follow the picture, and browsers go by what is in it.
    let available = |topic: String| json!({ "topic": topic });
    add(
        "cover",
        "image",
        "Cover",
        json!({
            "image_topic": t.cover(),
            "content_type": "image/jpeg",
            "availability": [available(t.availability()), available(t.cover_availability())],
            "availability_mode": "all",
        }),
    );
    for (key, name) in [("play", "Play"), ("pause", "Pause"), ("stop", "Stop")] {
        add(
            key,
            "button",
            name,
            json!({
                "command_topic": t.at("transport/set"),
                "payload_press": key,
                "icon": format!("mdi:{key}"),
            }),
        );
    }
    add(
        "volume",
        "number",
        "Volume",
        json!({
            "state_topic": t.at("volume"),
            "command_topic": t.at("volume/set"),
            "min": 0,
            "max": 100,
            "step": 1,
            "mode": "slider",
            "unit_of_measurement": "%",
            "icon": "mdi:volume-high",
        }),
    );
    add(
        "source",
        "select",
        "Source",
        json!({
            "state_topic": t.at("source"),
            "command_topic": t.at("source/set"),
            "options": sources,
            "icon": "mdi:import",
        }),
    );
    add(
        "shuffle",
        "switch",
        "Shuffle",
        json!({
            "state_topic": t.at("shuffle"),
            "command_topic": t.at("shuffle/set"),
            "icon": "mdi:shuffle-variant",
        }),
    );
    add(
        "repeat",
        "select",
        "Repeat",
        json!({
            "state_topic": t.at("repeat"),
            "command_topic": t.at("repeat/set"),
            "options": REPEATS,
            "icon": "mdi:repeat",
        }),
    );
    add(
        "sync_error",
        "sensor",
        "Sync error",
        json!({
            "device_class": "duration",
            "state_class": "measurement",
            "unit_of_measurement": "ms",
            "entity_category": "diagnostic",
            "state_topic": t.at("sync_error_ms"),
        }),
    );
    add(
        "underruns",
        "sensor",
        "Underruns",
        json!({
            "state_class": "total_increasing",
            "entity_category": "diagnostic",
            "state_topic": t.at("underruns"),
            "icon": "mdi:waveform",
        }),
    );
    for r in &receivers.receivers {
        let topic = t.at(&format!("receivers/{}", r.id));
        add(
            &format!("receiver_{}", r.id),
            "switch",
            &format!("{} receiver", r.label),
            json!({
                "state_topic": topic,
                "command_topic": format!("{topic}/set"),
                "entity_category": "config",
                "icon": "mdi:cast-audio",
            }),
        );
    }

    let version = env!("CARGO_PKG_VERSION");
    json!({
        "device": {
            "identifiers": [id],
            "name": "Audio Ninja",
            "manufacturer": "Audio Ninja",
            "model": "Audio Ninja",
            "sw_version": version,
        },
        "origin": {
            "name": "Audio Ninja",
            "sw_version": version,
            "support_url": PROJECT_URL,
        },
        "availability": [available(t.availability())],
        "qos": 1,
        "components": components,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::receivers::ReceiverHub;

    fn cmd(topic: &str, payload: &str) -> Option<Result<Command, String>> {
        Topics::new("home/den").command(topic, payload.as_bytes())
    }

    #[test]
    fn test_commands() {
        let ok = |t: &str, p: &str| cmd(t, p).unwrap().unwrap();
        assert_eq!(ok("home/den/transport/set", "play"), Command::Play);
        assert_eq!(ok("home/den/transport/set", "pause"), Command::Pause);
        assert_eq!(ok("home/den/transport/set", "stop"), Command::Stop);
        assert_eq!(ok("home/den/volume/set", "45"), Command::Volume(45));
        assert_eq!(ok("home/den/volume/set", "45.4"), Command::Volume(45));
        assert_eq!(
            ok("home/den/source/set", "Line In"),
            Command::Source("Line In".into())
        );
        assert_eq!(ok("home/den/shuffle/set", "ON"), Command::Shuffle(true));
        assert_eq!(
            ok("home/den/repeat/set", "one"),
            Command::Repeat(Repeat::One)
        );
        assert_eq!(
            ok("home/den/receivers/dlna/set", "ON"),
            Command::Receiver("dlna".into(), true)
        );
    }

    #[test]
    fn test_bad_commands_are_refused() {
        for (topic, payload) in [
            ("home/den/transport/set", "PLAY"),
            ("home/den/transport/set", ""),
            ("home/den/volume/set", "101"),
            ("home/den/volume/set", "-1"),
            ("home/den/volume/set", "NaN"),
            ("home/den/volume/set", "inf"),
            ("home/den/volume/set", "loud"),
            ("home/den/source/set", " "),
            ("home/den/shuffle/set", "true"),
            ("home/den/repeat/set", "ALL"),
            ("home/den/receivers/dlna/set", "on"),
        ] {
            assert!(cmd(topic, payload).unwrap().is_err(), "{topic} {payload:?}");
        }
        let binary = Topics::new("a").command("a/source/set", &[0xff, 0xfe]);
        assert!(binary.unwrap().is_err());
        for other in [
            "home/den/volume",
            "home/denx/volume/set",
            "x",
            "home/den/x/set",
        ] {
            assert_eq!(cmd(other, "1"), None, "{other}");
        }
    }

    #[test]
    fn test_sources_are_distinct_and_bounded() {
        let names = ["Line In", "Line In", " ", "None", QUEUE_SOURCE].map(String::from);
        assert_eq!(sources(names), [QUEUE_SOURCE, "Line In"]);
        assert_eq!(sources(vec!["x".repeat(256)]).len(), 1);
        assert_eq!(sources((0..500).map(|i| i.to_string())).len(), 65);
    }

    fn receivers(snap: &EngineSnapshot) -> ReceiversView {
        ReceiverHub::announced(false).view(snap)
    }

    #[test]
    fn test_states_when_nothing_is_loaded() {
        let snap = EngineSnapshot::default();
        let receivers = receivers(&snap);
        let playing = NowPlaying::default();
        let sources = sources(["Line In".to_string()]);
        let now = Now {
            snap: &snap,
            receivers: &receivers,
            playing: &playing,
            from_queue: false,
            mode: (false, Repeat::Off),
            sources: &sources,
        };
        let t = Topics::new("audio-ninja");
        let s = now.states(&t);
        assert_eq!(s["audio-ninja/state"], "stopped");
        assert_eq!(s["audio-ninja/volume"], "100");
        assert_eq!(s["audio-ninja/source"], "None");
        assert_eq!(s["audio-ninja/title"], "None");
        assert_eq!(s["audio-ninja/receivers/dlna"], "OFF");
        let a: Value = serde_json::from_str(&s["audio-ninja/attributes"]).unwrap();
        assert_eq!(a["source"], Value::Null);
        assert_eq!(a["source_list"], json!([QUEUE_SOURCE, "Line In"]));
        assert_eq!(a["volume_level"], 1.0);
        let m = now.measurements(&t);
        assert_eq!(m["audio-ninja/sync_error_ms"], "None");
        assert_eq!(m["audio-ninja/underruns"], "0");
    }

    #[test]
    fn test_a_source_that_cannot_be_chosen_is_named_only_in_the_attributes() {
        let snap = EngineSnapshot {
            file: Some("/music/a.flac".into()),
            timeline_error_ms: Some(-1.234),
            ..Default::default()
        };
        let receivers = receivers(&snap);
        let playing = NowPlaying {
            title: Some("a".into()),
            artist: Some("é".repeat(300)),
            ..Default::default()
        };
        let sources = sources([]);
        let mut now = Now {
            snap: &snap,
            receivers: &receivers,
            playing: &playing,
            from_queue: false,
            mode: (false, Repeat::Off),
            sources: &sources,
        };
        let t = Topics::new("a");
        let s = now.states(&t);
        assert_eq!(s["a/source"], "None");
        assert!(s["a/attributes"].contains("\"source\":\"File\""));
        assert!(!s["a/attributes"].contains("/music"), "no paths");
        assert_eq!(s["a/title"], "a");
        assert_eq!(s["a/artist"].chars().count(), 255);
        assert_eq!(now.measurements(&t)["a/sync_error_ms"], "-1.23");
        now.from_queue = true;
        now.mode = (true, Repeat::All);
        let s = now.states(&t);
        assert_eq!(s["a/source"], QUEUE_SOURCE);
        assert_eq!((&*s["a/shuffle"], &*s["a/repeat"]), ("ON", "all"));
        assert!(s["a/attributes"].contains("\"repeat\":\"all\",\"shuffle\":true"));
    }

    #[test]
    fn test_discovery_describes_every_state_and_command_topic() {
        let snap = EngineSnapshot::default();
        let receivers = receivers(&snap);
        let playing = NowPlaying::default();
        let sources = sources([]);
        let t = Topics::new("audio-ninja");
        let d = discovery(&t, "audio_ninja_1234", &sources, &receivers);
        assert_eq!(d["device"]["identifiers"][0], "audio_ninja_1234");
        assert_eq!(d["origin"]["name"], "Audio Ninja");
        let url = d["origin"]["support_url"].as_str().unwrap();
        assert!(url.starts_with("https://"), "{url:?}");
        assert_eq!(d["availability"][0]["topic"], "audio-ninja/availability");
        // What Home Assistant's documentation lists for MQTT discovery.
        // `media_player` is not in that list.
        let known = ["sensor", "button", "image", "number", "select", "switch"];
        let components = d["components"].as_object().unwrap();
        let mut ids = std::collections::HashSet::new();
        let mut state_topics = Vec::new();
        for (key, c) in components {
            assert!(known.contains(&c["platform"].as_str().unwrap()), "{key}");
            assert!(ids.insert(c["unique_id"].as_str().unwrap()), "{key}");
            state_topics.extend(c["state_topic"].as_str());
            state_topics.extend(c["json_attributes_topic"].as_str());
            if let Some(topic) = c["command_topic"].as_str() {
                assert!(
                    t.command(topic, b"").is_some() && topic.ends_with("/set"),
                    "{topic}"
                );
            }
        }
        let now = Now {
            snap: &snap,
            receivers: &receivers,
            playing: &playing,
            from_queue: false,
            mode: (false, Repeat::Off),
            sources: &sources,
        };
        let published: Vec<String> = now
            .states(&t)
            .into_keys()
            .chain(now.measurements(&t).into_keys())
            .collect();
        for topic in &published {
            assert!(state_topics.contains(&topic.as_str()), "{topic}");
        }
        assert_eq!(state_topics.len(), published.len());
        assert_eq!(components["source"]["options"], json!([QUEUE_SOURCE]));
        assert!(components.contains_key("receiver_sendspin"));
    }
}
