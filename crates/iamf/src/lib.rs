// SPDX-License-Identifier: Apache-2.0

//! Safe wrapper around the AOM IAMF reference decoder (libiamf).
//!
//! [`Decoder`] turns a standalone IAMF bitstream (an IA Sequence, as in a
//! `.iamf` file) into interleaved PCM for one loudspeaker layout. libiamf
//! does the parsing, decoding (Opus, FLAC, LPCM), mixing of audio elements,
//! loudness handling and rendering to the chosen [`SoundSystem`].
//!
//! The C library is vendored and built from source by `audio-ninja-iamf-sys`.
//! This build does **not** decode AAC-LC (fdk-aac is not built for licence
//! reasons): such streams fail with [`Error::UnsupportedCodec`].
//!
//! ```no_run
//! use audio_ninja_iamf::{decode_all, DecoderConfig, SoundSystem};
//!
//! let bytes = std::fs::read("music.iamf")?;
//! let config = DecoderConfig { layout: SoundSystem::Surround5_1, ..Default::default() };
//! let stream = decode_all::<i16>(&bytes, &config)?;
//! println!("{} frames of {} channels at {} Hz",
//!          stream.frames(), stream.channels, stream.sample_rate);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! For streaming input, drive [`Decoder::configure`] until it returns
//! [`Configure::Ready`], then call [`Decoder::decode`] with the remaining
//! bytes and [`Decoder::flush`] at the end of the stream.

#![deny(missing_docs)]

use audio_ninja_iamf_sys as sys;
use std::ffi::{c_void, CStr};
use std::marker::PhantomData;
use std::ptr::NonNull;

mod types;

pub use types::{
    AudioElementInfo, Codec, ElementPresentationInfo, ElementType, MixPresentationInfo, Profile,
    SoundSystem, StreamInfo,
};

/// A libiamf return code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// `IAMF_ERR_BAD_ARG`: an argument was invalid.
    BadArg,
    /// `IAMF_ERR_BUFFER_TOO_SMALL`: more input is needed.
    BufferTooSmall,
    /// `IAMF_ERR_INTERNAL`: an internal decoder error.
    Internal,
    /// `IAMF_ERR_INVALID_PACKET`: the bitstream is malformed.
    InvalidPacket,
    /// `IAMF_ERR_INVALID_STATE`: the decoder needs to be configured again.
    InvalidState,
    /// `IAMF_ERR_UNIMPLEMENTED`: a feature this build does not support.
    Unimplemented,
    /// `IAMF_ERR_ALLOC_FAIL`: out of memory.
    AllocFail,
    /// `IAMF_ERR_PENDING`: the operation is not complete yet.
    Pending,
    /// Any other negative value.
    Unknown(i32),
}

impl ErrorCode {
    /// Maps a negative libiamf return value to an error code.
    pub fn from_raw(code: i32) -> Self {
        match code {
            sys::IAMF_ERR_BAD_ARG => Self::BadArg,
            sys::IAMF_ERR_BUFFER_TOO_SMALL => Self::BufferTooSmall,
            sys::IAMF_ERR_INTERNAL => Self::Internal,
            sys::IAMF_ERR_INVALID_PACKET => Self::InvalidPacket,
            sys::IAMF_ERR_INVALID_STATE => Self::InvalidState,
            sys::IAMF_ERR_UNIMPLEMENTED => Self::Unimplemented,
            sys::IAMF_ERR_ALLOC_FAIL => Self::AllocFail,
            sys::IAMF_ERR_PENDING => Self::Pending,
            other => Self::Unknown(other),
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BadArg => f.write_str("bad argument"),
            Self::BufferTooSmall => f.write_str("buffer too small"),
            Self::Internal => f.write_str("internal error"),
            Self::InvalidPacket => f.write_str("invalid packet"),
            Self::InvalidState => f.write_str("invalid state"),
            Self::Unimplemented => f.write_str("not implemented"),
            Self::AllocFail => f.write_str("allocation failed"),
            Self::Pending => f.write_str("pending"),
            Self::Unknown(c) => write!(f, "error code {c}"),
        }
    }
}

/// Errors from the IAMF decoder.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// libiamf could not create a decoder.
    #[error("libiamf could not create a decoder")]
    OpenFailed,
    /// A libiamf call failed.
    #[error("libiamf {op} failed: {code}")]
    Library {
        /// The libiamf function that failed (without the `IAMF_decoder_` prefix).
        op: &'static str,
        /// What it returned.
        code: ErrorCode,
    },
    /// The stream needs a codec this build does not include (AAC-LC).
    #[error("the stream uses {codec}, which this build cannot decode")]
    UnsupportedCodec {
        /// Codec name, e.g. `"AAC-LC"`.
        codec: &'static str,
    },
    /// The input ended before the stream's descriptor OBUs were complete.
    #[error("input ended before the IAMF descriptors were complete")]
    Truncated,
    /// The output buffer is smaller than one decoded frame.
    #[error("output buffer holds {got} samples but a frame needs {needed}")]
    OutputTooSmall {
        /// Samples needed ([`Decoder::frame_buffer_len`]).
        needed: usize,
        /// Samples given.
        got: usize,
    },
    /// `decode` or `flush` was called before `configure` returned `Ready`.
    #[error("the decoder has not been configured yet")]
    NotConfigured,
    /// One input slice is larger than libiamf accepts (over 2 GiB).
    #[error("an input slice of {0} bytes is too large")]
    InputTooLarge(usize),
    /// The stream changed (new descriptors); call `configure` again.
    #[error("the stream changed; configure the decoder again")]
    NeedsReconfigure,
}

/// Result alias for this crate.
pub type Result<T> = std::result::Result<T, Error>;

fn check(op: &'static str, ret: i32) -> Result<()> {
    if ret < 0 {
        Err(Error::Library {
            op,
            code: ErrorCode::from_raw(ret),
        })
    } else {
        Ok(())
    }
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for i16 {}
    impl Sealed for i32 {}
}

/// An output sample type: `i16` (16-bit) or `i32` (32-bit, full scale).
pub trait Sample: sealed::Sealed + Copy + Default + Send + 'static {
    /// Bit depth libiamf writes for this type.
    const BITS: u32;
    /// The sample as a float in -1.0..=1.0.
    fn to_f32(self) -> f32;
}

impl Sample for i16 {
    const BITS: u32 = 16;
    fn to_f32(self) -> f32 {
        f32::from(self) / 32_768.0
    }
}

impl Sample for i32 {
    const BITS: u32 = 32;
    fn to_f32(self) -> f32 {
        (self as f64 / 2_147_483_648.0) as f32
    }
}

/// Decoder settings, applied when the decoder is created.
#[derive(Debug, Clone, PartialEq)]
pub struct DecoderConfig {
    /// Loudspeaker layout to render to. Default: stereo.
    pub layout: SoundSystem,
    /// Highest IAMF profile to accept. `None` keeps libiamf's default
    /// (the most capable profile it supports).
    pub profile: Option<Profile>,
    /// Output sample rate. Default: the stream's own rate.
    pub sample_rate: OutputRate,
    /// Mix presentation to play. `None` lets libiamf pick the best match for
    /// the layout.
    pub mix_presentation_id: Option<u64>,
    /// Loudness normalisation target in LKFS (negative, e.g. -24.0).
    /// `None` turns normalisation off. Default: off.
    pub normalization_lkfs: Option<f32>,
    /// Peak limiter threshold in dBFS. `None` turns the limiter off.
    /// Default: `Some(-1.0)`, libiamf's default.
    pub peak_limiter_db: Option<f32>,
}

impl Default for DecoderConfig {
    fn default() -> Self {
        Self {
            layout: SoundSystem::Stereo,
            profile: None,
            sample_rate: OutputRate::Native,
            mix_presentation_id: None,
            normalization_lkfs: None,
            peak_limiter_db: Some(-1.0),
        }
    }
}

/// Output sample rate choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputRate {
    /// The sample rate the stream was coded at.
    #[default]
    Native,
    /// A fixed rate in Hz (8 kHz to 192 kHz); libiamf resamples to it.
    Hz(u32),
}

/// Outcome of [`Decoder::configure`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Configure {
    /// The descriptors were parsed; `consumed` bytes were used. Call
    /// [`Decoder::decode`] with the bytes after them.
    Ready {
        /// Bytes used from the input.
        consumed: usize,
    },
    /// More input is needed. Drop the first `consumed` bytes, append more
    /// data and call `configure` again.
    NeedMoreData {
        /// Bytes used from the input (may be zero).
        consumed: usize,
    },
}

/// Outcome of [`Decoder::decode`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoded {
    /// Bytes used from the input.
    pub consumed: usize,
    /// Frames (samples per channel) written to the output buffer.
    pub frames: usize,
}

/// An IAMF decoder producing interleaved samples of type `S`.
///
/// The decoder is `Send` but not `Sync`: use it from one thread at a time.
/// It must not be used on a real-time audio thread (libiamf allocates).
pub struct Decoder<S: Sample> {
    handle: NonNull<sys::IAMF_Decoder>,
    config: DecoderConfig,
    output_rate: Option<u32>,
    max_frame_size: Option<usize>,
    /// Descriptor bytes consumed by `configure` calls that needed more data,
    /// kept (with [`OutputRate::Native`]) to configure again at the native rate.
    descriptors: Vec<u8>,
    _sample: PhantomData<S>,
}

// SAFETY: the handle is owned exclusively by this value and libiamf keeps no
// thread-local state for it, so moving it to another thread is sound. It is
// not Sync: concurrent calls on one handle are not allowed.
unsafe impl<S: Sample> Send for Decoder<S> {}

impl<S: Sample> std::fmt::Debug for Decoder<S> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoder")
            .field("layout", &self.config.layout)
            .field("bits", &S::BITS)
            .field("output_rate", &self.output_rate)
            .field("configured", &self.max_frame_size.is_some())
            .finish()
    }
}

/// libiamf's output rate when none is set (`def_default_sampling_rate`).
const LIBIAMF_DEFAULT_RATE: u32 = 48_000;

/// Owns a raw handle until it is handed to a `Decoder`.
struct Handle(NonNull<sys::IAMF_Decoder>);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from IAMF_decoder_open and is closed once.
        unsafe {
            sys::IAMF_decoder_close(self.0.as_ptr());
        }
    }
}

/// Opens a libiamf decoder and applies `config` (with `rate` as the output
/// rate, if given).
fn open_handle(config: &DecoderConfig, bits: u32, rate: Option<u32>) -> Result<Handle> {
    // SAFETY: no preconditions; returns null on failure.
    let raw = unsafe { sys::IAMF_decoder_open() };
    let handle = Handle(NonNull::new(raw).ok_or(Error::OpenFailed)?);
    let h = handle.0.as_ptr();
    // SAFETY (all calls below): `h` is a live decoder handle.
    unsafe {
        if let Some(profile) = config.profile {
            check(
                "set_profile",
                sys::IAMF_decoder_set_profile(h, profile.raw()),
            )?;
        }
        match config.peak_limiter_db {
            Some(db) => check(
                "peak_limiter_set_threshold",
                sys::IAMF_decoder_peak_limiter_set_threshold(h, db),
            )?,
            None => check(
                "peak_limiter_enable",
                sys::IAMF_decoder_peak_limiter_enable(h, 0),
            )?,
        }
        check(
            "set_normalization_loudness",
            sys::IAMF_decoder_set_normalization_loudness(
                h,
                config.normalization_lkfs.unwrap_or(0.0),
            ),
        )?;
        check("set_bit_depth", sys::IAMF_decoder_set_bit_depth(h, bits))?;
        if let Some(rate) = rate {
            check(
                "set_sampling_rate",
                sys::IAMF_decoder_set_sampling_rate(h, rate),
            )?;
        }
        check(
            "output_layout_set_sound_system",
            sys::IAMF_decoder_output_layout_set_sound_system(h, config.layout.raw()),
        )?;
        if let Some(id) = config.mix_presentation_id {
            check(
                "set_mix_presentation_id",
                sys::IAMF_decoder_set_mix_presentation_id(h, id),
            )?;
        }
    }
    Ok(handle)
}

/// Calls `IAMF_decoder_configure`, returning the raw result and bytes used.
fn configure_raw(h: sys::IAMF_DecoderHandle, data: &[u8]) -> Result<(i32, usize)> {
    let len = u32::try_from(data.len()).map_err(|_| Error::InputTooLarge(data.len()))?;
    let mut rsize: u32 = 0;
    // SAFETY: data/len describe a valid readable buffer; rsize is a valid out
    // pointer. libiamf copies what it keeps.
    let ret = unsafe { sys::IAMF_decoder_configure(h, data.as_ptr(), len, &mut rsize) };
    Ok((ret, (rsize as usize).min(data.len())))
}

impl<S: Sample> Decoder<S> {
    /// Creates a decoder with the given settings.
    pub fn new(config: &DecoderConfig) -> Result<Self> {
        let rate = match config.sample_rate {
            OutputRate::Hz(hz) => Some(hz),
            OutputRate::Native => None,
        };
        let handle = open_handle(config, S::BITS, rate)?;
        let handle = std::mem::ManuallyDrop::new(handle).0;
        Ok(Self {
            handle,
            config: config.clone(),
            output_rate: None,
            max_frame_size: None,
            descriptors: Vec::new(),
            _sample: PhantomData,
        })
    }

    fn raw(&self) -> sys::IAMF_DecoderHandle {
        self.handle.as_ptr()
    }

    /// The output layout.
    pub fn layout(&self) -> SoundSystem {
        self.config.layout
    }

    /// Output channels per frame.
    pub fn channels(&self) -> usize {
        self.config.layout.channel_count()
    }

    /// Output sample rate in Hz, known once configured.
    pub fn sample_rate(&self) -> Option<u32> {
        self.output_rate
    }

    /// Whether [`configure`](Self::configure) has returned `Ready`.
    pub fn is_configured(&self) -> bool {
        self.max_frame_size.is_some()
    }

    /// Samples (frames × channels) an output buffer needs to hold one frame.
    pub fn frame_buffer_len(&self) -> Result<usize> {
        let frames = self.max_frame_size.ok_or(Error::NotConfigured)?;
        Ok(frames * self.channels())
    }

    /// Parses the descriptor OBUs at the start of the stream.
    pub fn configure(&mut self, data: &[u8]) -> Result<Configure> {
        // A stream that needs a codec missing from this build is refused
        // up front with a clear error (libiamf would skip the element).
        if let Some(codec) = types::unsupported_codec_in(data) {
            return Err(Error::UnsupportedCodec { codec });
        }
        if data.is_empty() {
            return Ok(Configure::NeedMoreData { consumed: 0 });
        }
        // libiamf mis-reads an OBU whose header is cut short, so hand it
        // whole OBUs only.
        let data = &data[..types::complete_obus_len(data)];
        if data.is_empty() {
            return Ok(Configure::NeedMoreData { consumed: 0 });
        }
        let native = self.config.sample_rate == OutputRate::Native;
        let (ret, consumed) = configure_raw(self.raw(), data)?;
        if ret == sys::IAMF_ERR_BUFFER_TOO_SMALL {
            if native {
                self.descriptors.extend_from_slice(&data[..consumed]);
            }
            return Ok(Configure::NeedMoreData { consumed });
        }
        check("configure", ret)?;
        let info = self.stream_info()?;
        let mut output_rate = match self.config.sample_rate {
            OutputRate::Hz(hz) => hz,
            OutputRate::Native => LIBIAMF_DEFAULT_RATE,
        };
        if native && info.sample_rate != LIBIAMF_DEFAULT_RATE && info.sample_rate != 0 {
            // libiamf fixes the output rate (and its resampler) when it
            // parses the descriptors, so configure a fresh decoder at the
            // stream's own rate with the same bytes.
            self.reconfigure_at(info.sample_rate, data, consumed)?;
            output_rate = info.sample_rate;
        }
        self.descriptors = Vec::new();
        let info = self.stream_info()?;
        self.output_rate = Some(output_rate);
        self.max_frame_size = Some(info.max_frame_size as usize);
        Ok(Configure::Ready { consumed })
    }

    /// Replaces the handle with one set to `rate`, configured with the
    /// descriptor bytes seen so far plus `data`, which must end the
    /// descriptors after `consumed` bytes as it did for the old handle.
    fn reconfigure_at(&mut self, rate: u32, data: &[u8], consumed: usize) -> Result<()> {
        let fresh = open_handle(&self.config, S::BITS, Some(rate))?;
        let prior = self.descriptors.len();
        let mut replay = std::mem::take(&mut self.descriptors);
        replay.extend_from_slice(data);
        let (ret, used) = configure_raw(fresh.0.as_ptr(), &replay)?;
        check("configure", ret)?;
        if used != prior + consumed {
            return Err(Error::Library {
                op: "configure",
                code: ErrorCode::Internal,
            });
        }
        let old = std::mem::replace(&mut self.handle, std::mem::ManuallyDrop::new(fresh).0);
        drop(Handle(old));
        Ok(())
    }

    fn check_output(&self, out: &[S]) -> Result<()> {
        let needed = self.frame_buffer_len()?;
        if out.len() < needed {
            return Err(Error::OutputTooSmall {
                needed,
                got: out.len(),
            });
        }
        Ok(())
    }

    fn decode_raw(&mut self, data: Option<&[u8]>, out: &mut [S]) -> Result<Decoded> {
        self.check_output(out)?;
        let (ptr, len) = match data {
            Some(d) => (
                d.as_ptr(),
                i32::try_from(d.len()).map_err(|_| Error::InputTooLarge(d.len()))?,
            ),
            None => (std::ptr::null(), 0),
        };
        let mut rsize: u32 = 0;
        // SAFETY: ptr/len describe readable input (or null/0 to flush); out
        // holds at least one frame of S::BITS samples for this layout, which
        // is the most libiamf writes per call.
        let ret = unsafe {
            sys::IAMF_decoder_decode(
                self.raw(),
                ptr,
                len,
                &mut rsize,
                out.as_mut_ptr().cast::<c_void>(),
            )
        };
        let consumed = (rsize as usize).min(data.map_or(0, <[u8]>::len));
        match ret {
            r if r >= 0 => Ok(Decoded {
                consumed,
                frames: r as usize,
            }),
            sys::IAMF_ERR_BUFFER_TOO_SMALL | sys::IAMF_ERR_PENDING => Ok(Decoded {
                consumed,
                frames: 0,
            }),
            sys::IAMF_ERR_INVALID_STATE => {
                self.max_frame_size = None;
                self.output_rate = None;
                self.descriptors.clear();
                Err(Error::NeedsReconfigure)
            }
            r => Err(Error::Library {
                op: "decode",
                code: ErrorCode::from_raw(r),
            }),
        }
    }

    /// Decodes from `data` into `out` (interleaved).
    ///
    /// Returns how many input bytes were used and how many frames were
    /// written. Call again with the unused bytes; when `consumed` is zero,
    /// append more input first. `out` must hold
    /// [`frame_buffer_len`](Self::frame_buffer_len) samples.
    pub fn decode(&mut self, data: &[u8], out: &mut [S]) -> Result<Decoded> {
        if self.max_frame_size.is_none() {
            return Err(Error::NotConfigured);
        }
        // libiamf mis-reads an OBU whose header is cut short (it consumes
        // the partial header and loses sync), so hand it whole OBUs only.
        // An empty slice would also be read as end-of-stream.
        let data = &data[..types::complete_obus_len(data)];
        if data.is_empty() {
            self.check_output(out)?;
            return Ok(Decoded {
                consumed: 0,
                frames: 0,
            });
        }
        self.decode_raw(Some(data), out)
    }

    /// Signals end of stream and returns the frames still held by the
    /// decoder (written to `out`). Returns 0 when nothing is left.
    pub fn flush(&mut self, out: &mut [S]) -> Result<usize> {
        if self.max_frame_size.is_none() {
            return Err(Error::NotConfigured);
        }
        Ok(self.decode_raw(None, out)?.frames)
    }

    /// Information about the configured stream.
    pub fn stream_info(&self) -> Result<StreamInfo> {
        // SAFETY: live handle; the returned pointer (if non-null) is owned by
        // us until IAMF_decoder_free_stream_info.
        let ptr = unsafe { sys::IAMF_decoder_get_stream_info(self.raw()) };
        let info = NonNull::new(ptr).ok_or(Error::NotConfigured)?;
        // SAFETY: `info` is a valid StreamInfo from libiamf.
        let copy = unsafe { StreamInfo::from_raw(info.as_ref()) };
        // SAFETY: frees what get_stream_info allocated, exactly once.
        unsafe { sys::IAMF_decoder_free_stream_info(info.as_ptr()) };
        Ok(copy)
    }

    /// The mix presentation libiamf selected, once configured.
    pub fn mix_presentation_id(&self) -> Option<u64> {
        // SAFETY: live handle.
        let id = unsafe { sys::IAMF_decoder_get_mix_presentation_id(self.raw()) };
        u64::try_from(id).ok()
    }
}

impl<S: Sample> Drop for Decoder<S> {
    fn drop(&mut self) {
        // SAFETY: the handle came from IAMF_decoder_open and is closed once.
        unsafe {
            sys::IAMF_decoder_close(self.raw());
        }
    }
}

/// A whole stream decoded into memory by [`decode_all`].
#[derive(Debug, Clone)]
pub struct DecodedStream<S> {
    /// Interleaved samples.
    pub samples: Vec<S>,
    /// Channels per frame.
    pub channels: usize,
    /// Output sample rate in Hz.
    pub sample_rate: u32,
    /// Stream information from the descriptors.
    pub info: StreamInfo,
}

impl<S> DecodedStream<S> {
    /// Frames (samples per channel).
    pub fn frames(&self) -> usize {
        self.samples.len().checked_div(self.channels).unwrap_or(0)
    }
}

/// Decodes a complete standalone IAMF bitstream held in memory.
pub fn decode_all<S: Sample>(bytes: &[u8], config: &DecoderConfig) -> Result<DecodedStream<S>> {
    let mut dec = Decoder::<S>::new(config)?;
    let pos = match dec.configure(bytes)? {
        Configure::Ready { consumed } => consumed,
        Configure::NeedMoreData { .. } => return Err(Error::Truncated),
    };
    let info = dec.stream_info()?;
    let sample_rate = dec.sample_rate().ok_or(Error::NotConfigured)?;
    let channels = dec.channels();
    let mut pcm = vec![S::default(); dec.frame_buffer_len()?];
    let mut samples = Vec::new();
    let mut pos = pos;
    while pos < bytes.len() {
        let got = dec.decode(&bytes[pos..], &mut pcm)?;
        samples.extend_from_slice(&pcm[..got.frames * channels]);
        if got.consumed == 0 {
            break;
        }
        pos += got.consumed;
    }
    let frames = dec.flush(&mut pcm)?;
    samples.extend_from_slice(&pcm[..frames * channels]);
    Ok(DecodedStream {
        samples,
        channels,
        sample_rate,
        info,
    })
}

/// The codecs this build of libiamf decodes, as libiamf reports them
/// (e.g. `iamf.000.000.ipcm;iamf.000.000.Opus;iamf.000.000.fLaC`).
pub fn codec_capability() -> String {
    // SAFETY: returns a calloc'd NUL-terminated string or null.
    unsafe {
        let ptr = sys::IAMF_decoder_get_codec_capability();
        if ptr.is_null() {
            return String::new();
        }
        let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        free(ptr.cast());
        s
    }
}

extern "C" {
    // The C runtime's free(), for strings libiamf allocates with calloc.
    fn free(ptr: *mut c_void);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_codes_map_from_raw_values() {
        assert_eq!(ErrorCode::from_raw(-1), ErrorCode::BadArg);
        assert_eq!(ErrorCode::from_raw(-2), ErrorCode::BufferTooSmall);
        assert_eq!(ErrorCode::from_raw(-5), ErrorCode::InvalidState);
        assert_eq!(ErrorCode::from_raw(-6), ErrorCode::Unimplemented);
        assert_eq!(ErrorCode::from_raw(-8), ErrorCode::Pending);
        assert_eq!(ErrorCode::from_raw(-99), ErrorCode::Unknown(-99));
    }

    #[test]
    fn codec_capability_has_no_aac() {
        let caps = codec_capability();
        assert!(caps.contains("Opus") && caps.contains("fLaC") && caps.contains("ipcm"));
        assert!(!caps.contains("mp4a"));
    }

    #[test]
    fn decode_before_configure_is_an_error() {
        let mut dec = Decoder::<i16>::new(&DecoderConfig::default()).unwrap();
        let mut out = vec![0i16; 4096];
        assert!(matches!(
            dec.decode(&[1, 2, 3], &mut out),
            Err(Error::NotConfigured)
        ));
        assert!(matches!(dec.flush(&mut out), Err(Error::NotConfigured)));
        assert!(matches!(dec.frame_buffer_len(), Err(Error::NotConfigured)));
        assert!(!dec.is_configured());
    }

    #[test]
    fn empty_input_needs_more_data() {
        let mut dec = Decoder::<i16>::new(&DecoderConfig::default()).unwrap();
        assert_eq!(
            dec.configure(&[]).unwrap(),
            Configure::NeedMoreData { consumed: 0 }
        );
    }

    #[test]
    fn invalid_settings_are_rejected() {
        let config = DecoderConfig {
            normalization_lkfs: Some(3.0), // must be <= 0
            ..DecoderConfig::default()
        };
        assert!(matches!(
            Decoder::<i16>::new(&config),
            Err(Error::Library {
                op: "set_normalization_loudness",
                ..
            })
        ));
    }

    #[test]
    fn sample_conversion_to_float() {
        assert_eq!(i16::MIN.to_f32(), -1.0);
        assert_eq!(0i16.to_f32(), 0.0);
        assert_eq!(i32::MIN.to_f32(), -1.0);
        assert!((i32::MAX.to_f32() - 1.0).abs() < 1e-6);
    }
}
