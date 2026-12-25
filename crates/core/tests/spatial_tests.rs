// SPDX-License-Identifier: Apache-2.0

//! Content rendered by position (roadmap L3): any content layout on any
//! room, with each channel's energy kept and matching positions untouched.

use audio_ninja::decode::FileDecoder;
use audio_ninja::layout::Label;
use audio_ninja::mapping::{layout_from_name, PRESET_NAMES};
use audio_ninja::spatial::{
    auto_channels, labels_for_count, room_labels, speaker_at, speakers_for_count, PositionMap,
    Spread, CONTENT_22_2,
};
use audio_ninja::{AudioBlock, SpeakerDescriptor, SpeakerKind};

fn label(text: &str) -> Label {
    Label::parse(text).unwrap()
}

fn labels(text: &str) -> Vec<Label> {
    text.split_whitespace().map(label).collect()
}

fn preset(name: &str) -> Vec<SpeakerDescriptor> {
    layout_from_name(name).unwrap().speakers
}

/// A content layout on a preset, with the gains by name.
struct Render {
    map: PositionMap,
    content: Vec<Label>,
    room: Vec<SpeakerDescriptor>,
}

impl Render {
    fn new(content: Vec<Label>, room: Vec<SpeakerDescriptor>) -> Self {
        Self {
            map: PositionMap::new(&content, &room, Spread::Front),
            content,
            room,
        }
    }

    fn gain(&self, from: &str, to: &str) -> f32 {
        let i = self.content.iter().position(|l| *l == label(from)).unwrap();
        let o = self.room.iter().position(|s| s.id == to).unwrap();
        self.map.gain(i, o)
    }

    fn energy(&self, input: usize) -> f32 {
        (0..self.room.len())
            .map(|o| self.map.gain(input, o).powi(2))
            .sum()
    }

    /// Every main channel keeps its energy; mains never reach a subwoofer
    /// and an LFE never leaves them.
    fn assert_energy(&self, what: &str) {
        for (i, l) in self.content.iter().enumerate() {
            if !l.is_lfe() {
                let e = self.energy(i);
                assert!((e - 1.0).abs() < 1e-4, "{what}: {l} has energy {e}");
            }
            for (o, s) in self.room.iter().enumerate() {
                let g = self.map.gain(i, o);
                assert!(g >= 0.0, "{what}: {l} -> {} is {g}", s.id);
                assert!(
                    g == 0.0 || s.is_subwoofer() == l.is_lfe(),
                    "{what}: {l} -> {}",
                    s.id
                );
            }
        }
    }

    /// `from` plays on `to` alone, unchanged.
    fn assert_direct(&self, pairs: &[(&str, &str)]) {
        for (from, to) in pairs {
            for s in &self.room {
                let want = if s.id == *to { 1.0 } else { 0.0 };
                assert_eq!(self.gain(from, &s.id), want, "{from} -> {}", s.id);
            }
        }
    }
}

const TOL: f32 = 1e-4;

#[test]
fn test_7_1_on_5_1_2() {
    let r = Render::new(labels_for_count(8).unwrap(), preset("5.1.2"));
    r.assert_energy("7.1 on 5.1.2");
    r.assert_direct(&[
        ("M+030", "FL"),
        ("M-030", "FR"),
        ("M+000", "C"),
        ("LFE1", "LFE"),
    ]);
    // The sides (90°) sit between front (30°) and surround (110°), close to
    // the surround; the rears (135°) between the two surrounds.
    assert!(r.gain("M+090", "SL") > 0.9);
    assert!(r.gain("M+090", "FL") > 0.0 && r.gain("M+090", "FL") < 0.4);
    assert!(r.gain("M+135", "SL") > 0.9);
    assert!(r.gain("M+135", "SR") > 0.0 && r.gain("M+135", "SR") < 0.45);
    // Ear-level channels stay out of the ceiling.
    for l in ["M+090", "M+135", "M-090", "M-135"] {
        assert_eq!((r.gain(l, "TFL"), r.gain(l, "TFR")), (0.0, 0.0), "{l}");
    }
}

#[test]
fn test_22_2_on_7_1_4() {
    let r = Render::new(CONTENT_22_2.to_vec(), preset("7.1.4"));
    r.assert_energy("22.2 on 7.1.4");
    r.assert_direct(&[
        ("M+030", "FL"),
        ("M-030", "FR"),
        ("M+000", "C"),
        ("M+090", "SL"),
        ("M-090", "SR"),
        ("M+135", "RL"),
        ("M-135", "RR"),
        ("U+045", "TFL"),
        ("U-045", "TFR"),
        ("U+135", "TRL"),
        ("U-135", "TRR"),
        // Both LFEs into the one subwoofer.
        ("LFE1", "LFE"),
        ("LFE2", "LFE"),
        // Below the screen: ear level, straight under it.
        ("B+000", "C"),
        ("B+045", "FL"),
    ]);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    for (from, a, b) in [
        ("M+060", "FL", "SL"),
        ("M+180", "RL", "RR"),
        ("U+000", "TFL", "TFR"),
        ("U+090", "TFL", "TRL"),
        ("U+180", "TRL", "TRR"),
    ] {
        assert!((r.gain(from, a) - h).abs() < TOL, "{from} -> {a}");
        assert!((r.gain(from, b) - h).abs() < TOL, "{from} -> {b}");
    }
    for top in ["TFL", "TFR", "TRL", "TRR"] {
        assert!((r.gain("T+000", top) - 0.5).abs() < TOL, "{top}");
    }
}

#[test]
fn test_5_1_on_stereo() {
    let r = Render::new(labels_for_count(6).unwrap(), preset("2.0"));
    r.assert_energy("5.1 on 2.0");
    r.assert_direct(&[
        ("M+030", "FL"),
        ("M-030", "FR"),
        ("M+110", "FL"),
        ("M-110", "FR"),
    ]);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!((r.gain("M+000", "FL") - h).abs() < TOL);
    assert!((r.gain("M+000", "FR") - h).abs() < TOL);
    // No subwoofer: the LFE is dropped, as in the BS.775 fold-down.
    assert_eq!((r.gain("LFE1", "FL"), r.gain("LFE1", "FR")), (0.0, 0.0));
}

#[test]
fn test_stereo_on_9_1_6() {
    let r = Render::new(labels_for_count(2).unwrap(), preset("9.1.6"));
    r.assert_energy("2.0 on 9.1.6");
    r.assert_direct(&[("M+030", "FL"), ("M-030", "FR")]);
}

#[test]
fn test_stereo_fills_9_1_6_with_the_same_energy() {
    let content = labels_for_count(2).unwrap();
    let r = Render {
        map: PositionMap::new(&content, &preset("9.1.6"), Spread::Fill),
        content,
        room: preset("9.1.6"),
    };
    r.assert_energy("2.0 filling 9.1.6");
    for s in &r.room {
        let (l, r) = (r.gain("M+030", &s.id), r.gain("M-030", &s.id));
        match s.id.as_str() {
            "LFE" => assert_eq!((l, r), (0.0, 0.0)),
            "C" => assert!(l > 0.0 && l == r),
            id if id.ends_with('L') => assert!(l > 0.0 && r == 0.0, "{id}"),
            id => assert!(r > 0.0 && l == 0.0, "{id}"),
        }
    }
    let g = |id| r.gain("M+030", id);
    assert!(g("FL") > g("SL") && g("SL") > g("TFL"));
    // Mono fills the room evenly from both sides, still at its own energy.
    let mono = PositionMap::new(&[label("M+000")], &r.room, Spread::Fill);
    let gains: Vec<f32> = (0..16).map(|o| mono.gain(0, o)).collect();
    assert!((gains.iter().map(|g| g * g).sum::<f32>() - 1.0).abs() < TOL);
    assert_eq!(gains[0], gains[1]);
    assert_eq!(gains[3], 0.0, "nothing on the subwoofer");
    // Surround content has its own idea of the room.
    let five = labels_for_count(6).unwrap();
    assert_eq!(
        PositionMap::new(&five, &r.room, Spread::Fill),
        PositionMap::new(&five, &r.room, Spread::Front)
    );
}

/// The energy that comes out, with independent signals in every channel.
#[test]
fn test_rendered_audio_keeps_its_energy() {
    let frames = 48_000;
    for (content, room) in [
        (labels_for_count(8).unwrap(), "5.1.2"),
        (CONTENT_22_2.to_vec(), "7.1.4"),
        (labels_for_count(6).unwrap(), "2.0"),
        (labels_for_count(2).unwrap(), "9.1.6"),
    ] {
        // White noise from a small generator, one seed per channel.
        let mut seed = 1u64;
        let mut input = AudioBlock::silence(content.len(), frames, 48_000);
        for (ch, l) in input.channels.iter_mut().zip(&content) {
            for x in ch.iter_mut() {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                let noise = (seed >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
                *x = if l.is_lfe() { 0.0 } else { 0.1 * noise };
            }
        }
        let energy = |b: &AudioBlock| -> f64 {
            let all = b.channels.iter().flatten();
            all.map(|&x| f64::from(x) * f64::from(x)).sum()
        };
        let room = preset(room);
        let mut out = AudioBlock::silence(0, 0, 0);
        PositionMap::new(&content, &room, Spread::Front).process(&input, &mut out);
        assert_eq!((out.channels.len(), out.frame_len()), (room.len(), frames));
        let db = 10.0 * (energy(&out) / energy(&input)).log10();
        assert!(db.abs() < 0.2, "{} channels: {db} dB", content.len());
    }
}

/// Each preset's own content passes through it untouched, and everything
/// keeps its energy and its left/right symmetry on every preset.
#[test]
fn test_every_content_on_every_preset() {
    let mut contents: Vec<(String, Vec<Label>)> = [1, 2, 3, 4, 5, 6, 7, 8, 10, 12, 24]
        .iter()
        .map(|&n| (format!("{n} channels"), labels_for_count(n).unwrap()))
        .collect();
    contents.extend(
        PRESET_NAMES
            .iter()
            .map(|n| (n.to_string(), room_labels(&preset(n)))),
    );
    for name in PRESET_NAMES {
        let own = Render::new(room_labels(&preset(name)), preset(name));
        assert!(own.map.is_identity(), "{name} on itself");
        for (what, content) in &contents {
            let what = format!("{what} on {name}");
            let r = Render::new(content.clone(), preset(name));
            r.assert_energy(&what);
            for (i, l) in content.iter().enumerate() {
                let Label::Position { layer, angle } = *l else {
                    continue;
                };
                let mirror = Label::Position {
                    layer,
                    angle: if angle == 180 { 180 } else { -angle },
                };
                let j = content.iter().position(|m| *m == mirror).unwrap();
                for (o, s) in r.room.iter().enumerate() {
                    let twin = match s.id.as_str() {
                        "C" | "LFE" => s.id.clone(),
                        id if id.ends_with('L') => format!("{}R", &id[..id.len() - 1]),
                        id => format!("{}L", &id[..id.len() - 1]),
                    };
                    let p = r.room.iter().position(|s| s.id == twin).unwrap();
                    let (a, b) = (r.map.gain(i, o), r.map.gain(j, p));
                    assert!((a - b).abs() < TOL, "{what}: {l} on {} {a} vs {b}", s.id);
                }
            }
        }
    }
}

fn at(id: &str, azimuth: f32, elevation: f32) -> SpeakerDescriptor {
    SpeakerDescriptor::new(id, azimuth, elevation, 2.0)
}

#[test]
fn test_rooms_without_labels() {
    // A desk with the speakers wide apart: stereo stays stereo.
    let wide = Render::new(
        labels_for_count(2).unwrap(),
        vec![at("r", 55.0, 0.0), at("l", -55.0, 0.0)],
    );
    wide.assert_direct(&[("M+030", "l"), ("M-030", "r")]);
    // Close together, the centre is still between them, not on one.
    let narrow = Render::new(
        labels_for_count(3).unwrap(),
        vec![at("l", -12.0, 0.0), at("r", 12.0, 0.0)],
    );
    narrow.assert_direct(&[("M+030", "l"), ("M-030", "r")]);
    assert!((narrow.gain("M+000", "l") - narrow.gain("M+000", "r")).abs() < TOL);
    // Surrounds a little off their mark still take their channel whole.
    let real = Render::new(
        labels_for_count(6).unwrap(),
        vec![
            at("l", -27.0, 0.0),
            at("r", 33.0, 2.0),
            at("c", 1.0, -8.0),
            at("sl", -98.0, 10.0),
            at("sr", 120.0, 5.0),
        ],
    );
    real.assert_energy("5.1 in a real room");
    real.assert_direct(&[
        ("M+030", "l"),
        ("M-030", "r"),
        ("M+000", "c"),
        ("M+110", "sl"),
        ("M-110", "sr"),
    ]);
}

#[test]
fn test_a_label_beats_the_position() {
    // Calibration can move the speaker; its label says what it is for.
    let mut room = preset("5.1");
    room[4].azimuth = -80.0;
    let r = Render::new(labels_for_count(6).unwrap(), room);
    r.assert_direct(&[("M+110", "SL")]);
}

#[test]
fn test_height_channels_without_heights_near_them() {
    let tops = labels("M+030 M-030 M+000 LFE1 U+045 U-045 U+135 U-135 T+000");
    // No heights at all: the same azimuth at ear level.
    let flat = Render::new(tops.clone(), preset("7.1"));
    flat.assert_energy("heights on 7.1");
    flat.assert_direct(&[("U+135", "RL"), ("U-135", "RR"), ("U+045", "FL")]);
    // Front heights only: they take the rear heights of their side too.
    let front = Render::new(tops.clone(), preset("5.1.2"));
    front.assert_direct(&[("U+045", "TFL"), ("U+135", "TFL"), ("U-135", "TFR")]);
    // One height speaker in front: rear heights are better off at ear level.
    let mut one = preset("7.1");
    one.push(at("top", 0.0, 40.0));
    let one = Render::new(tops, one);
    one.assert_energy("heights on one height speaker");
    one.assert_direct(&[("U+135", "RL"), ("U+045", "top"), ("T+000", "top")]);
}

#[test]
fn test_lfe_until_bass_management() {
    let sub = |id: &str, lfe: Option<&str>| {
        let mut s = at(id, 20.0, -20.0);
        s.kind = SpeakerKind::Subwoofer;
        s.label = lfe.map(Into::into);
        s
    };
    let room = |subs: Vec<SpeakerDescriptor>| [preset("2.0"), subs].concat();
    let h = std::f32::consts::FRAC_1_SQRT_2;
    // One LFE plays on every subwoofer.
    let two = room(vec![sub("a", Some("LFE1")), sub("b", Some("LFE2"))]);
    let r = Render::new(labels_for_count(6).unwrap(), two.clone());
    assert!((r.gain("LFE1", "a") - h).abs() < TOL && (r.gain("LFE1", "b") - h).abs() < TOL);
    // Two LFEs go to the subwoofer with their label.
    let r = Render::new(CONTENT_22_2.to_vec(), two);
    r.assert_direct(&[("LFE1", "a"), ("LFE2", "b")]);
    // An unlabelled subwoofer takes whatever there is.
    let r = Render::new(CONTENT_22_2.to_vec(), room(vec![sub("a", None)]));
    r.assert_direct(&[("LFE1", "a"), ("LFE2", "a")]);
}

#[test]
fn test_one_speaker_does_not_double_stereo() {
    let room = vec![at("kitchen", 0.0, 0.0)];
    let r = Render::new(labels_for_count(3).unwrap(), room);
    let h = std::f32::consts::FRAC_1_SQRT_2;
    assert!((r.gain("M+030", "kitchen") - h).abs() < TOL);
    assert_eq!(r.gain("M+000", "kitchen"), 1.0);
}

#[test]
fn test_sinks_without_a_layout() {
    let front = Spread::Front;
    let content = |n| labels_for_count(n).unwrap();
    // The usual counts are the usual speakers.
    assert!(PositionMap::for_sink(&content(8), 8, 8, front).is_identity());
    assert!(PositionMap::for_sink(&content(2), 2, 2, front).is_identity());
    let six = PositionMap::for_sink(&content(2), 2, 6, front);
    assert_eq!(
        (six.gain(0, 0), six.gain(1, 1), six.outputs()),
        (1.0, 1.0, 6)
    );
    // libiamf's 7.1 has the sides before the rears; an HDMI sink the
    // other way round.
    let iamf = labels("M+030 M-030 M+000 LFE1 M+090 M-090 M+135 M-135");
    let hdmi = PositionMap::for_sink(&iamf, 8, 8, front);
    assert_eq!((hdmi.gain(4, 6), hdmi.gain(6, 4)), (1.0, 1.0));
    // An audio interface has channel numbers, not positions.
    let interface = PositionMap::for_sink(&content(6), 6, 18, front);
    assert!((0..6).all(|i| interface.gain(i, i) == 1.0));
    // ... until the content does not fit: then its first eight are 7.1.
    let folded = PositionMap::for_sink(&CONTENT_22_2, 24, 18, front);
    assert_eq!(folded.outputs(), 18);
    assert_eq!(folded.gain(2, 2), 1.0);
    assert!((0..24).all(|i| (8..18).all(|o| folded.gain(i, o) == 0.0)));
    // Unknown content is copied channel by channel.
    let unknown = PositionMap::for_sink(&[], 9, 6, front);
    assert!((0..6).all(|i| unknown.gain(i, i) == 1.0) && unknown.inputs() == 9);
    assert!(speakers_for_count(9).is_none() && labels_for_count(9).is_none());
}

#[test]
fn test_speakers_on_an_unrouted_sink() {
    let wires = |name: &str, channels| auto_channels(&preset(name), channels);
    let all = |v: &[usize]| v.iter().map(|&c| Some(c)).collect::<Vec<_>>();
    assert_eq!(wires("5.1", 6), all(&[0, 1, 2, 3, 4, 5]));
    // A 7.1 device has the backs (4, 5) before the sides.
    assert_eq!(wires("7.1", 8), all(&[0, 1, 2, 3, 6, 7, 4, 5]));
    // Its subwoofer channel is the fourth.
    assert_eq!(wires("2.1", 6), all(&[0, 1, 3]));
    // Speakers the device does not know: layout order, as far as it goes.
    assert_eq!(wires("5.1.2", 8), all(&[0, 1, 2, 3, 4, 5, 6, 7]));
    assert_eq!(wires("5.1", 2)[..3], [Some(0), Some(1), None]);
}

#[test]
fn test_glide_ends_on_the_new_gains() {
    let room = preset("9.1.6");
    let content = labels_for_count(2).unwrap();
    let from = PositionMap::new(&content, &room, Spread::Front);
    let to = PositionMap::new(&content, &room, Spread::Fill);
    let mut input = AudioBlock::silence(2, 1000, 48_000);
    input.channels.iter_mut().flatten().for_each(|x| *x = 1.0);
    let mut out = AudioBlock::silence(0, 0, 0);
    to.process_from(&from, &input, &mut out);
    for (o, ch) in out.channels.iter().enumerate() {
        let end: f32 = (0..2).map(|i| to.gain(i, o)).sum();
        assert!((ch[999] - end).abs() < 1e-3, "output {o}");
        let step = ch.windows(2).map(|w| (w[1] - w[0]).abs());
        assert!(step.fold(0.0, f32::max) < 2e-3, "output {o} jumps");
    }
}

/// A WAV of `channels` channels whose format chunk carries `mask`.
fn wav(dir: &std::path::Path, channels: u16, mask: Option<u32>) -> std::path::PathBuf {
    let path = dir.join(format!("{channels}-{mask:?}.wav"));
    let spec = hound::WavSpec {
        channels,
        sample_rate: 48_000,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for _ in 0..usize::from(channels) * 480 {
        w.write_sample(0).unwrap();
    }
    w.finalize().unwrap();
    if let Some(mask) = mask {
        // WAVE_FORMAT_EXTENSIBLE: the mask is 20 bytes into the format.
        let mut bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes[20..22], [0xfe, 0xff], "an extensible header");
        bytes[40..44].copy_from_slice(&mask.to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
    }
    path
}

#[test]
fn test_files_say_what_their_channels_are() {
    let dir = tempfile::tempdir().unwrap();
    let read = |n, mask| {
        let d = FileDecoder::open(&wav(dir.path(), n, mask)).unwrap();
        d.info().channel_labels.clone()
    };
    let five = labels("M+030 M-030 M+000 LFE1 M+110 M-110");
    assert_eq!(read(1, None), labels("M+000"));
    assert_eq!(read(2, None), labels("M+030 M-030"));
    assert_eq!(read(6, Some(0x3f)), five, "5.1 with backs");
    assert_eq!(read(6, Some(0x60f)), five, "5.1 with sides");
    assert_eq!(
        read(4, Some(0x33)),
        labels("M+030 M-030 M+135 M-135"),
        "quad"
    );
    let seven = labels("M+030 M-030 M+000 LFE1 M+135 M-135 M+090 M-090");
    assert_eq!(read(8, Some(0x63f)), seven, "7.1");
    assert_eq!(read(8, Some(0xff)), seven, "7.1 without a real mask");
    assert_eq!(
        read(12, Some(0x2d63f)),
        labels("M+030 M-030 M+000 LFE1 M+135 M-135 M+090 M-090 U+045 U-045 U+135 U-135"),
        "7.1.4"
    );
    assert_eq!(read(24, Some(0)), CONTENT_22_2, "22.2");
    assert_eq!(read(9, None), vec![], "nine channels of who knows what");
    assert_eq!(read(3, Some(0xb)), labels("M+030 M-030 LFE1"), "2.1");

    // Vorbis-order Opus comes out in WAVE order, and says so.
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let open = |f: &str| FileDecoder::open(&fixtures.join(f)).unwrap().info().clone();
    assert_eq!(open("tone-5.1.opus").channel_labels, five);
    for f in [
        "tone.mp3",
        "tone.m4a",
        "tone.aac",
        "tone.ogg",
        "tone-alac.m4a",
    ] {
        let info = open(f);
        assert_eq!(info.channel_labels.len(), info.channels, "{f}");
        assert!(matches!(info.channels, 1 | 2), "{f}");
    }
    let json = serde_json::to_value(open("tone.mp3")).unwrap();
    assert!(json["channel_labels"][0].is_string());
}

#[test]
fn test_speaker_at_a_label() {
    let s = speaker_at(label("U+110"));
    assert_eq!((s.azimuth, s.elevation), (-110.0, 30.0));
    assert!(speaker_at(label("LFE2")).is_subwoofer());
}
