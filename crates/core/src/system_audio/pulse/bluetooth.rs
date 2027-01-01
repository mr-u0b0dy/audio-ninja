// SPDX-License-Identifier: Apache-2.0

//! The Bluetooth outputs of the sound server, one by one, and playing on one of
//! them. cpal only sees ALSA's devices, which all end at whatever output the
//! user has chosen for the computer.
//!
//! A stream here stays where it is: if the speaker goes, the stream ends, and
//! the sound doesn't move to another output of the computer.

use std::collections::VecDeque;

use super::*;
use crate::sink::time_origin;

/// Set on our streams to one Bluetooth output, which say nothing about what
/// ALSA's devices play on.
const ONE_OUTPUT: &CStr = c"audio_ninja.one_output";
/// What the server holds of our audio, and how much it asks for at a time.
const HELD_MS: u32 = 80;
const ASKED_MS: u32 = 20;
/// How long the radio link to a device may take to come up.
const LINK_TIMEOUT: Duration = Duration::from_secs(10);
/// Frames written at once.
const CHUNK: usize = 2048;
/// How many of the server's answers the time is the middle of: it counts in
/// steps of its own.
const ANSWERS: usize = 9;
/// What PipeWire gives the broadcasts it makes itself as their address.
const NO_ADDRESS: &str = "00:00:00:00:00:00";

/// A Bluetooth speaker or a pair of them, as the sound server plays on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BluetoothOutput {
    /// Its address in capitals, or for earbuds that are a device each, the
    /// name of their set. Neither changes with the codec or the profile.
    pub key: String,
    /// The server's name for the output.
    pub name: String,
    pub label: String,
    /// It is played over LE Audio, and not over classic Bluetooth.
    pub le_audio: bool,
}

pub(crate) fn bluetooth_outputs() -> Result<Vec<BluetoothOutput>> {
    outputs_at(&server_path()?)
}

fn outputs_at(path: &Path) -> Result<Vec<BluetoothOutput>> {
    let mut server = Server::connect(path)?;
    let outputs = server.outputs()?;
    if !outputs.iter().any(is_bluetooth) {
        return Ok(Vec::new());
    }
    let cards: Vec<pa::CardInfo> = server.ask(Command::GetCardInfoList)?;
    Ok(bluetooth_in(&outputs, &cards))
}

/// `None` for a property that isn't there.
fn other_prop(props: &Props, key: &CStr) -> Option<String> {
    let value = props.get_bytes(key)?;
    let value = value.strip_suffix(&[0]).unwrap_or(value);
    Some(String::from_utf8_lossy(value).into_owned())
}

fn is_bluetooth(output: &pa::SinkInfo) -> bool {
    let api = other_prop(&output.props, c"device.api");
    // The output that WirePlumber puts before a headset has only its name.
    api.is_some_and(|api| api.starts_with("bluez")) || named_by_bluez(output).is_some()
}

/// What comes after `bluez_output.`
fn named_by_bluez(output: &pa::SinkInfo) -> Option<&str> {
    output.name.to_str().ok()?.strip_prefix("bluez_output.")
}

/// It is one of [`play_on`]'s.
pub(super) fn is_on_one_output(stream: &pa::SinkInputInfo) -> bool {
    stream.props.get_bytes(ONE_OUTPUT).is_some()
}

/// The address, as PipeWire says it, and as PulseAudio does.
pub(super) fn address(props: &Props) -> Option<String> {
    let of = |key| other_prop(props, key);
    of(c"api.bluez5.address").or_else(|| {
        let bluetooth = of(c"device.api")? == "bluez";
        of(c"device.string").filter(|_| bluetooth)
    })
}

/// The address in `AA:BB:CC:DD:EE:FF` or `AA_BB_CC_DD_EE_FF.1`.
fn address_in(name: &str) -> Option<String> {
    let address = name.get(..17)?.replace('_', ":").to_uppercase();
    let mut parts = address.split(':');
    let hex = |p: &str| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit());
    (parts.by_ref().take(6).filter(|p| hex(p)).count() == 6 && parts.next().is_none())
        .then_some(address)
}

fn bluetooth_in(outputs: &[pa::SinkInfo], cards: &[pa::CardInfo]) -> Vec<BluetoothOutput> {
    let mut found: Vec<(bool, BluetoothOutput)> = Vec::new();
    for output in outputs.iter().filter(|o| is_bluetooth(o)) {
        let card = output.card_index;
        let card = card.and_then(|index| cards.iter().find(|c| c.index == index));
        let address = address(&output.props)
            .or_else(|| address(&card?.props))
            .or_else(|| address_in(named_by_bluez(output)?));
        let Some(address) = address.filter(|a| !a.starts_with(NO_ADDRESS)) else {
            continue;
        };
        let set = other_prop(&output.props, c"api.bluez5.set");
        let key = set.as_deref().and_then(set_key);
        let own = other_prop(&output.props, c"api.bluez5.profile");
        // A pair of earbuds has no profile of its own, but its card has.
        let profile = own.clone().or_else(|| {
            let active = card?.active_profile.as_ref()?;
            Some(text(active))
        });
        let it = BluetoothOutput {
            key: key.unwrap_or_else(|| address.to_uppercase()),
            name: text(&output.name),
            label: text(output.description.as_ref().unwrap_or(&output.name)),
            le_audio: profile.is_some_and(|p| p.starts_with("bap")),
        };
        // A headset that can do both has the output for classic Bluetooth too
        // while it plays over LE Audio. That one leads nowhere then.
        let real = own.is_some() || set.is_some();
        match found.iter_mut().find(|(_, other)| other.key == it.key) {
            Some(other) if real && !other.0 => *other = (real, it),
            Some(_) => {}
            None => found.push((real, it)),
        }
    }
    found.into_iter().map(|(_, it)| it).collect()
}

/// A short name for the set at BlueZ's path `/org/bluez/hci0/set_<key>`. The path of a
/// single device, which PipeWire gives here too, is none.
pub(crate) fn set_key(path: &str) -> Option<String> {
    let (_, set) = path.rsplit_once("/set_")?;
    let short = set.get(..12).unwrap_or(set);
    (!short.is_empty()).then(|| format!("set_{short}"))
}

// ===== Playing =====

/// What fills the buffer it is given, whose first frame is heard at the time
/// it is given, if that is known.
pub(crate) type Fill = Box<dyn FnMut(&mut [f32], Option<Instant>) + Send>;

/// Plays until it is dropped.
pub(crate) struct Playback {
    _stream: Capture,
}

/// Play on the output called `name`, and nowhere else. `fill` is asked for
/// audio from another thread, once the output is ready; `ended` is called there
/// with the reason when it is gone, or can't be played on.
pub(crate) fn play_on(
    name: String,
    rate: u32,
    channels: usize,
    fill: Fill,
    ended: Box<dyn FnOnce(String) + Send>,
) -> Result<Playback> {
    play_at(&server_path()?, name, rate, channels, fill, ended)
}

fn play_at(
    path: &Path,
    name: String,
    rate: u32,
    channels: usize,
    fill: Fill,
    ended: Box<dyn FnOnce(String) + Send>,
) -> Result<Playback> {
    let socket = Server::socket(path)?;
    let stopping = Arc::new(AtomicBool::new(false));
    let player = Player {
        server: Server::over(socket.try_clone()?),
        channel: 0,
        buffer: vec![0.0; CHUNK * channels],
        bytes: Vec::with_capacity(CHUNK * channels * size_of::<f32>()),
        channels,
        written: 0,
        clock: Clock::new(rate, channels * size_of::<f32>()),
        fill,
    };
    let thread = {
        let stopping = stopping.clone();
        std::thread::Builder::new()
            .name("bluetooth-output".into())
            .spawn(move || {
                let error = player.run(&name, rate);
                if !stopping.load(Ordering::Acquire) {
                    ended(error.to_string());
                }
            })?
    };
    Ok(Playback {
        _stream: Capture {
            socket,
            stopping,
            thread: Some(thread),
        },
    })
}

/// What to ask the server for.
fn stream_to(name: &str, rate: u32, channels: usize) -> pa::PlaybackStreamParams {
    let bytes = |ms: u32| rate / 1000 * ms * (channels * size_of::<f32>()) as u32;
    let mut props = Props::new();
    props.set(Prop::MediaName, c_string("Audio Ninja"));
    props.set_bytes(ONE_OUTPUT, c"1".to_bytes_with_nul());
    // WirePlumber's: don't go where this program played last time.
    props.set_bytes(c"state.restore-target", c"false".to_bytes_with_nul());
    pa::PlaybackStreamParams {
        sample_spec: pa::SampleSpec {
            format: pa::SampleFormat::Float32Le,
            channels: channels as u8,
            sample_rate: rate,
        },
        channel_map: pa::ChannelMap::stereo(),
        sink_name: Some(c_string(name)),
        cvolume: Some(pa::ChannelVolume::norm(channels as u8)),
        buffer_attr: pa::stream::BufferAttr {
            max_length: u32::MAX,
            target_length: bytes(HELD_MS),
            // It plays on when we are late, and doesn't stop.
            pre_buffering: 0,
            minimum_request_length: bytes(ASKED_MS),
            ..Default::default()
        },
        flags: pa::stream::StreamFlags {
            no_move: true,
            ..Default::default()
        },
        props,
        ..Default::default()
    }
}

struct Player {
    server: Server,
    channel: u32,
    buffer: Vec<f32>,
    bytes: Vec<u8>,
    channels: usize,
    /// Bytes sent so far.
    written: i64,
    clock: Clock,
    fill: Fill,
}

impl Player {
    /// Play until something ends it.
    fn run(mut self, name: &str, rate: u32) -> InputError {
        let mut next = self.start(name, rate);
        loop {
            match next {
                Ok(asked) => next = self.step(asked),
                Err(e) => return e,
            }
        }
    }

    /// The server answers when the radio link is up, which can take seconds.
    fn start(&mut self, name: &str, rate: u32) -> Result<usize> {
        let server = &mut self.server;
        server
            .socket
            .get_ref()
            .set_read_timeout(Some(LINK_TIMEOUT))?;
        server.introduce()?;
        let wanted = stream_to(name, rate, self.channels);
        let format = wanted.sample_spec;
        let stream: pa::CreatePlaybackStreamReply =
            server.ask(Command::CreatePlaybackStream(wanted))?;
        if stream.sample_spec != format {
            return Err(InputError::InvalidFormat(format!(
                "the sound server offers {:?}",
                stream.sample_spec
            )));
        }
        self.channel = stream.channel;
        // From here on the server asks when it likes.
        server.socket.get_ref().set_read_timeout(None)?;
        Ok(stream.requested_bytes as usize)
    }

    /// Send `asked` bytes, and wait until more are wanted.
    fn step(&mut self, asked: usize) -> Result<usize> {
        self.write(asked)?;
        let question = self
            .server
            .send(&Command::GetPlaybackLatency(pa::LatencyParams {
                channel: self.channel,
                now: std::time::SystemTime::now(),
            }))?;
        loop {
            match self.server.receive()? {
                Message::Wanted(bytes) => return Ok(bytes as usize),
                Message::Reply(seq) if seq == question => {
                    let answer = self.server.answer()?;
                    self.clock.hear(&answer, now_ns());
                }
                Message::Killed => {
                    return Err(InputError::CaptureFailed("the output is gone".into()))
                }
                _ => {}
            }
        }
    }

    fn write(&mut self, asked: usize) -> Result<()> {
        let frame = self.channels * size_of::<f32>();
        let mut left = asked / frame;
        while left > 0 {
            let frames = left.min(CHUNK);
            let samples = &mut self.buffer[..frames * self.channels];
            (self.fill)(samples, self.clock.heard(self.written));
            self.bytes.clear();
            self.bytes
                .extend(samples.iter().flat_map(|s| s.to_le_bytes()));
            let socket = self.server.socket.get_mut();
            pa::write_memblock(socket, self.channel, &self.bytes, 0).map_err(failed)?;
            self.written += self.bytes.len() as i64;
            left -= frames;
        }
        Ok(())
    }
}

fn now_ns() -> i64 {
    time_origin().elapsed().as_nanos() as i64
}

/// When what was sent is heard, as far as the server knows: PipeWire counts in
/// the radio link of a Bluetooth device.
struct Clock {
    bytes_per_second: i64,
    /// When the first byte of all would have been heard, by the last answers.
    starts: VecDeque<i64>,
}

impl Clock {
    fn new(rate: u32, frame: usize) -> Self {
        Self {
            bytes_per_second: i64::from(rate) * frame as i64,
            starts: VecDeque::with_capacity(ANSWERS + 1),
        }
    }

    fn ns(&self, bytes: i64) -> i64 {
        (i128::from(bytes) * 1_000_000_000 / i128::from(self.bytes_per_second)) as i64
    }

    fn hear(&mut self, answer: &pa::PlaybackLatency, now: i64) {
        if !answer.playing {
            return;
        }
        let latency = answer.sink_usec.min(10_000_000) as i64 * 1000;
        self.starts
            .push_back(now + latency - self.ns(answer.read_offset));
        if self.starts.len() > ANSWERS {
            self.starts.pop_front();
        }
    }

    fn heard(&self, byte: i64) -> Option<Instant> {
        let mut starts: Vec<i64> = self.starts.iter().copied().collect();
        starts.sort_unstable();
        let start = starts.get(starts.len() / 2)?;
        let at = u64::try_from(start + self.ns(byte)).ok()?;
        Some(time_origin() + Duration::from_nanos(at))
    }
}

#[cfg(test)]
mod tests;
