// SPDX-License-Identifier: Apache-2.0

//! The Bluetooth outputs of PipeWire or PulseAudio (Linux), classic and LE
//! Audio, named `bluetooth:<address>`, or `bluetooth:set_<set>` for earbuds
//! that are a device each.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use super::local::{as_used, fit, Link};
use super::{
    consume_into, ring_capacity, too_few_channels, ChannelOrder, LocalOutput, RingSink,
    SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink, BLUETOOTH_PREFIX,
};
use crate::system_audio::{bluetooth_outputs, play_on, BluetoothOutput, Fill};

/// It is given stereo, and the server makes of it what the device takes.
const CHANNELS: usize = 2;
/// The server takes any rate.
const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

fn describe(output: &BluetoothOutput) -> SinkInfo {
    let id = format!("{BLUETOOTH_PREFIX}{}", output.key);
    SinkInfo {
        clock_domain: id.clone(),
        id,
        name: output.label.clone(),
        kind: SinkKind::LocalDevice,
        channels: CHANNELS,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels: CHANNELS,
            sample_rates: RATES.to_vec(),
            stereo_zone: false,
        },
        is_default: false,
        codec: None,
        local: Some(LocalOutput::wired(CHANNELS, ChannelOrder::Wave)),
    }
}

fn link(output: &BluetoothOutput) -> Link {
    if output.le_audio {
        Link::LeAudio
    } else {
        Link::Classic
    }
}

pub(super) fn list() -> Vec<SinkInfo> {
    let outputs = bluetooth_outputs();
    let used = outputs.iter().map(|o| as_used(describe(o), link(o)));
    used.collect()
}

fn find(id: &str) -> Result<BluetoothOutput, SinkError> {
    let key = id.strip_prefix(BLUETOOTH_PREFIX).unwrap_or_default();
    let mut outputs = bluetooth_outputs().into_iter();
    outputs
        .find(|o| o.key == key)
        .ok_or_else(|| SinkError::NotFound(id.to_string()))
}

/// A device as it is, and how it is connected.
pub(super) fn device(id: &str) -> Result<(SinkInfo, Link), SinkError> {
    let output = find(id)?;
    Ok((describe(&output), link(&output)))
}

pub(super) fn open(
    id: &str,
    sample_rate: u32,
    min_channels: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    let output = find(id)?;
    let info = describe(&output);
    let used = as_used(info.clone(), link(&output));
    too_few_channels(&used, min_channels)?;

    let (producer, mut consumer) =
        rtrb::RingBuffer::<f32>::new(ring_capacity(sample_rate, CHANNELS));
    let shared = Arc::new(SinkShared::default());
    let fill: Fill = {
        let shared = shared.clone();
        Box::new(move |out, heard_at| {
            if let Some(at) = heard_at {
                let latency = at.saturating_duration_since(Instant::now());
                let latency = latency.as_nanos() as u64;
                shared.device_latency_ns.store(latency, Ordering::Relaxed);
            }
            consume_into(&mut consumer, &shared, out, CHANNELS, heard_at);
        })
    };
    let ended = {
        let shared = shared.clone();
        Box::new(move |error| {
            tracing::warn!("the Bluetooth output stopped: {error}");
            shared.device_errors.fetch_add(1, Ordering::Relaxed);
        })
    };
    let playback =
        play_on(&output.name, sample_rate, CHANNELS, fill, ended).map_err(|e| SinkError::Open {
            id: id.to_string(),
            reason: e.to_string(),
        })?;
    let sink = RingSink {
        info,
        sample_rate,
        producer,
        shared,
        _backend: Box::new(playback),
    };
    Ok(fit(sink, used))
}
