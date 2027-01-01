// SPDX-License-Identifier: Apache-2.0

//! Bass management and the seat run in the audio thread: once they have seen
//! a block, they allocate nothing. Alone in its own test binary, because it counts every
//! allocation of the process.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use audio_ninja::bass::{BassPlan, BassSettings, BassStage, BedSpeaker, SpeakerBass, SpeakerSize};
use audio_ninja::seat::{Seat, SeatPlan, SeatStage};
use audio_ninja::{AudioBlock, SpeakerLayout};

thread_local! {
    static COUNT: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: every call goes to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        System.alloc(layout)
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let _ = COUNT.try_with(|c| c.set(c.get() + 1));
        System.realloc(ptr, layout, size)
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn test_processing_does_not_allocate() {
    let room = SpeakerLayout::from_preset("7.2.4").unwrap().speakers;
    let mut settings = BassSettings::default();
    for s in room.iter().filter(|s| !s.is_subwoofer()) {
        settings.set_speaker(SpeakerBass {
            speaker_id: s.id.clone(),
            size: SpeakerSize::Small,
            crossover_hz: 80.0,
        });
    }
    let speakers: Vec<BedSpeaker> = room
        .iter()
        .enumerate()
        .map(|(channel, s)| BedSpeaker {
            speaker: s.clone(),
            channel,
            plays: true,
        })
        .collect();
    let mut stage = BassStage::default();
    stage.set(
        Some(BassPlan::new(&settings, &speakers, None, 48_000)),
        false,
    );
    let mut bed = AudioBlock::silence(room.len(), 1024, 48_000);
    for ch in &mut bed.channels {
        for (i, x) in ch.iter_mut().enumerate() {
            *x = (i as f32 * 0.01).sin();
        }
    }
    let mut out = AudioBlock::silence(0, 0, 48_000);
    stage.process(&bed, &mut out);
    let before = COUNT.with(Cell::get);
    for _ in 0..10 {
        stage.process(&bed, &mut out);
    }
    assert_eq!(COUNT.with(Cell::get) - before, 0);

    // The same room heard from another seat, and the way there.
    let plan = |right_m| {
        let seat = Seat {
            right_m,
            front_m: 0.0,
        };
        Some(SeatPlan::new(seat, &speakers, room.len(), 48_000))
    };
    let mut seat = SeatStage::default();
    seat.set(plan(-0.5), false);
    seat.place(&bed);
    seat.set(plan(0.6), true);
    let before = COUNT.with(Cell::get);
    for _ in 0..10 {
        seat.place(&bed);
        seat.align(&mut out);
    }
    assert_eq!(COUNT.with(Cell::get) - before, 0);
}
