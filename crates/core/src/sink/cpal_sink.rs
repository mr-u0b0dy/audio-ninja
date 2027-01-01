// SPDX-License-Identifier: Apache-2.0

//! Local audio devices through cpal, named `cpal:<device name>`.
//!
//! Devices are matched by name, which survives reboots and re-plugging better
//! than enumeration order. When two devices share a name, later ones get a
//! ` #2`, ` #3`, … suffix.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use super::local::{as_used, fit, Link};
use super::{
    bluetooth, consume_into, ring_capacity, too_few_channels, ChannelOrder, LocalOutput, OutputUse,
    RingSink, SinkCapabilities, SinkError, SinkInfo, SinkKind, SinkShared, SpeakerSink,
};
use crate::cpal_devices;
use crate::device_names::unique;

pub(crate) const PREFIX: &str = "cpal:";

const PROBE_RATES: [u32; 5] = [44_100, 48_000, 88_200, 96_000, 192_000];

/// Output devices with their unique sink ids. The host's default device is
/// always included: on ALSA it ("default", usually PipeWire or PulseAudio)
/// is not part of the enumeration.
fn devices() -> Vec<(String, cpal::Device)> {
    #[cfg(target_os = "linux")]
    super::alsa_speakers::look_at_cards();
    let host = cpal::default_host();
    let mut all = cpal_devices::outputs(&host).unwrap_or_default();
    if let Some(default) = host.default_output_device() {
        let name = cpal_devices::name(&default);
        if name.is_some() && !all.iter().any(|d| cpal_devices::name(d) == name) {
            all.insert(0, default);
        }
    }
    let mut out: Vec<(String, cpal::Device)> = Vec::new();
    for device in all {
        // Devices whose name cannot be read cannot be addressed; skip them.
        let Some(name) = cpal_devices::name(&device) else {
            continue;
        };
        let id = unique(&format!("{PREFIX}{name}"), |id| {
            out.iter().any(|(existing, _)| existing == id)
        });
        out.push((id, device));
    }
    out
}

/// cpal lists no more channels than this on ALSA.
const CPAL_MOST: usize = 64;

/// The order of a device's channels and, where the system tells, the number
/// of its speakers.
#[cfg(target_os = "linux")]
fn speakers(name: &str) -> (ChannelOrder, Option<usize>) {
    let speakers = super::alsa_speakers::of(name);
    (speakers.order, speakers.count)
}

#[cfg(not(target_os = "linux"))]
fn speakers(_name: &str) -> (ChannelOrder, Option<usize>) {
    (ChannelOrder::Wave, None)
}

fn describe(id: String, device: &cpal::Device, is_default: bool) -> Option<SinkInfo> {
    let channels = device.default_output_config().ok()?.channels() as usize;
    let mut max_channels = channels;
    let mut rates = Vec::new();
    if let Ok(configs) = device.supported_output_configs() {
        for cfg in configs {
            max_channels = max_channels.max(cfg.channels() as usize);
            for rate in PROBE_RATES {
                if (cfg.min_sample_rate()..=cfg.max_sample_rate()).contains(&rate)
                    && !rates.contains(&rate)
                {
                    rates.push(rate);
                }
            }
        }
    }
    rates.sort_unstable();
    let name = id[PREFIX.len()..].to_string();
    let (order, count) = speakers(&name);
    // More than any card has: the device takes whatever it is given.
    let known = max_channels < CPAL_MOST;
    let speaker_channels = count.unwrap_or(if known { max_channels } else { channels });
    Some(SinkInfo {
        clock_domain: id.clone(),
        id,
        name,
        kind: SinkKind::LocalDevice,
        channels,
        capabilities: SinkCapabilities {
            discrete_channels: true,
            max_channels,
            sample_rates: rates,
            stereo_zone: false,
        },
        is_default,
        codec: None,
        local: Some(LocalOutput::wired(
            speaker_channels.clamp(channels, max_channels),
            order,
        )),
    })
}

/// The default device's id. It is the first device with its name, so it
/// never carries a ` #n` suffix.
pub(super) fn default_id() -> Option<String> {
    let name = cpal_devices::name(&cpal::default_host().default_output_device()?)?;
    Some(format!("{PREFIX}{name}"))
}

pub(super) fn list() -> Vec<SinkInfo> {
    let default = default_id();
    let devices = devices();
    let bluetooth = bluetooth::Detector::new();
    devices
        .into_iter()
        .filter_map(|(id, device)| {
            let is_default = default.as_deref() == Some(id.as_str());
            let link = bluetooth.link(&cpal_devices::name(&device)?);
            Some(as_used(describe(id, &device, is_default)?, link))
        })
        .collect()
}

/// A device as it is, and how the system says it is connected.
pub(super) fn device(id: &str) -> Result<(SinkInfo, Link), SinkError> {
    let (_, info, link) = find(id)?;
    Ok((info, link))
}

fn find(id: &str) -> Result<(cpal::Device, SinkInfo, Link), SinkError> {
    let device = devices()
        .into_iter()
        .find(|(existing, _)| existing == id)
        .map(|(_, d)| d)
        .ok_or_else(|| SinkError::NotFound(id.to_string()))?;
    let is_default = default_id().as_deref() == Some(id);
    let info = describe(id.to_string(), &device, is_default).ok_or_else(|| SinkError::Open {
        id: id.to_string(),
        reason: "cannot query the device's output format".into(),
    })?;
    let name = cpal_devices::name(&device).unwrap_or_default();
    let link = bluetooth::Detector::new().link(&name);
    Ok((device, info, link))
}

struct SendStream(#[allow(dead_code)] cpal::Stream);

// SAFETY: same rationale as `crate::output::SendSyncStream`: the stream is
// created, kept and dropped by the thread that owns the sink and never used
// concurrently; the wrapper only lets the sink move into that thread.
unsafe impl Send for SendStream {}

/// Largest device callback converted in one pass; bigger ones are chunked.
const SCRATCH_FRAMES: usize = 8192;

/// How much audio a device asks for at a time, where that can be chosen.
const PERIOD_MS: u32 = 50;

/// Pick channels, sample format and buffer: at least `min_channels` (and the
/// device's default count), as few as possible, preferring `f32`, then
/// `i32`, then `i16`. Raw ALSA `hw`/`hdmi` devices often take integers only.
fn choose_config(
    device: &cpal::Device,
    min_channels: usize,
    sample_rate: u32,
) -> Option<(usize, cpal::SampleFormat, cpal::BufferSize)> {
    use cpal::SampleFormat::{F32, I16, I32};
    let rank = |f: cpal::SampleFormat| [F32, I32, I16].iter().position(|x| *x == f);
    let default_channels = device.default_output_config().ok()?.channels() as usize;
    let want = min_channels.max(default_channels);
    device
        .supported_output_configs()
        .ok()?
        .filter(|c| c.channels() as usize >= want)
        .filter(|c| (c.min_sample_rate()..=c.max_sample_rate()).contains(&sample_rate))
        .filter_map(|c| {
            Some((
                c.channels() as usize,
                rank(c.sample_format())?,
                c.sample_format(),
                cpal_devices::buffer_size(&c, sample_rate, PERIOD_MS),
            ))
        })
        .min_by_key(|(ch, r, ..)| (*ch, *r))
        .map(|(ch, _, f, buffer)| (ch, f, buffer))
}

fn build_stream<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut consumer: rtrb::Consumer<f32>,
    shared: Arc<SinkShared>,
    #[cfg(feature = "anc")] mut overlay: super::overlay::OverlayEnd,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let channels = config.channels as usize;
    // Allocated here, never in the callback.
    let mut scratch = vec![0.0f32; SCRATCH_FRAMES * channels];
    let err_shared = shared.clone();
    device.build_output_stream(
        config,
        move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
            let ts = info.timestamp();
            // `None` when the device doesn't say.
            let latency = ts.playback.checked_duration_since(ts.callback);
            if let Some(latency) = latency {
                shared
                    .device_latency_ns
                    .store(latency.as_nanos() as u64, Ordering::Relaxed);
            }
            // When this buffer's first frame will be heard.
            let mut heard_at = latency.map(|l| Instant::now() + l);
            #[cfg(feature = "anc")]
            let (from, mut frames) = (heard_at.unwrap_or_else(Instant::now), 0);
            for chunk in data.chunks_mut(scratch.len()) {
                let buf = &mut scratch[..chunk.len()];
                consume_into(&mut consumer, &shared, buf, channels, heard_at.take());
                #[cfg(feature = "anc")]
                {
                    let after = frames as f64 / f64::from(config.sample_rate);
                    frames += buf.len() / channels;
                    overlay.mix_into(
                        buf,
                        shared.running.load(Ordering::Acquire),
                        super::since_origin_ns(from + std::time::Duration::from_secs_f64(after)),
                    );
                }
                for (d, s) in chunk.iter_mut().zip(buf.iter()) {
                    *d = T::from_sample(*s);
                }
            }
        },
        move |error| {
            if cpal_devices::is_fault(&error) {
                err_shared.device_errors.fetch_add(1, Ordering::Relaxed);
            }
        },
        None,
    )
}

/// As wide as `speakers` speakers need, as far as the device has them.
pub(super) fn open_for_speakers(
    id: &str,
    sample_rate: u32,
    speakers: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    let (device, info, link) = find(id)?;
    let width = as_used(info.clone(), link).channels_for(speakers);
    if width <= info.channels {
        return open_device((device, info, link), sample_rate, 0);
    }
    // At another rate it may have the channels: let the caller go on to that.
    let refused = choose_config(&device, width, sample_rate).is_none();
    let elsewhere = PROBE_RATES
        .iter()
        .any(|rate| choose_config(&device, width, *rate).is_some());
    let wide = open_device((device, info, link), sample_rate, width);
    if wide.is_ok() || (refused && elsewhere) {
        return wide;
    }
    // Rather what it takes by default than nothing.
    open(id, sample_rate, 0)
}

pub(super) fn open(
    id: &str,
    sample_rate: u32,
    min_channels: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    open_device(find(id)?, sample_rate, min_channels)
}

fn open_device(
    (device, mut info, link): (cpal::Device, SinkInfo, Link),
    sample_rate: u32,
    min_channels: usize,
) -> Result<Box<dyn SpeakerSink>, SinkError> {
    let id = info.id.clone();
    let open_err = |reason: String| SinkError::Open {
        id: id.clone(),
        reason,
    };
    let used = as_used(info.clone(), link);
    // A zone or a single speaker takes the device as it comes, and is fitted
    // to its channels.
    let min_channels = match used.local.map(|l| l.use_as) {
        None | Some(OutputUse::Speakers) => min_channels,
        _ => {
            too_few_channels(&used, min_channels)?;
            0
        }
    };

    let (channels, format, buffer_size) = choose_config(&device, min_channels, sample_rate)
        .ok_or_else(|| {
            open_err(format!(
                "no output format with {} or more channels at {sample_rate} Hz; \
             resampling is not available yet",
                min_channels.max(info.channels)
            ))
        })?;
    info.channels = channels;

    let config = cpal::StreamConfig {
        channels: channels as u16,
        sample_rate,
        buffer_size,
    };
    let (producer, consumer) = rtrb::RingBuffer::<f32>::new(ring_capacity(sample_rate, channels));
    let shared = Arc::new(SinkShared::default());

    #[cfg(feature = "anc")]
    let (overlay, overlay_end) = super::overlay::overlay(sample_rate, channels);

    let build = match format {
        cpal::SampleFormat::I16 => build_stream::<i16>,
        cpal::SampleFormat::I32 => build_stream::<i32>,
        _ => build_stream::<f32>,
    };
    let stream = build(
        &device,
        config,
        consumer,
        shared.clone(),
        #[cfg(feature = "anc")]
        overlay_end,
    )
    .map_err(|e| open_err(format!("{sample_rate} Hz / {channels} ch / {format}: {e}")))?;
    // The stream runs continuously; `running` gates consumption so flushes
    // are always serviced.
    stream
        .play()
        .map_err(|e| open_err(format!("cannot start the stream: {e}")))?;

    let sink = RingSink {
        info,
        sample_rate,
        producer,
        shared,
        #[cfg(feature = "anc")]
        overlay: Some(Arc::new(overlay)),
        _backend: Box::new(SendStream(stream)),
    };
    Ok(fit(sink, used))
}
