// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use audio_ninja::jitter::{JitterBuffer, JitterBufferConfig, JitterBufferError};
use audio_ninja::latency::{
    align, LatencyBudget, LatencyCompensator, SpeakerBuffer, SpeakerLatency, TimestampedAudioBlock,
};
use audio_ninja::transport::{ClockSource, ClockTimestamp, RtpPacket};
use audio_ninja::AudioBlock;

fn packet(seq: u16) -> RtpPacket {
    RtpPacket::new(seq, seq as u32 * 960, 1, vec![seq as u8])
}

fn seqs(buffer: &mut JitterBuffer) -> Vec<u16> {
    std::iter::from_fn(|| buffer.pop().ok())
        .map(|p| p.header.sequence.0)
        .collect()
}

#[test]
fn test_jitter_orders_across_sequence_wrap() {
    let mut b = JitterBuffer::default();
    for seq in [0, 65535, 1, 65534] {
        b.push(packet(seq)).unwrap();
    }
    assert_eq!(seqs(&mut b), vec![65534, 65535, 0, 1]);
}

#[test]
fn test_jitter_continues_after_wrap() {
    let mut b = JitterBuffer::default();
    b.push(packet(65535)).unwrap();
    assert_eq!(b.pop().unwrap().header.sequence.0, 65535);
    b.push(packet(1)).unwrap();
    b.push(packet(0)).unwrap();
    assert_eq!(seqs(&mut b), vec![0, 1]);
}

#[test]
fn test_jitter_rejects_replayed_and_old_packets() {
    let mut b = JitterBuffer::default();
    b.push(packet(10)).unwrap();
    b.pop().unwrap();
    assert!(matches!(b.push(packet(10)), Err(JitterBufferError::TooOld)));
    assert!(matches!(b.push(packet(9)), Err(JitterBufferError::TooOld)));
    b.push(packet(11)).unwrap();
    assert_eq!(b.stats().late, 2);
}

#[test]
fn test_jitter_full_and_stats() {
    let mut b = JitterBuffer::new(JitterBufferConfig {
        max_packets: 3,
        ..Default::default()
    });
    for seq in 0..3 {
        b.push(packet(seq)).unwrap();
    }
    assert!(matches!(b.push(packet(3)), Err(JitterBufferError::Full)));
    let stats = b.stats();
    assert_eq!((stats.buffered, stats.received, stats.dropped), (3, 4, 1));
}

#[test]
fn test_jitter_ready_needs_target_delay() {
    // 100 ms target with 20 ms packets: 5 packets.
    let mut b = JitterBuffer::new(JitterBufferConfig {
        target_delay: Duration::from_millis(100),
        ..Default::default()
    });
    for seq in 0..4 {
        b.push(packet(seq)).unwrap();
        assert!(!b.ready());
    }
    b.push(packet(4)).unwrap();
    assert!(b.ready());
}

#[test]
fn test_jitter_underrun_and_reset() {
    let mut b = JitterBuffer::default();
    assert!(matches!(b.pop(), Err(JitterBufferError::Underrun)));
    b.push(packet(5)).unwrap();
    b.pop().unwrap();
    b.reset();
    // After a reset, earlier sequence numbers are accepted again.
    b.push(packet(1)).unwrap();
    assert_eq!(b.len(), 1);
}

fn latency(id: &str, network_ms: u64, hardware_ms: u64) -> SpeakerLatency {
    SpeakerLatency {
        speaker_id: id.into(),
        network_latency: Duration::from_millis(network_ms),
        processing_latency: Duration::from_millis(1),
        hardware_latency: Duration::from_millis(hardware_ms),
    }
}

#[test]
fn test_compensator_aligns_to_slowest() {
    let mut c = LatencyCompensator::new();
    c.add_speaker(latency("near", 2, 5)); // 8 ms
    c.add_speaker(latency("far", 20, 10)); // 31 ms
    assert_eq!(c.max_latency(), Duration::from_millis(31));
    assert_eq!(c.delay_for_speaker("far"), Some(Duration::ZERO));
    assert_eq!(c.delay_for_speaker("near"), Some(Duration::from_millis(23)));
    assert_eq!(c.delay_for_speaker("nobody"), None);

    c.remove_speaker("far");
    assert_eq!(c.max_latency(), Duration::from_millis(8));
    assert_eq!(c.delay_for_speaker("near"), Some(Duration::ZERO));

    c.update_speaker(latency("near", 2, 50));
    assert_eq!(c.max_latency(), Duration::from_millis(53));
}

#[test]
fn test_speaker_buffer_waits_for_delay() {
    let mut buf = SpeakerBuffer::new("FL".into(), Duration::from_millis(10));
    let stamp = ClockTimestamp {
        seconds: 100,
        nanos: 0,
        source: ClockSource::System,
    };
    buf.push(TimestampedAudioBlock {
        block: AudioBlock::silence(1, 4, 48_000),
        timestamp: stamp.clone(),
        presentation_time: Duration::ZERO,
    });
    let at = |ms: u32| ClockTimestamp {
        seconds: 100,
        nanos: ms * 1_000_000,
        source: ClockSource::System,
    };
    assert!(buf.pop_ready(&at(9)).is_none());
    assert!(buf.pop_ready(&at(10)).is_some());
    assert!(buf.is_empty());
}

#[test]
fn test_budget_totals_and_alignment() {
    let ms = Duration::from_millis;
    let local = LatencyBudget::new()
        .with("queue", ms(100))
        .with("device", ms(10));
    let mut network = LatencyBudget::new()
        .with("queue", ms(100))
        .with("network", ms(3))
        .with("jitter_buffer", ms(40));
    network.add("network", ms(2)); // adds to the existing stage

    assert_eq!(local.total(), ms(110));
    assert_eq!(network.get("network"), Some(ms(5)));
    assert_eq!(network.total(), ms(145));
    assert_eq!(network.stages().len(), 3);
    assert_eq!(align(&[local, network]), vec![ms(35), Duration::ZERO]);
    assert!(align(&[]).is_empty());
}
