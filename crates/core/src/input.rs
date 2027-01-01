// SPDX-License-Identifier: Apache-2.0

//! Audio input abstraction for capturing from multiple sources
//!
//! Supports three primary input sources:
//! 1. **System Audio**: whatever the computer plays, see [`crate::system_audio`]
//! 2. **Application Audio**: App-specific audio routing (deferred to Phase 2)
//! 3. **External Devices**: Microphones, line-in, USB devices, etc.
//!
//! Architecture:
//! - `InputDevice`: Device information and capabilities
//! - `InputSource`: Enum representing the three input source types
//! - `CaptureStream`: Trait for implementing capture backends (ALSA, PulseAudio)
//! - `InputManager`: Main interface for device enumeration and stream setup

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use thiserror::Error;

use crate::microphone::Hearing;
use crate::system_audio;
#[cfg(feature = "audio-backends")]
use crate::{cpal_devices, device_names::unique};

/// Input device errors
#[derive(Debug, Error)]
pub enum InputError {
    #[error("device not found: {0}")]
    DeviceNotFound(String),

    #[error("device busy: {0}")]
    DeviceBusy(String),

    #[error("invalid format: {0}")]
    InvalidFormat(String),

    #[error("capture failed: {0}")]
    CaptureFailed(String),

    #[error("backend error: {0}")]
    BackendError(String),

    /// The microphone of another device, in words for the person.
    #[error("{0}")]
    Remote(String),

    #[error("io error: {0}")]
    IoError(#[from] std::io::Error),
}

/// Input source for audio capture
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum InputSource {
    /// System audio loopback device (captures all system audio)
    System { device_name: String },

    /// Application-specific audio routing (Phase 2)
    Application {
        app_name: String,
        device_name: String,
    },

    /// External device (microphone, line-in, USB device, etc.)
    External {
        device_name: String,
        device_id: String,
    },
}

impl InputSource {
    pub fn device_name(&self) -> &str {
        match self {
            InputSource::System { device_name } => device_name,
            InputSource::Application { device_name, .. } => device_name,
            InputSource::External { device_name, .. } => device_name,
        }
    }

    pub fn source_type(&self) -> &str {
        match self {
            InputSource::System { .. } => "system",
            InputSource::Application { .. } => "application",
            InputSource::External { .. } => "external",
        }
    }
}

/// Audio input device information
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputDevice {
    /// What it is chosen by: [`system_audio::DEVICE`] for what the computer
    /// plays, `input_N` or the name of a monitor
    pub id: String,

    /// Human-readable device name
    pub name: String,

    /// Device type (e.g., "microphone", "line-in", "usb-audio", "loopback")
    pub device_type: String,

    /// Maximum input channels supported
    pub max_channels: u32,

    /// Supported sample rates (Hz)
    pub sample_rates: Vec<u32>,

    /// Is this device currently available/connected
    pub available: bool,

    /// Default sample rate for this device
    pub default_sample_rate: u32,
}

impl InputDevice {
    pub fn new(
        id: String,
        name: String,
        device_type: String,
        max_channels: u32,
        default_sample_rate: u32,
    ) -> Self {
        Self {
            id,
            name,
            device_type,
            max_channels,
            sample_rates: vec![48000, 44100, 96000],
            available: true,
            default_sample_rate,
        }
    }
}

/// Audio capture callback type: receives PCM frames \[channel\]\[sample\]
pub type CaptureCallback = Arc<dyn Fn(&[Vec<f32>]) + Send + Sync>;

/// Trait for audio capture implementations (ALSA, PulseAudio backends)
pub trait CaptureStream: Send + Sync {
    /// Start capturing audio
    fn start(&mut self) -> Result<(), InputError>;

    /// Stop capturing audio
    fn stop(&mut self) -> Result<(), InputError>;

    /// Check if stream is currently active
    fn is_running(&self) -> bool;

    /// Get current stream sample rate
    fn sample_rate(&self) -> u32;

    /// Get number of input channels
    fn channels(&self) -> u32;

    /// Get latency in milliseconds
    fn latency_ms(&self) -> f32;
}

/// Capture stream status
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CaptureStatus {
    pub is_running: bool,
    pub sample_rate: u32,
    pub channels: u32,
    pub latency_ms: f32,
    pub frames_captured: u64,
}

/// Input manager for device enumeration and stream setup
pub struct InputManager {
    devices: Vec<InputDevice>,
    active_source: Option<InputSource>,
}

impl InputManager {
    pub fn new() -> Self {
        Self {
            devices: Vec::new(),
            active_source: None,
        }
    }

    /// Enumerate all available input devices
    // Each cfg branch returns early; clippy only sees one of them.
    #[cfg_attr(feature = "audio-backends", allow(clippy::needless_return))]
    pub fn enumerate_devices(&mut self) -> Result<Vec<InputDevice>, InputError> {
        #[cfg(feature = "audio-backends")]
        {
            self.devices = cpal_enumerate_input_devices()?;
            return Ok(self.devices.clone());
        }

        #[cfg(not(feature = "audio-backends"))]
        {
            // Mock devices for testing without real audio backends
            self.devices = vec![
                InputDevice::new(
                    system_audio::DEVICE.to_string(),
                    system_audio::DEVICE_NAME.to_string(),
                    "loopback".to_string(),
                    2,
                    48000,
                ),
                InputDevice::new(
                    "default".to_string(),
                    "Default Microphone".to_string(),
                    "microphone".to_string(),
                    1,
                    48000,
                ),
            ];
            Ok(self.devices.clone())
        }
    }

    /// Get list of system loopback devices
    pub fn get_loopback_devices(&self) -> Vec<InputDevice> {
        self.devices
            .iter()
            .filter(|d| d.device_type == "loopback")
            .cloned()
            .collect()
    }

    /// Get list of external input devices
    pub fn get_external_devices(&self) -> Vec<InputDevice> {
        self.devices
            .iter()
            .filter(|d| d.device_type != "loopback")
            .cloned()
            .collect()
    }

    /// Find device by ID
    pub fn find_device(&self, device_id: &str) -> Option<InputDevice> {
        self.devices.iter().find(|d| d.id == device_id).cloned()
    }

    /// [`Self::find_device`] by ID or name. Looks for devices again if it
    /// isn't known: nobody may have asked for the list yet.
    fn look_up(&mut self, device: &str) -> Result<InputDevice, InputError> {
        let known = |m: &Self| {
            let by_name = || m.devices.iter().find(|d| d.name == device).cloned();
            m.find_device(device).or_else(by_name)
        };
        if let Some(found) = known(self) {
            return Ok(found);
        }
        self.enumerate_devices()?;
        known(self).ok_or_else(|| InputError::DeviceNotFound(device.to_string()))
    }

    /// Select system audio loopback as input source
    pub fn select_system_audio(&mut self) -> Result<InputSource, InputError> {
        if self.get_loopback_devices().is_empty() {
            self.enumerate_devices()?;
        }
        let loopback_devices = self.get_loopback_devices();
        if loopback_devices.is_empty() {
            return Err(InputError::DeviceNotFound(
                "No system loopback device found".to_string(),
            ));
        }

        let source = InputSource::System {
            device_name: loopback_devices[0].name.clone(),
        };
        self.active_source = Some(source.clone());
        Ok(source)
    }

    /// Select external device as input source, by its ID or name
    pub fn select_external_device(&mut self, device_id: &str) -> Result<InputSource, InputError> {
        let device = self.look_up(device_id)?;

        let source = InputSource::External {
            device_name: device.name.clone(),
            device_id: device.id.clone(),
        };
        self.active_source = Some(source.clone());
        Ok(source)
    }

    /// Get currently active input source
    pub fn active_source(&self) -> Option<&InputSource> {
        self.active_source.as_ref()
    }

    /// Clear active input source
    pub fn clear_source(&mut self) {
        self.active_source = None;
    }
}

impl Default for InputManager {
    fn default() -> Self {
        Self::new()
    }
}

// ===== cpal Backend for Real Device Enumeration =====
/// The input devices, by the names they are listed and found under.
#[cfg(feature = "audio-backends")]
fn cpal_inputs(host: &cpal::Host) -> Result<Vec<(String, cpal::Device)>, InputError> {
    let devices = cpal_devices::inputs(host)
        .map_err(|e| InputError::BackendError(format!("Failed to enumerate devices: {}", e)))?;
    let mut named: Vec<(String, cpal::Device)> = Vec::new();
    for (idx, device) in devices.into_iter().enumerate() {
        let name = cpal_devices::name(&device).unwrap_or_else(|| format!("Input Device {}", idx));
        let name = unique(&name, |name| named.iter().any(|(known, _)| known == name));
        named.push((name, device));
    }
    Ok(named)
}

#[cfg(feature = "audio-backends")]
fn cpal_enumerate_input_devices() -> Result<Vec<InputDevice>, InputError> {
    use cpal::traits::DeviceTrait;

    let host = cpal::default_host();
    let mut devices = Vec::new();

    // Captured by `system_audio`, not by cpal.
    let mut system = InputDevice::new(
        system_audio::DEVICE.to_string(),
        system_audio::DEVICE_NAME.to_string(),
        "loopback".to_string(),
        2,
        48000,
    );
    system.available = system_audio::status().available;
    devices.push(system);

    // Enumerate real input devices
    for (idx, (name, device)) in cpal_inputs(&host)?.into_iter().enumerate() {
        let config = device.default_input_config().ok();
        let (mut channels, sample_rate) = config
            .map(|c| (c.channels() as u32, c.sample_rate()))
            .unwrap_or((2, 48000));

        let device_type = if name.to_lowercase().contains("mic") {
            "microphone"
        } else if name.to_lowercase().contains("usb") {
            "usb-audio"
        } else if name.to_lowercase().contains("line") {
            "line-in"
        } else {
            "audio-input"
        };

        let mut supported_rates = vec![];
        if let Ok(configs) = device.supported_input_configs() {
            for cfg in configs {
                channels = channels.max(cfg.channels().into());
                for rate in &[44100u32, 48000, 96000, 192000] {
                    if *rate >= cfg.min_sample_rate()
                        && *rate <= cfg.max_sample_rate()
                        && !supported_rates.contains(rate)
                    {
                        supported_rates.push(*rate);
                    }
                }
            }
        }
        if supported_rates.is_empty() {
            supported_rates = vec![48000, 44100, 96000];
        }

        let mut input_device = InputDevice::new(
            format!("input_{}", idx),
            name,
            device_type.to_string(),
            channels,
            sample_rate,
        );
        input_device.sample_rates = supported_rates;
        devices.push(input_device);
    }
    devices.extend(system_audio::monitors());

    Ok(devices)
}

/// Owns a running `cpal::Stream` so it can move between threads. cpal
/// marks `Stream` `!Send` and `!Sync` for portability: some backends do not
/// allow the handle to be used from another thread.
#[cfg(feature = "audio-backends")]
#[allow(dead_code)] // held only to keep the stream alive; never read
struct SendSyncStream(cpal::Stream);
// SAFETY: once wrapped, the stream is never used again, only dropped. The
// wrapper has no methods, and its field is only moved or dropped, through
// ownership or `&mut` access, so two threads never touch it at once.
// `Send` lets the stream be built on one thread and dropped on another: the
// live input builds it on a blocking worker and the engine thread drops
// it. That relies on the backend accepting a drop from another thread,
// which cpal does not promise. Owning the stream on one thread would remove
// the assumption.
#[cfg(feature = "audio-backends")]
unsafe impl Send for SendSyncStream {}
// SAFETY: a shared reference exposes nothing (no methods, private field),
// so sharing one between threads cannot reach the stream.
#[cfg(feature = "audio-backends")]
unsafe impl Sync for SendSyncStream {}

/// CaptureStream implementation backed by cpal
#[cfg(feature = "audio-backends")]
pub struct CpalCaptureStream {
    stream: Option<SendSyncStream>,
    sample_rate: u32,
    channels: u32,
    running: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Shared ring buffer for captured audio (interleaved f32)
    buffer: std::sync::Arc<std::sync::Mutex<Vec<f32>>>,
}

#[cfg(feature = "audio-backends")]
impl CpalCaptureStream {
    /// Create a new capture stream for a device by index
    ///
    /// `device_index` selects the input device (0 = first real device after loopback).
    /// The stream is created but not started until `start()` is called.
    pub fn new(device_index: usize, sample_rate: u32, channels: u32) -> Result<Self, InputError> {
        use cpal::traits::HostTrait;

        let host = cpal::default_host();
        let _device = host
            .input_devices()
            .map_err(|e| InputError::BackendError(format!("enumerate failed: {e}")))?
            .nth(device_index)
            .ok_or_else(|| {
                InputError::DeviceNotFound(format!("device index {} not found", device_index))
            })?;

        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::with_capacity(
            sample_rate as usize * channels as usize,
        )));

        Ok(Self {
            stream: None,
            sample_rate,
            channels,
            running,
            buffer,
        })
    }

    /// Create using the default input device
    pub fn default_device(sample_rate: u32, channels: u32) -> Result<Self, InputError> {
        use cpal::traits::HostTrait;

        let host = cpal::default_host();
        let _device = host
            .default_input_device()
            .ok_or_else(|| InputError::DeviceNotFound("no default input device".to_string()))?;

        let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::with_capacity(
            sample_rate as usize * channels as usize,
        )));

        Ok(Self {
            stream: None,
            sample_rate,
            channels,
            running,
            buffer,
        })
    }

    /// Read captured samples from the ring buffer, draining it
    pub fn read_captured(&self) -> Vec<f32> {
        let mut buf = self.buffer.lock().unwrap();
        std::mem::take(&mut *buf)
    }
}

#[cfg(feature = "audio-backends")]
impl CaptureStream for CpalCaptureStream {
    fn start(&mut self) -> Result<(), InputError> {
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
        use cpal::StreamConfig;

        if self.running.load(std::sync::atomic::Ordering::SeqCst) {
            return Ok(()); // already running
        }

        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or_else(|| InputError::DeviceNotFound("no default input device".to_string()))?;

        let config = StreamConfig {
            channels: self.channels as u16,
            sample_rate: self.sample_rate,
            buffer_size: cpal::BufferSize::Default,
        };

        let buffer = self.buffer.clone();
        let running = self.running.clone();

        let stream = device
            .build_input_stream(
                config,
                move |data: &[f32], _: &cpal::InputCallbackInfo| {
                    if running.load(std::sync::atomic::Ordering::Relaxed) {
                        if let Ok(mut buf) = buffer.lock() {
                            // Cap buffer size to avoid unbounded growth (~2 seconds)
                            const MAX_SAMPLES: usize = 48000 * 2 * 2;
                            if buf.len() + data.len() > MAX_SAMPLES {
                                let drain = (buf.len() + data.len()) - MAX_SAMPLES;
                                buf.drain(..drain);
                            }
                            buf.extend_from_slice(data);
                        }
                    }
                },
                |err| {
                    eprintln!("[audio-ninja] capture error: {}", err);
                },
                None,
            )
            .map_err(|e| InputError::CaptureFailed(format!("build stream: {e}")))?;

        stream
            .play()
            .map_err(|e| InputError::CaptureFailed(format!("play: {e}")))?;

        self.running
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.stream = Some(SendSyncStream(stream));
        Ok(())
    }

    fn stop(&mut self) -> Result<(), InputError> {
        self.running
            .store(false, std::sync::atomic::Ordering::SeqCst);
        // Dropping the stream stops playback
        self.stream = None;
        Ok(())
    }

    fn is_running(&self) -> bool {
        self.running.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn channels(&self) -> u32 {
        self.channels
    }

    fn latency_ms(&self) -> f32 {
        // Default buffer latency estimate; cpal doesn't expose exact latency
        // 256 frames at 48kHz ≈ 5.3ms
        256.0 / self.sample_rate as f32 * 1000.0
    }
}

// ===== Recording =====

/// The longest recording kept, so a forgotten recorder cannot fill memory.
pub const MAX_RECORDING_SECONDS: u32 = 600;

/// A running mono recording; dropping it stops recording.
pub trait Recorder: Send {
    fn sample_rate(&self) -> u32;
    /// What was recorded so far, from sample `from` on. Recording goes on.
    fn read_from(&self, from: usize) -> Result<Vec<f32>, InputError>;
    /// Stop and return what was recorded (the first channel).
    fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError>;
    /// What is known about the microphone.
    fn hearing(&self) -> Hearing {
        Hearing::Unknown
    }
}

/// Start recording from an input device at `sample_rate`.
///
/// `device` is an id from [`InputManager::enumerate_devices`] (`input_N`), a
/// device name, or `None` for the system default. The device must support
/// `sample_rate`: recordings are compared sample by sample with what was
/// played, so no resampling happens here.
pub fn open_recorder(
    device: Option<&str>,
    sample_rate: u32,
) -> Result<Box<dyn Recorder>, InputError> {
    #[cfg(feature = "audio-backends")]
    {
        cpal_recorder::open(device, sample_rate)
    }
    #[cfg(not(feature = "audio-backends"))]
    {
        let _ = (device, sample_rate);
        Err(InputError::BackendError(
            "this build has no audio backends; rebuild with the audio-backends feature".into(),
        ))
    }
}

/// Start capturing from an input device for live playback through the
/// engine: up to 8 channels (stereo preferred) at `sample_rate`, keeping
/// about `target_ms` queued. `device` is as for [`open_recorder`], or
/// [`system_audio::DEVICE`] for what the computer plays.
pub fn open_live_input(
    device: Option<&str>,
    sample_rate: u32,
    target_ms: u32,
) -> Result<crate::live::LiveInput, InputError> {
    if let Some(name) = device {
        if system_audio::is_system(name) {
            return system_audio::open(sample_rate, target_ms);
        }
        if let Some(input) = system_audio::open_monitor(name, sample_rate, target_ms) {
            return input;
        }
    }
    #[cfg(feature = "audio-backends")]
    {
        cpal_recorder::open_live(device, sample_rate, target_ms)
    }
    #[cfg(not(feature = "audio-backends"))]
    {
        let _ = (device, sample_rate, target_ms);
        Err(InputError::BackendError(
            "this build has no audio backends; rebuild with the audio-backends feature".into(),
        ))
    }
}

/// The output that [`open_loopback`] captures: the default one.
#[cfg(all(target_os = "windows", feature = "audio-backends"))]
pub(crate) fn loopback_output() -> Option<String> {
    use cpal::traits::HostTrait;
    cpal_devices::name(&cpal::default_host().default_output_device()?)
}

/// Capture what the default output plays. WASAPI does that when an output
/// is opened as an input.
#[cfg(all(target_os = "windows", feature = "audio-backends"))]
pub(crate) fn open_loopback(
    sample_rate: u32,
    target_ms: u32,
) -> Result<crate::live::LiveInput, InputError> {
    cpal_recorder::open_loopback(sample_rate, target_ms)
}

/// The names of the input devices.
#[cfg(all(target_os = "macos", feature = "audio-backends"))]
pub(crate) fn input_names() -> Vec<String> {
    cpal_devices::inputs(&cpal::default_host())
        .map(|devices| devices.iter().filter_map(cpal_devices::name).collect())
        .unwrap_or_default()
}

#[cfg(feature = "audio-backends")]
mod cpal_recorder {
    use super::{InputError, Recorder, SendSyncStream, MAX_RECORDING_SECONDS};
    use crate::cpal_devices;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{SampleFormat, SizedSample, StreamConfig};
    use std::sync::{Arc, Mutex};

    struct CpalRecorder {
        _stream: SendSyncStream,
        rate: u32,
        samples: Arc<Mutex<Vec<f32>>>,
        error: Arc<Mutex<Option<String>>>,
    }

    impl Recorder for CpalRecorder {
        fn sample_rate(&self) -> u32 {
            self.rate
        }

        fn read_from(&self, from: usize) -> Result<Vec<f32>, InputError> {
            if let Some(e) = self.error.lock().ok().and_then(|e| e.clone()) {
                return Err(InputError::CaptureFailed(e));
            }
            let samples = self.samples.lock().unwrap();
            Ok(samples.get(from..).unwrap_or_default().to_vec())
        }

        fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError> {
            let me = *self;
            drop(me._stream);
            if let Some(e) = me.error.lock().ok().and_then(|mut e| e.take()) {
                return Err(InputError::CaptureFailed(e));
            }
            let samples = std::mem::take(&mut *me.samples.lock().unwrap());
            Ok(samples)
        }
    }

    /// The device and the name it is listed under.
    fn find_device(
        host: &cpal::Host,
        device: Option<&str>,
    ) -> Result<(String, cpal::Device), InputError> {
        let Some(want) = device else {
            let device = host
                .default_input_device()
                .ok_or_else(|| InputError::DeviceNotFound("no default input device".into()))?;
            let name = cpal_devices::name(&device).unwrap_or_else(|| "input device".into());
            return Ok((name, device));
        };
        let devices = super::cpal_inputs(host)?;
        if let Some(index) = want
            .strip_prefix("input_")
            .and_then(|n| n.parse::<usize>().ok())
        {
            if let Some(d) = devices.get(index) {
                return Ok(d.clone());
            }
        }
        devices
            .into_iter()
            .find(|(name, _)| name == want)
            .ok_or_else(|| InputError::DeviceNotFound(want.to_string()))
    }

    pub(super) fn open(device: Option<&str>, rate: u32) -> Result<Box<dyn Recorder>, InputError> {
        let host = cpal::default_host();
        let (name, device) = find_device(&host, device)?;
        let mut ranges: Vec<_> = device
            .supported_input_configs()
            .map_err(|e| InputError::BackendError(format!("{name}: {e}")))?
            .filter(|c| c.min_sample_rate() <= rate && rate <= c.max_sample_rate())
            .filter(|c| {
                matches!(
                    c.sample_format(),
                    SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
                )
            })
            .collect();
        ranges.sort_by_key(|c| (c.sample_format() != SampleFormat::F32, c.channels()));
        let range = ranges.into_iter().next().ok_or_else(|| {
            InputError::InvalidFormat(format!("{name} cannot record at {rate} Hz"))
        })?;
        let format = range.sample_format();
        let config = StreamConfig {
            buffer_size: cpal_devices::buffer_size(&range, rate, PERIOD_MS),
            ..range.with_sample_rate(rate).config()
        };

        let samples = Arc::new(Mutex::new(Vec::with_capacity(rate as usize * 30)));
        let error = Arc::new(Mutex::new(None));
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, config, &samples, &error),
            SampleFormat::I16 => build::<i16>(&device, config, &samples, &error),
            _ => build::<u16>(&device, config, &samples, &error),
        }?;
        stream
            .play()
            .map_err(|e| InputError::CaptureFailed(format!("{name}: {e}")))?;
        Ok(Box::new(CpalRecorder {
            _stream: SendSyncStream(stream),
            rate,
            samples,
            error,
        }))
    }

    /// How much audio a device hands over at a time, where that can be chosen.
    const PERIOD_MS: u32 = 25;

    /// Most channels a live input captures.
    const MAX_LIVE_CHANNELS: u16 = 8;

    pub(super) fn open_live(
        device: Option<&str>,
        rate: u32,
        target_ms: u32,
    ) -> Result<crate::live::LiveInput, InputError> {
        let host = cpal::default_host();
        let (name, device) = find_device(&host, device)?;
        let configs = device
            .supported_input_configs()
            .map_err(|e| InputError::BackendError(format!("{name}: {e}")))?;
        #[allow(unused_mut)] // set on macOS only
        let mut input = play_live(&device, &name, configs, rate, target_ms)?;
        // What is played to a virtual device comes back in here.
        #[cfg(target_os = "macos")]
        if let Some(output) =
            cpal_devices::name(&device).filter(|n| crate::system_audio::is_virtual_device(n))
        {
            input.set_captures(output);
        }
        Ok(input)
    }

    #[cfg(target_os = "windows")]
    pub(super) fn open_loopback(
        rate: u32,
        target_ms: u32,
    ) -> Result<crate::live::LiveInput, InputError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| InputError::DeviceNotFound("no sound output to capture".into()))?;
        let name = cpal_devices::name(&device).unwrap_or_else(|| "default output".into());
        // An output has no input formats: it is captured in one it plays.
        let configs = device
            .supported_output_configs()
            .map_err(|e| InputError::BackendError(format!("{name}: {e}")))?;
        let mut input = play_live(&device, &name, configs, rate, target_ms)?;
        input.set_captures(name);
        Ok(input)
    }

    /// Capture from `device` in the best of `configs`.
    fn play_live(
        device: &cpal::Device,
        name: &str,
        configs: impl Iterator<Item = cpal::SupportedStreamConfigRange>,
        rate: u32,
        target_ms: u32,
    ) -> Result<crate::live::LiveInput, InputError> {
        let mut ranges: Vec<_> = configs
            .filter(|c| c.min_sample_rate() <= rate && rate <= c.max_sample_rate())
            .filter(|c| c.channels() <= MAX_LIVE_CHANNELS)
            .filter(|c| {
                matches!(
                    c.sample_format(),
                    SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
                )
            })
            .collect();
        ranges.sort_by_key(|c| {
            (
                c.channels() != 2,
                c.sample_format() != SampleFormat::F32,
                c.channels(),
            )
        });
        let range = ranges.into_iter().next().ok_or_else(|| {
            InputError::InvalidFormat(format!("{name} cannot record at {rate} Hz"))
        })?;
        let format = range.sample_format();
        let config = StreamConfig {
            buffer_size: cpal_devices::buffer_size(&range, rate, PERIOD_MS),
            ..range.with_sample_rate(rate).config()
        };
        let channels = config.channels as usize;
        let (writer, mut input) = crate::live::channel(name, rate, channels, target_ms);
        let stream = match format {
            SampleFormat::F32 => build_live::<f32>(device, config, writer),
            SampleFormat::I16 => build_live::<i16>(device, config, writer),
            _ => build_live::<u16>(device, config, writer),
        }?;
        stream
            .play()
            .map_err(|e| InputError::CaptureFailed(format!("{name}: {e}")))?;
        input.set_guard(Box::new(SendSyncStream(stream)));
        Ok(input)
    }

    fn build_live<T>(
        device: &cpal::Device,
        config: StreamConfig,
        writer: crate::live::LiveWriter,
    ) -> Result<cpal::Stream, InputError>
    where
        T: SizedSample,
        f32: cpal::FromSample<T>,
    {
        let channels = config.channels as usize;
        let writer = Arc::new(Mutex::new(writer));
        let errors = writer.clone();
        device
            .build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    // Uncontended: only this callback writes.
                    if let Ok(mut w) = writer.try_lock() {
                        w.push(data, channels, <f32 as cpal::FromSample<T>>::from_sample_);
                    }
                },
                move |e| {
                    if !cpal_devices::is_fault(&e) {
                        return;
                    }
                    if let Ok(w) = errors.lock() {
                        w.fail(e.to_string());
                    }
                },
                None,
            )
            .map_err(|e| InputError::CaptureFailed(format!("build stream: {e}")))
    }

    fn build<T>(
        device: &cpal::Device,
        config: StreamConfig,
        samples: &Arc<Mutex<Vec<f32>>>,
        error: &Arc<Mutex<Option<String>>>,
    ) -> Result<cpal::Stream, InputError>
    where
        T: SizedSample,
        f32: cpal::FromSample<T>,
    {
        let channels = config.channels as usize;
        let limit = (config.sample_rate * MAX_RECORDING_SECONDS) as usize;
        let samples = samples.clone();
        let error = error.clone();
        device
            .build_input_stream(
                config,
                move |data: &[T], _: &cpal::InputCallbackInfo| {
                    if let Ok(mut buf) = samples.lock() {
                        let room = limit.saturating_sub(buf.len());
                        buf.extend(
                            data.chunks(channels)
                                .take(room)
                                .map(|frame| <f32 as cpal::FromSample<T>>::from_sample_(frame[0])),
                        );
                    }
                },
                move |e| {
                    if !cpal_devices::is_fault(&e) {
                        return;
                    }
                    if let Ok(mut slot) = error.lock() {
                        slot.get_or_insert_with(|| e.to_string());
                    }
                },
                None,
            )
            .map_err(|e| InputError::CaptureFailed(format!("build stream: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_input_device_creation() {
        let device = InputDevice::new(
            "mic1".to_string(),
            "USB Microphone".to_string(),
            "microphone".to_string(),
            1,
            48000,
        );

        assert_eq!(device.id, "mic1");
        assert_eq!(device.name, "USB Microphone");
        assert_eq!(device.max_channels, 1);
        assert_eq!(device.default_sample_rate, 48000);
        assert!(device.available);
    }

    #[test]
    fn test_input_source_system() {
        let source = InputSource::System {
            device_name: "loopback".to_string(),
        };

        assert_eq!(source.source_type(), "system");
        assert_eq!(source.device_name(), "loopback");
    }

    #[test]
    fn test_input_source_external() {
        let source = InputSource::External {
            device_name: "USB Audio Device".to_string(),
            device_id: "hw:1,0".to_string(),
        };

        assert_eq!(source.source_type(), "external");
        assert_eq!(source.device_name(), "USB Audio Device");
    }

    #[test]
    fn test_input_manager_enumerate() {
        let mut manager = InputManager::new();
        let devices = manager.enumerate_devices().unwrap();

        assert!(!devices.is_empty());
        assert!(devices.iter().any(|d| d.device_type == "loopback"));
    }

    #[test]
    fn test_input_manager_loopback_devices() {
        let mut manager = InputManager::new();
        manager.enumerate_devices().unwrap();

        let loopback = manager.get_loopback_devices();
        assert!(!loopback.is_empty());
    }

    #[test]
    fn test_input_manager_select_system() {
        let mut manager = InputManager::new();
        manager.enumerate_devices().unwrap();

        let source = manager.select_system_audio().unwrap();
        assert_eq!(source.source_type(), "system");
        assert!(manager.active_source().is_some());
    }

    #[test]
    fn test_input_manager_select_external() {
        let mut manager = InputManager::new();
        manager.enumerate_devices().unwrap();

        let external_devices = manager.get_external_devices();
        if !external_devices.is_empty() {
            let device_id = external_devices[0].id.clone();
            let source = manager.select_external_device(&device_id).unwrap();

            assert_eq!(source.source_type(), "external");
            assert!(manager.active_source().is_some());
        }
    }

    #[test]
    fn test_input_manager_clear_source() {
        let mut manager = InputManager::new();
        manager.enumerate_devices().unwrap();
        manager.select_system_audio().unwrap();

        assert!(manager.active_source().is_some());

        manager.clear_source();
        assert!(manager.active_source().is_none());
    }
}
