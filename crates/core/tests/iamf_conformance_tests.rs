// SPDX-License-Identifier: Apache-2.0

//! The AOM IAMF conformance vectors through the decoder and the player
//! (roadmap phase B4).
//!
//! The vectors are the `tests/` folder of libiamf at the version we vendor:
//! 333 streams, each with a description (`.textproto`), two MP4 versions and
//! reference renders for the layouts it was mixed for. They are several
//! gigabytes, so they are not in this repository and the test passes without
//! doing anything unless `IAMF_VECTORS` names a folder that has them:
//!
//! ```sh
//! crates/iamf-sys/scripts/fetch-vectors.sh /tmp/iamf-vectors
//! IAMF_VECTORS=/tmp/iamf-vectors CARGO_PROFILE_TEST_OPT_LEVEL=2 cargo test -p audio-ninja \
//!     --test iamf_conformance_tests -- --nocapture
//! ```
//!
//! Every reference render for speakers is compared twice:
//!
//! - **decoder**: libiamf as we build it, told to render that layout;
//! - **player**: [`FileDecoder`], which is what plays files, with the mix chosen
//!   and a room of that layout, and its channels placed on the speakers.
//!
//! The rule is that of AOM's own `run_decode_and_psnr_test.py`: the same rate,
//! channels and length, and a mean PSNR over the channels of at least 80 dB,
//! or 30 dB with a lossy codec. A channel without any error makes that mean
//! infinite and would hide a broken one next to it, so here it counts as
//! 100 dB and every channel has to reach a floor of its own.
//!
//! The player also has to play both MP4 versions exactly like the plain
//! stream, and to go on after a seek as if it had played up to there. Streams
//! that IAMF says must not play only have to do no harm.

#![cfg(feature = "iamf")]

use audio_ninja::decode::FileDecoder;
use audio_ninja::presets::layout_from_name;
use audio_ninja::spatial::{room_labels, PositionMap, Spread};
use audio_ninja_iamf::{decode_all, DecoderConfig, OutputRate, SoundSystem};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A parsed protobuf text message: the fields in order.
#[derive(Debug, Default)]
struct Message(Vec<(String, Value)>);

#[derive(Debug)]
enum Value {
    Scalar(String),
    Message(Message),
}

impl Message {
    /// Reads the text format as far as the vectors use it: `key: value`,
    /// `key { ... }`, lists, comments and adjacent strings.
    fn parse(text: &str) -> Self {
        let mut tokens = Vec::new();
        for line in text.lines() {
            let mut rest = line.trim_start();
            while let Some(c) = rest.chars().next() {
                let len = match c {
                    '#' => break,
                    '"' => rest[1..].find('"').map_or(rest.len(), |end| end + 2),
                    '{' | '}' | '[' | ']' | ':' | ',' | ';' => 1,
                    _ => rest
                        .find(|c: char| c.is_whitespace() || "{}[]:,;#\"".contains(c))
                        .unwrap_or(rest.len()),
                };
                tokens.push(&rest[..len]);
                rest = rest[len..].trim_start();
            }
        }
        Self::fields(&mut tokens.into_iter().peekable())
    }

    fn fields<'a>(tokens: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>) -> Self {
        let mut fields = Vec::new();
        let mut key = String::new();
        while let Some(token) = tokens.next() {
            match token {
                "}" => break,
                "{" => fields.push((key.clone(), Value::Message(Self::fields(tokens)))),
                "[" | "]" | "," | ";" | ":" => {}
                name if tokens.peek().is_some_and(|t| matches!(*t, ":" | "{" | "[")) => {
                    key = name.to_string();
                }
                value => {
                    let value = value.trim_matches('"').to_string();
                    fields.push((key.clone(), Value::Scalar(value)));
                }
            }
        }
        Self(fields)
    }

    fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a Message> {
        self.0.iter().filter_map(move |(k, v)| match v {
            Value::Message(m) if k == key => Some(m),
            _ => None,
        })
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.0.iter().find_map(|(k, v)| match v {
            Value::Scalar(s) if k == key => Some(s.as_str()),
            _ => None,
        })
    }
}

/// `sound_system` names in the descriptions, in the order of
/// [`SoundSystem::ALL`], and what the player calls them.
const SOUND_SYSTEMS: [(&str, &str); 15] = [
    ("SOUND_SYSTEM_A_0_2_0", "stereo"),
    ("SOUND_SYSTEM_B_0_5_0", "5.1"),
    ("SOUND_SYSTEM_C_2_5_0", "5.1.2"),
    ("SOUND_SYSTEM_D_4_5_0", "5.1.4"),
    ("SOUND_SYSTEM_E_4_5_1", "5.1.4.1"),
    ("SOUND_SYSTEM_F_3_7_0", "7.2.3"),
    ("SOUND_SYSTEM_G_4_9_0", "9.1.4-screen"),
    ("SOUND_SYSTEM_H_9_10_3", "22.2"),
    ("SOUND_SYSTEM_I_0_7_0", "7.1"),
    ("SOUND_SYSTEM_J_4_7_0", "7.1.4"),
    ("SOUND_SYSTEM_10_2_7_0", "7.1.2"),
    ("SOUND_SYSTEM_11_2_3_0", "3.1.2"),
    ("SOUND_SYSTEM_12_0_1_0", "mono"),
    ("SOUND_SYSTEM_13_6_9_0", "9.1.6"),
    ("SOUND_SYSTEM_14_5_7_4", "7.1.5.4"),
];

/// One reference render.
#[derive(Debug)]
struct Render {
    file: String,
    mix: u32,
    /// `None` for headphones: libiamf's binaural renderer is not built, and
    /// the engine's own sounds different by design.
    layout: Option<(SoundSystem, &'static str)>,
}

#[derive(Debug)]
struct Vector {
    name: String,
    should_decode: bool,
    codecs: Vec<String>,
    lossy: bool,
    renders: Vec<Render>,
}

impl Vector {
    fn read(dir: &Path, textproto: &Path) -> Self {
        let text = std::fs::read_to_string(textproto).unwrap();
        let root = Message::parse(&text);
        let meta = root.all("test_vector_metadata").next().unwrap();
        let name = meta.text("file_name_prefix").unwrap().to_string();
        let codecs: Vec<_> = root
            .all("codec_config_metadata")
            .flat_map(|c| c.all("codec_config"))
            .filter_map(|c| c.text("codec_id"))
            .map(|c| c.trim_start_matches("CODEC_ID_").to_string())
            .collect();
        let mut renders = Vec::new();
        for mix in root.all("mix_presentation_metadata") {
            let id = mix.text("mix_presentation_id").unwrap().parse().unwrap();
            for (s, sub_mix) in mix.all("sub_mixes").enumerate() {
                for (l, layout) in sub_mix.all("layouts").enumerate() {
                    let file = format!("{name}_rendered_id_{id}_sub_mix_{s}_layout_{l}.wav");
                    if !dir.join(&file).exists() {
                        continue;
                    }
                    let system = layout
                        .all("loudness_layout")
                        .flat_map(|l| l.all("ss_layout"))
                        .find_map(|l| l.text("sound_system"));
                    let at = SOUND_SYSTEMS.iter().position(|(n, _)| Some(*n) == system);
                    renders.push(Render {
                        file,
                        mix: id,
                        layout: at.map(|i| (SoundSystem::ALL[i], SOUND_SYSTEMS[i].1)),
                    });
                }
            }
        }
        Self {
            name,
            should_decode: meta.text("is_valid_to_decode") == Some("true"),
            lossy: codecs.iter().any(|c| c == "OPUS" || c == "AAC_LC"),
            codecs,
            renders,
        }
    }
}

/// PCM as whole numbers of `bits` bits, interleaved.
struct Pcm {
    bits: u16,
    rate: u32,
    channels: usize,
    samples: Vec<i32>,
}

impl Pcm {
    fn reference(path: &Path) -> Self {
        let mut wav = hound::WavReader::open(path).unwrap();
        let spec = wav.spec();
        Self {
            bits: spec.bits_per_sample,
            rate: spec.sample_rate,
            channels: usize::from(spec.channels),
            samples: wav.samples::<i32>().map(Result::unwrap).collect(),
        }
    }

    /// PSNR of each channel in dB, computed as `dsp_utils.py` does.
    fn psnr(&self, reference: &Pcm) -> Result<Vec<f64>, String> {
        let shape = |p: &Pcm| (p.rate, p.channels, p.samples.len() / p.channels);
        if shape(self) != shape(reference) {
            return Err(format!(
                "rate, channels, frames {:?} instead of {:?}",
                shape(self),
                shape(reference)
            ));
        }
        let peak = 2f64.powi(i32::from(reference.bits)) - 1.0;
        let frames = (self.samples.len() / self.channels) as f64;
        let mut errors = vec![0f64; self.channels];
        for (i, (a, b)) in self.samples.iter().zip(&reference.samples).enumerate() {
            errors[i % self.channels] += (f64::from(*a) - f64::from(*b)).powi(2);
        }
        Ok(errors
            .iter()
            .map(|e| 10.0 * (peak * peak * frames / e).log10())
            .collect())
    }

    /// Whether this is the reference, by the rule above; the PSNR of the
    /// worst channel if so.
    fn matches(&self, reference: &Pcm, lossy: bool) -> Result<f64, String> {
        let channels = self.psnr(reference)?;
        let mean = channels.iter().map(|c| c.min(100.0)).sum::<f64>() / channels.len() as f64;
        let worst = channels.iter().copied().fold(f64::INFINITY, f64::min);
        let (wanted, floor) = if lossy { (30.0, 30.0) } else { (80.0, 60.0) };
        if mean >= wanted && worst >= floor {
            Ok(worst)
        } else {
            Err(format!("{mean:.1} dB, one channel {worst:.1} dB"))
        }
    }
}

/// libiamf as we build it, rendering to `layout`.
fn decoder(bytes: &[u8], mix: u32, layout: SoundSystem, reference: &Pcm) -> Result<Pcm, String> {
    let config = DecoderConfig {
        layout,
        sample_rate: OutputRate::Hz(reference.rate),
        mix_presentation_id: Some(mix.into()),
        peak_limiter_db: None,
        ..DecoderConfig::default()
    };
    let (channels, samples) = if reference.bits == 16 {
        let s = decode_all::<i16>(bytes, &config).map_err(|e| e.to_string())?;
        (s.channels, s.samples.into_iter().map(i32::from).collect())
    } else {
        let s = decode_all::<i32>(bytes, &config).map_err(|e| e.to_string())?;
        let shift = 32 - reference.bits;
        (s.channels, s.samples.iter().map(|s| s >> shift).collect())
    };
    Ok(Pcm {
        bits: reference.bits,
        rate: reference.rate,
        channels,
        samples,
    })
}

/// The whole file from the start, checked against the announced length.
fn read_all(dec: &mut FileDecoder, bits: u16) -> Result<Pcm, String> {
    let pcm = drain(dec, bits)?;
    let frames = pcm.samples.len() / pcm.channels;
    match dec.info().total_frames {
        Some(n) if n == frames as u64 => Ok(pcm),
        n => Err(format!("{frames} frames, {n:?} announced")),
    }
}

/// Everything `dec` has left, as `bits`-bit PCM.
fn drain(dec: &mut FileDecoder, bits: u16) -> Result<Pcm, String> {
    let scale = 2f32.powi(i32::from(bits) - 1);
    let mut samples = Vec::new();
    while let Some(block) = dec.read_block(1024).map_err(|e| e.to_string())? {
        for i in 0..block.channels[0].len() {
            // Through f64: f32 cannot hold the largest 24- and 32-bit values.
            let sample = |c: &Vec<f32>| {
                (f64::from(c[i] * scale).round()).clamp(-f64::from(scale), f64::from(scale) - 1.0)
                    as i32
            };
            samples.extend(block.channels.iter().map(sample));
        }
    }
    let info = dec.info();
    Ok(Pcm {
        bits,
        rate: info.sample_rate,
        channels: info.channels,
        samples,
    })
}

/// What the speakers of a room with the reference's layout play, in the
/// reference's channel order.
fn player(path: &Path, mix: u32, name: &str, bits: u16) -> Result<Pcm, String> {
    let mut dec = FileDecoder::open(path).map_err(|e| e.to_string())?;
    dec.set_mix(mix).map_err(|e| e.to_string())?;
    let room = layout_from_name(name).unwrap().speakers;
    dec.set_room(&room, false).map_err(|e| e.to_string())?;
    let info = dec.info().clone();
    let decoded = info.iamf.unwrap().layout;
    let mut pcm = read_all(&mut dec, bits)?;
    let map = PositionMap::new(&info.channel_labels, &room, Spread::Front);
    let order: Vec<usize> = if decoded == name {
        let labels = room_labels(&room);
        let speaker = |l| labels.iter().position(|r| r == l).unwrap();
        info.channel_labels.iter().map(speaker).collect()
    } else {
        // Only right where the room's order is the reference's, as in stereo.
        (0..room.len()).collect()
    };
    let limit = 2f32.powi(i32::from(bits) - 1);
    pcm.samples = pcm
        .samples
        .chunks_exact(pcm.channels)
        .flat_map(|frame| {
            let map = &map;
            order.iter().map(move |&out| {
                let sum: f64 = frame
                    .iter()
                    .enumerate()
                    .map(|(i, s)| f64::from(*s) * f64::from(map.gain(i, out)))
                    .sum();
                sum.round().clamp(-f64::from(limit), f64::from(limit) - 1.0) as i32
            })
        })
        .collect();
    pcm.channels = room.len();
    Ok(pcm)
}

/// Seeks into the file and compares what follows with playing it through.
fn seeks(path: &Path, lossy: bool) -> Result<f64, String> {
    let bits = 16;
    let mut dec = FileDecoder::open(path).map_err(|e| e.to_string())?;
    let mut whole = read_all(&mut dec, bits)?;
    let frames = whole.samples.len() / whole.channels;
    let target = frames * 5 / 8;
    dec.seek(target as u64).map_err(|e| e.to_string())?;
    let tail = drain(&mut dec, bits)?;
    whole.samples.drain(..target * whole.channels);
    tail.matches(&whole, lossy)
}

fn play_through(path: &Path) -> Result<Vec<i32>, String> {
    let mut dec = FileDecoder::open(path).map_err(|e| e.to_string())?;
    read_all(&mut dec, 24).map(|p| p.samples)
}

/// What was compared, over all vectors.
#[derive(Debug, Default, PartialEq)]
struct Totals {
    /// Streams that should play.
    should_play: usize,
    /// Those refused because they have AAC audio.
    refused_aac: usize,
    /// Those that match every reference render they have for speakers.
    matching: usize,
    /// Those that play, with only headphone renders to compare with.
    headphones_only: usize,
    /// Those with anything wrong.
    wrong: usize,
    /// Reference renders that match, in the decoder and in the player.
    renders: usize,
    /// Streams that need not play, and those of them that do.
    invalid: usize,
    invalid_played: usize,
}

impl Totals {
    fn add(&mut self, other: &Self) {
        self.should_play += other.should_play;
        self.refused_aac += other.refused_aac;
        self.matching += other.matching;
        self.headphones_only += other.headphones_only;
        self.wrong += other.wrong;
        self.renders += other.renders;
        self.invalid += other.invalid;
        self.invalid_played += other.invalid_played;
    }
}

/// Mixes with more audio elements than their profile allows. IAMF has
/// players ignore them; AOM's test leaves them out too.
const TOO_BIG: [(&str, u32); 2] = [("test_000710", 42), ("test_000711", 42)];

/// Checks one vector, adds it up and returns what is wrong with it.
fn check(dir: &Path, vector: &Vector, totals: &mut Totals) -> Vec<String> {
    let name = &vector.name;
    let path = dir.join(format!("{name}.iamf"));
    let mp4s = ["s", "f"].map(|kind| dir.join(format!("{name}_{kind}.mp4")));
    let codecs = vector.codecs.join("+");

    if !vector.should_decode {
        totals.invalid += 1;
        let played = play_through(&path);
        let _ = seeks(&path, vector.lossy);
        for mp4 in &mp4s {
            let _ = play_through(mp4);
        }
        totals.invalid_played += usize::from(played.is_ok());
        let what = played.map_or_else(|e| e, |_| "plays".into());
        println!("{name}  {codecs}  need not play: {what}");
        return Vec::new();
    }
    totals.should_play += 1;

    if codecs.contains("AAC") {
        let error = |p| FileDecoder::open(p).err().map(|e| e.to_string());
        let refused = |p| error(p).is_some_and(|e| e.contains("AAC-LC"));
        if !refused(&path) || !mp4s.iter().all(|p| refused(p)) {
            totals.wrong += 1;
            return vec!["AAC is not refused as such".into()];
        }
        totals.refused_aac += 1;
        println!("{name}  {codecs}  refused");
        return Vec::new();
    }

    let mut wrong = Vec::new();
    let mut compared = 0;
    let mut worst = f64::INFINITY;
    let bytes = std::fs::read(&path).unwrap();
    for r in &vector.renders {
        let Some((layout, room)) = r.layout else {
            continue;
        };
        let reference = Pcm::reference(&dir.join(&r.file));
        let player = player(&path, r.mix, room, reference.bits);
        if TOO_BIG.contains(&(name.as_str(), r.mix)) {
            if player.is_ok() {
                wrong.push(format!("mix {} should be ignored", r.mix));
            }
            continue;
        }
        compared += 1;
        let decoder = decoder(&bytes, r.mix, layout, &reference);
        let mut both = true;
        for (who, got) in [("decoder", decoder), ("player", player)] {
            match got.and_then(|p| p.matches(&reference, vector.lossy)) {
                Ok(db) => worst = worst.min(db),
                Err(e) => {
                    both = false;
                    wrong.push(format!("mix {} on {room}, {who}: {e}", r.mix));
                }
            }
        }
        totals.renders += usize::from(both);
    }

    let plain = play_through(&path);
    if let Err(e) = &plain {
        wrong.push(format!("does not play: {e}"));
    }
    for mp4 in &mp4s {
        if play_through(mp4) != plain {
            wrong.push(format!("{} plays differently", mp4.display()));
        }
    }
    for file in mp4s.iter().chain([&path]) {
        if let Err(e) = seeks(file, vector.lossy) {
            wrong.push(format!("{} after a seek: {e}", file.display()));
        }
    }

    if !wrong.is_empty() {
        totals.wrong += 1;
    } else if compared == 0 {
        totals.headphones_only += 1;
        println!("{name}  {codecs}  plays; only headphone renders to compare with");
    } else {
        totals.matching += 1;
        println!("{name}  {codecs}  {compared} renders match, worst channel {worst:.0} dB");
    }
    wrong
}

#[test]
fn official_vectors_play_as_the_reference() {
    let Some(dir) = std::env::var_os("IAMF_VECTORS").map(PathBuf::from) else {
        eprintln!("IAMF_VECTORS is not set: nothing compared");
        return;
    };
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "textproto"))
        .collect();
    files.sort();

    let next = AtomicUsize::new(0);
    let totals = Mutex::new(Totals::default());
    let wrong = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, usize::from) {
            s.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let vector = Vector::read(&dir, file);
                    let mut t = Totals::default();
                    let found = check(&dir, &vector, &mut t);
                    totals.lock().unwrap().add(&t);
                    let found = found.iter().map(|e| format!("{}: {e}", vector.name));
                    wrong.lock().unwrap().extend(found);
                }
            });
        }
    });
    let totals = totals.into_inner().unwrap();
    let mut wrong = wrong.into_inner().unwrap();
    wrong.sort();
    println!("{totals:#?}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The figures in docs-site/src/content/docs/processing/iamf.md. They also show that
    // nothing was missing from the folder.
    assert_eq!(
        totals,
        Totals {
            should_play: 315,
            refused_aac: 6,
            matching: 298,
            headphones_only: 11,
            wrong: 0,
            renders: 524,
            invalid: 18,
            invalid_played: 8,
        }
    );
}
