// SPDX-License-Identifier: Apache-2.0

//! What PipeWire 1.6 with WirePlumber 0.5 and PulseAudio 17 say about their outputs, and
//! playing to the small sound server of the other tests.

use std::sync::atomic::AtomicUsize;

use super::super::tests::{eventually, FakeServer, RATE};
use super::*;

const PATIO: &str = "AA:BB:CC:00:00:01";

fn output(name: &str, card: Option<u32>, props: &[(&CStr, &str)]) -> pa::SinkInfo {
    let mut output = pa::SinkInfo::new_dummy(1);
    output.name = c_string(name);
    output.description = Some(c_string("Patio"));
    output.card_index = card;
    set(&mut output.props, props);
    output
}

fn card(index: u32, profile: &str, props: &[(&CStr, &str)]) -> pa::CardInfo {
    let mut card = pa::CardInfo {
        index,
        name: c_string("bluez_card.AA_BB_CC_00_00_01"),
        props: Props::new(),
        owner_module_index: None,
        driver: None,
        ports: Vec::new(),
        profiles: Vec::new(),
        active_profile: Some(c_string(profile)),
    };
    set(&mut card.props, props);
    card
}

fn set(props: &mut Props, all: &[(&CStr, &str)]) {
    for (key, value) in all {
        props.set_bytes(*key, c_string(value).into_bytes_with_nul());
    }
}

const BLUEZ5: (&CStr, &str) = (c"device.api", "bluez5");

fn found(outputs: &[pa::SinkInfo], cards: &[pa::CardInfo]) -> Vec<(String, String, bool)> {
    let found = bluetooth_in(outputs, cards).into_iter();
    found.map(|o| (o.key, o.name, o.le_audio)).collect()
}

fn one(key: &str, name: &str, le_audio: bool) -> [(String, String, bool); 1] {
    [(key.into(), name.into(), le_audio)]
}

#[test]
fn test_tells_le_audio_by_the_profile() {
    let address = (c"api.bluez5.address", PATIO);
    for (profile, le_audio) in [
        ("bap-sink", true),
        ("bap-duplex", true),
        ("a2dp-sink", false),
        ("headset-head-unit", false),
        // Hearing aids that Android's own way is for.
        ("asha-sink", false),
    ] {
        let name = "bluez_output.AA_BB_CC_00_00_01.1";
        let props = [BLUEZ5, address, (c"api.bluez5.profile", profile)];
        let outputs = [
            output("alsa_output.pci", None, &[]),
            output(name, None, &props),
        ];
        assert_eq!(
            found(&outputs, &[]),
            one(PATIO, name, le_audio),
            "{profile}"
        );
    }
}

/// WirePlumber makes one output of both, which has no profile.
#[test]
fn test_a_pair_of_earbuds_is_one_output() {
    let name = "bluez_output.AA_BB_CC_00_00_01.9";
    let pair = |set| {
        let props = [
            BLUEZ5,
            (c"api.bluez5.address", PATIO),
            (c"api.bluez5.set", set),
            (c"api.bluez5.set.leader", "true"),
        ];
        [output(name, Some(4), &props)]
    };
    let set = "/org/bluez/hci0/set_0123456789abcdef0123456789abcdef";
    let cards = [card(3, "a2dp-sink", &[]), card(4, "bap-sink", &[])];
    assert_eq!(
        found(&pair(set), &cards),
        one("set_0123456789ab", name, true)
    );
    // One device that has left and right apart is put together the same way.
    let single = pair("/org/bluez/hci0/dev_AA_BB_CC_00_00_01");
    assert_eq!(found(&single, &cards), one(PATIO, name, true));
    let hearing_aids = [card(4, "asha-sink", &[])];
    assert_eq!(
        found(&pair(set), &hearing_aids),
        one("set_0123456789ab", name, false)
    );
}

/// WirePlumber puts an output before a headset, so that it stays when the
/// profile changes. It has nothing but a name.
#[test]
fn test_a_headset_with_both_kinds() {
    let front = output("bluez_output.AA:BB:CC:00:00:01", Some(4), &[]);
    let classic = [card(4, "a2dp-sink", &[])];
    let fronts = std::slice::from_ref(&front);
    let name = "bluez_output.AA:BB:CC:00:00:01";
    assert_eq!(found(fronts, &classic), one(PATIO, name, false));

    let props = [
        BLUEZ5,
        (c"api.bluez5.address", PATIO),
        (c"api.bluez5.profile", "bap-sink"),
    ];
    let name = "bluez_output.AA_BB_CC_00_00_01.1";
    let le = output(name, Some(4), &props);
    let cards = [card(4, "bap-sink", &[])];
    for outputs in [[front.clone(), le.clone()], [le, front]] {
        assert_eq!(found(&outputs, &cards), one(PATIO, name, true));
    }
}

#[test]
fn test_pulseaudio() {
    let props = [
        (c"device.api", "bluez"),
        (c"device.string", "aa:bb:cc:00:00:01"),
        (c"bluetooth.protocol", "a2dp_sink"),
    ];
    let name = "bluez_sink.AA_BB_CC_00_00_01.a2dp_sink";
    let outputs = [output(name, None, &props)];
    assert_eq!(found(&outputs, &[]), one(PATIO, name, false));
}

#[test]
fn test_what_is_no_device() {
    let outputs = [
        // What PipeWire broadcasts to.
        output(
            "bluez_output.00_00_00_00_00_00.3.1",
            None,
            &[BLUEZ5, (c"api.bluez5.address", "00:00:00:00:00:00.3")],
        ),
        output("bluez_output.something", None, &[]),
    ];
    assert_eq!(found(&outputs, &[]), []);
    assert_eq!(
        address_in("AA_BB_CC_DD_EE_0F.1").unwrap(),
        "AA:BB:CC:DD:EE:0F"
    );
    for odd in ["", "AA:BB", "AA:BB:CC:DD:EE:XY", "ääääääääääääääääää"] {
        assert_eq!(address_in(odd), None, "{odd}");
    }
}

/// Fills with a count of the frames, and keeps when they are heard.
fn counting() -> (Fill, Arc<Mutex<Option<Instant>>>) {
    let heard = Arc::new(Mutex::new(None));
    let last = heard.clone();
    let mut frame = 0u32;
    let fill = move |out: &mut [f32], at: Option<Instant>| {
        for f in out.chunks_exact_mut(2) {
            f.fill(frame as f32);
            frame += 1;
        }
        *last.lock().unwrap() = at;
    };
    (Box::new(fill), heard)
}

#[test]
fn test_plays_on_the_one_it_is_told() {
    let server = FakeServer::start();
    let patio = server.world().add_output("patio", pa::SinkFlags::HARDWARE);
    let (fill, heard) = counting();
    let ended = Arc::new(AtomicUsize::new(0));
    let count = ended.clone();
    let ended_fn = Box::new(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let playing = play_at(&server.path, "patio".into(), RATE, 2, fill, ended_fn).unwrap();

    let played = || {
        server
            .world()
            .played
            .get(&patio)
            .cloned()
            .unwrap_or_default()
    };
    eventually("nothing was played", || played().len() > 2 * 4_800);
    let all = played();
    let in_order = all.chunks_exact(2).enumerate();
    let mut in_order = in_order.map(|(i, f)| f == [i as f32; 2]);
    assert!(in_order.all(|ok| ok), "a frame is missing");

    // The fake server says that what it takes is heard 150 ms later. What is
    // written is behind what it holds.
    let now = Instant::now();
    let at = heard.lock().unwrap().expect("a time");
    let latency = at.saturating_duration_since(now).as_millis();
    assert!((60..400).contains(&latency), "{latency} ms");

    drop(playing);
    assert_eq!(ended.load(Ordering::Relaxed), 0, "we ended it ourselves");
}

/// The sound doesn't go to other speakers when this one is switched off.
#[test]
fn test_ends_with_its_output() {
    let server = FakeServer::start();
    let patio = server.world().add_output("patio", pa::SinkFlags::HARDWARE);
    let (fill, _) = counting();
    let ended = Arc::new(AtomicUsize::new(0));
    let count = ended.clone();
    let ended_fn = Box::new(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let _playing = play_at(&server.path, "patio".into(), RATE, 2, fill, ended_fn).unwrap();
    eventually("nothing was played", || {
        server.world().played.contains_key(&patio)
    });
    server.world().outputs.retain(|o| o.index != patio);
    eventually("it goes on", || ended.load(Ordering::Relaxed) == 1);

    // Nor is there anywhere else to start.
    let (fill, _) = counting();
    let count = ended.clone();
    let ended_fn = Box::new(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    let _gone = play_at(&server.path, "patio".into(), RATE, 2, fill, ended_fn).unwrap();
    eventually("it plays", || ended.load(Ordering::Relaxed) == 2);
}

#[test]
fn test_the_clock_takes_the_middle() {
    let mut clock = Clock::new(RATE, 8);
    assert_eq!(clock.heard(0), None);
    let now = now_ns() + 1_000_000_000;
    let answer = |read_ms: i64, late_ms: i64| pa::PlaybackLatency {
        sink_usec: 100_000,
        source_usec: 0,
        playing: true,
        local_time: std::time::UNIX_EPOCH,
        remote_time: std::time::UNIX_EPOCH,
        write_offset: 0,
        read_offset: (read_ms + late_ms) * i64::from(RATE) * 8 / 1000,
        underrun_for: 0,
        playing_for: 0,
    };
    // Read on time, but once it counted 21 ms too many.
    for (i, late) in [0, 0, 21, 0, 0].into_iter().enumerate() {
        let i = i as i64 * 20;
        clock.hear(&answer(i, late), now + i * 1_000_000);
    }
    let start = time_origin() + Duration::from_nanos(now as u64) + Duration::from_millis(100);
    assert_eq!(clock.heard(0), Some(start));
    let second = i64::from(RATE) * 8;
    assert_eq!(clock.heard(second), Some(start + Duration::from_secs(1)));
}

/// `cargo test -p audio-ninja --features audio-backends real_bluetooth --
/// --ignored --nocapture`. Plays a second of silence on each.
#[test]
#[ignore = "needs a Bluetooth output of PipeWire or PulseAudio"]
fn test_real_bluetooth_outputs() {
    let outputs = bluetooth_outputs().unwrap();
    println!("{outputs:#?}");
    assert!(!outputs.is_empty());
    for output in outputs {
        let last = Arc::new(Mutex::new(None));
        let heard = last.clone();
        let fill = move |out: &mut [f32], at: Option<Instant>| {
            out.fill(0.0);
            *heard.lock().unwrap() = at.map(|at| at.saturating_duration_since(Instant::now()));
        };
        let ended = Box::new(|e| panic!("{e}"));
        let playing = play_on(output.name, RATE, 2, Box::new(fill), ended).unwrap();
        std::thread::sleep(Duration::from_secs(1));
        println!("{}: heard {:?} later", output.label, last.lock().unwrap());
        assert!(last.lock().unwrap().is_some());
        drop(playing);
    }
}
