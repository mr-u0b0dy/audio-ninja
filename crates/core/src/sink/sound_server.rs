// SPDX-License-Identifier: Apache-2.0

//! The Bluetooth outputs of PipeWire or PulseAudio (Linux), classic and LE
//! Audio, named `bluetooth:<address>`, or `bluetooth:set_<set>` for earbuds
//! that are a device each.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::local::{as_used, fit, Link};
use super::{
    consume_into, ring_capacity, too_few_channels, ChannelOrder, LocalOutput, RingSink,
    SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink, BLUETOOTH_PREFIX,
};
use crate::input::InputError;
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

/// What the server said last. PipeWire can answer nothing for a second or more
/// while it connects to a Bluetooth device, as it does when it starts to play.
static LAST: Mutex<Vec<BluetoothOutput>> = Mutex::new(Vec::new());

fn outputs() -> Result<Vec<BluetoothOutput>, InputError> {
    latest(bluetooth_outputs(), &LAST)
}

fn latest(
    answer: Result<Vec<BluetoothOutput>, InputError>,
    last: &Mutex<Vec<BluetoothOutput>>,
) -> Result<Vec<BluetoothOutput>, InputError> {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    match answer {
        Ok(outputs) => {
            last.clone_from(&outputs);
            Ok(outputs)
        }
        Err(e) => {
            // It isn't running.
            if matches!(e, InputError::BackendError(_)) {
                last.clear();
            }
            if last.is_empty() {
                return Err(e);
            }
            Ok(last.clone())
        }
    }
}

pub(super) fn list() -> Vec<SinkInfo> {
    // Without a sound server there are none.
    let outputs = outputs().unwrap_or_default();
    let used = outputs.iter().map(|o| as_used(describe(o), link(o)));
    used.collect()
}

fn find(id: &str) -> Result<BluetoothOutput, SinkError> {
    let key = id.strip_prefix(BLUETOOTH_PREFIX).unwrap_or_default();
    let outputs = outputs().map_err(|e| SinkError::Open {
        id: id.to_string(),
        reason: e.to_string(),
    })?;
    let found = outputs.into_iter().find(|o| o.key == key);
    found
        .or_else(|| BluetoothOutput::away(key))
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
    let failed = |e: InputError| SinkError::Open {
        id: id.to_string(),
        reason: e.to_string(),
    };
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
            if out.is_empty() {
                // Not connected yet: the engine has to know that nothing is queued.
                if shared.flush.swap(false, Ordering::AcqRel) {
                    let queued = consumer.slots();
                    if let Ok(chunk) = consumer.read_chunk(queued) {
                        chunk.commit_all();
                    }
                }
                return;
            }
            if let Some(at) = heard_at {
                let latency = at.saturating_duration_since(Instant::now());
                let latency = latency.as_nanos() as u64;
                shared.device_latency_ns.store(latency, Ordering::Relaxed);
            }
            consume_into(&mut consumer, &shared, out, CHANNELS, heard_at);
        })
    };
    let lost = {
        let shared = shared.clone();
        let label = output.label.clone();
        Box::new(move |why| {
            tracing::warn!("{label} (Bluetooth) is gone, and plays again when it is back: {why}");
            shared.device_errors.fetch_add(1, Ordering::Relaxed);
        })
    };
    let playback =
        play_on(output.key.clone(), sample_rate, CHANNELS, fill, lost).map_err(failed)?;
    let sink = RingSink {
        #[cfg(feature = "anc")]
        overlay: None,
        info,
        sample_rate,
        producer,
        shared,
        _backend: Box::new(playback),
    };
    Ok(fit(sink, used))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_busy_server_keeps_its_outputs() {
        let last = Mutex::new(Vec::new());
        let busy = || Err(InputError::CaptureFailed("no answer in time".into()));
        let gone = || Err(InputError::BackendError("none is running".into()));
        assert!(latest(busy(), &last).is_err(), "nothing is known yet");

        let patio = BluetoothOutput {
            key: "AA:BB:CC:00:00:01".into(),
            name: "bluez_output.AA_BB_CC_00_00_01.1".into(),
            label: "Patio".into(),
            le_audio: true,
        };
        let known = vec![patio];
        assert_eq!(latest(Ok(known.clone()), &last).unwrap(), known);
        assert_eq!(latest(busy(), &last).unwrap(), known);
        assert!(latest(gone(), &last).is_err());
        assert!(latest(busy(), &last).is_err());
        latest(Ok(known), &last).unwrap();
        assert_eq!(latest(Ok(Vec::new()), &last).unwrap(), [], "switched off");
    }

    /// So that saved zones come back while a speaker is off.
    #[test]
    fn test_one_that_is_away_can_be_used() {
        for (key, le_audio) in [("AA:BB:CC:00:00:01", false), ("set_0123456789ab", true)] {
            let away = BluetoothOutput::away(key).unwrap();
            assert_eq!((&*away.key, away.le_audio), (key, le_audio));
        }
        for key in ["", "set_", "aa:bb:cc:00:00:01", "AA:BB", "Patio"] {
            assert_eq!(BluetoothOutput::away(key), None, "{key}");
        }
    }

    #[test]
    fn test_how_an_output_is_described() {
        let output = |le_audio| BluetoothOutput {
            key: "set_0123456789ab".into(),
            name: "bluez_output.AA_BB_CC_00_00_01.9".into(),
            label: "Earbuds".into(),
            le_audio,
        };
        let info = as_used(describe(&output(true)), link(&output(true)));
        assert_eq!(info.id, "bluetooth:set_0123456789ab");
        assert_eq!(info.name, "Earbuds");
        assert!(super::super::is_local(&info.id));
        assert!(info.capabilities.stereo_zone);
        assert!(info.local.unwrap().le_audio);
        let info = as_used(describe(&output(false)), link(&output(false)));
        assert!(info.local.is_some_and(|l| l.bluetooth && !l.le_audio));
    }
}
