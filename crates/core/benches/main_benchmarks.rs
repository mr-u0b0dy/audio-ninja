// SPDX-License-Identifier: Apache-2.0

//! Core Performance Benchmarks for audio-ninja library

use audio_ninja::{
    bass::{BassPlan, BassSettings, BassStage, BedSpeaker, SpeakerBass, SpeakerSize},
    hrtf::Head,
    listener::{ListenerMix, ListenerRequest, RenderMode},
    loudness::LoudnessMeter,
    vbap::{Speaker3D, Vbap3D, Vec3},
    AudioBlock, SpeakerLayout,
};
use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion};
use std::hint::black_box;

// VBAP Renderer Benchmarks
fn bench_vbap_stereo_render(c: &mut Criterion) {
    c.bench_function("vbap_stereo_2speakers", |b| {
        let speakers = vec![Speaker3D::new(0, -30.0, 0.0), Speaker3D::new(1, 30.0, 0.0)];
        let renderer = Vbap3D::new(speakers);
        let source = black_box(Vec3::from_spherical(0.0, 0.0, 1.0));

        b.iter(|| renderer.render(&source));
    });
}

fn bench_vbap_5_1_render(c: &mut Criterion) {
    c.bench_function("vbap_5.1_6speakers", |b| {
        let speakers = vec![
            Speaker3D::new(0, -30.0, 0.0),  // L
            Speaker3D::new(1, 30.0, 0.0),   // R
            Speaker3D::new(2, 0.0, 0.0),    // C
            Speaker3D::new(3, 110.0, 0.0),  // LS
            Speaker3D::new(4, -110.0, 0.0), // RS
            Speaker3D::new(5, 0.0, -90.0),  // LFE
        ];
        let renderer = Vbap3D::new(speakers);
        let source = black_box(Vec3::from_spherical(45.0, 15.0, 1.0));

        b.iter(|| renderer.render(&source));
    });
}

fn bench_vbap_elevation_sweep(c: &mut Criterion) {
    let mut group = c.benchmark_group("vbap_elevation");

    for elevation in [0.0, 15.0, 30.0, 45.0, 60.0].iter() {
        let speakers = vec![
            Speaker3D::new(0, -30.0, 0.0),
            Speaker3D::new(1, 30.0, 0.0),
            Speaker3D::new(2, 0.0, 90.0),
        ];
        let renderer = Vbap3D::new(speakers);
        let source = black_box(Vec3::from_spherical(0.0, *elevation, 1.0));

        group.bench_with_input(
            BenchmarkId::from_parameter(format!("{}deg", elevation)),
            elevation,
            |b, _| {
                b.iter(|| renderer.render(&source));
            },
        );
    }

    group.finish();
}

// Vec3 operations
fn bench_vec3_operations(c: &mut Criterion) {
    let mut group = c.benchmark_group("vec3_operations");

    let v1 = black_box(Vec3::from_spherical(30.0, 15.0, 1.0));
    let v2 = black_box(Vec3::from_spherical(-30.0, -15.0, 1.0));

    group.bench_function("normalize", |b| {
        b.iter(|| v1.normalize());
    });

    group.bench_function("dot_product", |b| {
        b.iter(|| v1.dot(&v2));
    });

    group.bench_function("cross_product", |b| {
        b.iter(|| v1.cross(&v2));
    });

    group.bench_function("magnitude", |b| {
        b.iter(|| v1.length());
    });

    group.finish();
}

// Loudness Measurement Benchmarks
fn bench_loudness_mono(c: &mut Criterion) {
    c.bench_function("loudness_mono_1sec", |b| {
        let audio: Vec<f32> = (0..48000)
            .map(|i| ((i as f32 / 48000.0) * 2.0 * std::f32::consts::PI).sin() * 0.1)
            .collect();
        let block = AudioBlock {
            channels: vec![audio],
            sample_rate: 48000,
        };
        let block = black_box(block);

        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_integrated_loudness(&block)
        });
    });
}

fn bench_loudness_stereo(c: &mut Criterion) {
    c.bench_function("loudness_stereo_1sec", |b| {
        let mut left = vec![0.0; 48000];
        let mut right = vec![0.0; 48000];
        for i in 0..48000 {
            left[i] = ((i as f32 / 48000.0) * 2.0 * std::f32::consts::PI).sin() * 0.1;
            right[i] = ((i as f32 / 48000.0) * 2.0 * std::f32::consts::PI).cos() * 0.1;
        }
        let block = AudioBlock {
            channels: vec![left, right],
            sample_rate: 48000,
        };
        let block = black_box(block);

        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_integrated_loudness(&block)
        });
    });
}

fn bench_loudness_5_1(c: &mut Criterion) {
    c.bench_function("loudness_5.1_1sec", |b| {
        let channels: Vec<Vec<f32>> = (0..6)
            .map(|ch| {
                (0..48000)
                    .map(|i| {
                        let freq = (i as f32 / 48000.0) * 2.0 * std::f32::consts::PI;
                        (freq + (ch as f32) * 0.2).sin() * 0.1
                    })
                    .collect()
            })
            .collect();
        let block = AudioBlock {
            channels,
            sample_rate: 48000,
        };
        let block = black_box(block);

        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_integrated_loudness(&block)
        });
    });
}

fn bench_loudness_types(c: &mut Criterion) {
    let mut group = c.benchmark_group("loudness_types");

    let mut left = vec![0.0; 48000];
    let mut right = vec![0.0; 48000];
    for i in 0..48000 {
        left[i] = ((i as f32 / 48000.0) * 2.0 * std::f32::consts::PI).sin() * 0.1;
        right[i] = ((i as f32 / 48000.0) * 2.0 * std::f32::consts::PI).cos() * 0.1;
    }
    let block = AudioBlock {
        channels: vec![left, right],
        sample_rate: 48000,
    };
    let block = black_box(block);

    group.bench_function("integrated", |b| {
        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_integrated_loudness(&block)
        });
    });

    group.bench_function("short_term", |b| {
        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_short_term_loudness(&block)
        });
    });

    group.bench_function("loudness_range", |b| {
        b.iter(|| {
            let mut meter = LoudnessMeter::new(48000);
            meter.measure_loudness_range(&block)
        });
    });

    group.finish();
}

/// What one network listener costs: one engine block (1024 frames, 21.3 ms)
/// of a 7.1.4 layout.
fn bench_listener_mixes(c: &mut Criterion) {
    let room = SpeakerLayout::from_preset("7.1.4").unwrap().speakers;
    let bed = AudioBlock {
        sample_rate: 48_000,
        channels: (0..room.len())
            .map(|ch| {
                (0..1024)
                    .map(|i| 0.1 * (i as f32 * 0.01 * (ch + 1) as f32).sin())
                    .collect()
            })
            .collect(),
    };
    let mut group = c.benchmark_group("listener_7.1.4_block");
    for (name, mode, head) in [
        ("stereo_zone", RenderMode::StereoZone, Head::Sphere),
        ("binaural", RenderMode::Binaural, Head::Sphere),
        ("binaural_measured", RenderMode::Binaural, Head::standard()),
    ] {
        let mut mix = ListenerMix::new(&ListenerRequest::new(mode), &room, false, &head, 48_000);
        let mut out = AudioBlock::silence(0, 0, 48_000);
        group.bench_function(name, |b| b.iter(|| mix.process(black_box(&bed), &mut out)));
    }
    group.finish();
}

/// One engine block of 7.2.4, every speaker small.
fn bench_bass_management(c: &mut Criterion) {
    let room = SpeakerLayout::from_preset("7.2.4").unwrap().speakers;
    let bed = AudioBlock {
        sample_rate: 48_000,
        channels: (0..room.len())
            .map(|ch| {
                (0..1024)
                    .map(|i| 0.1 * (i as f32 * 0.01 * (ch + 1) as f32).sin())
                    .collect()
            })
            .collect(),
    };
    let speakers: Vec<BedSpeaker> = room
        .iter()
        .enumerate()
        .map(|(channel, s)| BedSpeaker {
            speaker: s.clone(),
            channel,
            plays: true,
        })
        .collect();
    let mut group = c.benchmark_group("bass_7.2.4_block");
    for size in [SpeakerSize::Large, SpeakerSize::Small] {
        let mut settings = BassSettings::default();
        for s in room.iter().filter(|s| !s.is_subwoofer()) {
            settings.set_speaker(SpeakerBass {
                size,
                ..settings.speaker(&s.id)
            });
        }
        let mut stage = BassStage::default();
        stage.set(
            Some(BassPlan::new(&settings, &speakers, None, 48_000)),
            false,
        );
        let mut out = AudioBlock::silence(0, 0, 48_000);
        group.bench_function(format!("{size:?}").to_lowercase(), |b| {
            b.iter(|| stage.process(black_box(&bed), &mut out))
        });
    }
    group.finish();
}

/// One engine block of a live input: 21.3 ms of sound.
#[cfg(feature = "denoise")]
fn bench_denoise(c: &mut Criterion) {
    use audio_ninja::denoise::{Cleaner, NoiseReduction};
    let mut group = c.benchmark_group("denoise_stereo_block");
    for level in [NoiseReduction::Light, NoiseReduction::Strong] {
        let mut cleaner = Cleaner::new(level, 48_000, 2).unwrap().unwrap();
        let hiss = |i: usize| ((i * 7919) % 1000) as f32 * 1e-4 - 0.05;
        let channel: Vec<f32> = (0..1024).map(hiss).collect();
        let mut block = AudioBlock {
            sample_rate: 48_000,
            channels: vec![channel; 2],
        };
        group.bench_function(format!("{level:?}").to_lowercase(), |b| {
            b.iter(|| cleaner.process(black_box(&mut block)))
        });
    }
    group.finish();
}
#[cfg(not(feature = "denoise"))]
fn bench_denoise(_: &mut Criterion) {}

/// What 21.3 ms of sound on so many channels cost while a microphone listens.
fn bench_room_noise(c: &mut Criterion) {
    use audio_ninja::room_noise::{Lift, Played, PlayedOn, RoomFollower};
    let mut group = c.benchmark_group("room_noise_block");
    for channels in [2, 6, 16] {
        let hiss = |i: usize| ((i * 7919) % 1000) as f32 * 1e-4 - 0.05;
        let sound: Vec<f32> = (0..1024).map(hiss).collect();
        let mut played = Played {
            pts_ns: 0,
            rate: 48_000,
            volume: 0.1,
            boost_db: 0.0,
            outputs: vec![PlayedOn {
                output: "speakers".into(),
                behind_ns: 0,
                channels: vec![sound.clone(); channels],
            }],
        };
        let mut follower = RoomFollower::new(48_000);
        follower.set(Lift::Everything, 6.0);
        let mut block = 0i64;
        group.bench_function(channels.to_string(), |b| {
            b.iter(|| {
                block += 1;
                let now = block * 1024 * 1_000_000_000 / 48_000;
                played.pts_ns = now + 100_000_000;
                follower.played(black_box(&played));
                follower.heard(sound.clone(), now);
            })
        });
    }
    group.finish();
}

criterion_group!(
    benches,
    bench_bass_management,
    bench_listener_mixes,
    bench_vbap_stereo_render,
    bench_vbap_5_1_render,
    bench_vbap_elevation_sweep,
    bench_vec3_operations,
    bench_loudness_mono,
    bench_loudness_stereo,
    bench_loudness_5_1,
    bench_loudness_types,
    bench_denoise,
    bench_room_noise
);

criterion_main!(benches);
