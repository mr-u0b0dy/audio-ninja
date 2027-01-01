// SPDX-License-Identifier: Apache-2.0

//! The Bluetooth outputs of the sound server, one by one, and playing on one of
//! them. cpal only sees ALSA's devices, which all end at whatever output the
//! user has chosen for the computer.
//!
//! A stream here stays where it is: if the speaker goes, the sound doesn't move
//! to another output of the computer, and it plays again when the speaker is back.

use std::collections::VecDeque;
use std::io::{BufRead, ErrorKind};
use std::sync::mpsc::RecvTimeoutError;

use tracing::debug;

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
/// How long those who play it together with others may wait for that.
const WAKES_IN: Duration = Duration::from_secs(3);
/// An output that wants nothing for this long is gone. PipeWire doesn't always
/// say so.
const SILENT_FOR: Duration = Duration::from_secs(2);
/// When to look again for an output that is gone.
const RETRY_AFTER: Duration = Duration::from_secs(2);
/// Frames written at once.
const CHUNK: usize = 2048;
/// How many of the server's answers the time is the middle of: it counts in
/// steps of its own.
const ANSWERS: usize = 9;
/// What PipeWire gives the broadcasts it makes itself as their address.
pub(super) const NO_ADDRESS: &str = "00:00:00:00:00:00";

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

impl BluetoothOutput {
    /// What is known of one that isn't there, if `key` can be one. It can be
    /// played to: it is heard once it is there.
    pub fn away(key: &str) -> Option<Self> {
        #[cfg(feature = "auracast")]
        if key == super::broadcast::KEY {
            return Some(super::broadcast::joined_output());
        }
        let hex = |set: &str| !set.is_empty() && set.chars().all(|c| c.is_ascii_hexdigit());
        let known = address_in(key).is_some_and(|address| address == key)
            || key.strip_prefix("set_").is_some_and(hex);
        known.then(|| Self {
            key: key.into(),
            name: String::new(),
            label: "Bluetooth speaker".into(),
            le_audio: key.starts_with("set_"),
        })
    }
}

pub(crate) fn bluetooth_outputs() -> Result<Vec<BluetoothOutput>> {
    outputs_at(&server_path()?)
}

pub(super) fn outputs_at(path: &Path) -> Result<Vec<BluetoothOutput>> {
    let mut server = Server::connect(path)?;
    let outputs = server.outputs()?;
    let mut found = Vec::new();
    if outputs.iter().any(is_bluetooth) {
        let cards: Vec<pa::CardInfo> = server.ask(Command::GetCardInfoList)?;
        found = bluetooth_in(&outputs, &cards);
    }
    #[cfg(feature = "auracast")]
    found.extend(super::broadcast::joined_in(&outputs));
    Ok(found)
}

/// `None` for a property that isn't there.
pub(super) fn other_prop(props: &Props, key: &CStr) -> Option<String> {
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
/// it is given, if that is known. With no buffer, it has only to throw away
/// what it was told to.
pub(crate) type Fill = Box<dyn FnMut(&mut [f32], Option<Instant>) + Send>;

/// Plays until it is dropped.
pub(crate) struct Playback {
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
}

/// Ends the playing thread, whatever it waits for.
#[derive(Default)]
struct Stop {
    now: AtomicBool,
    socket: Mutex<Option<UnixStream>>,
}

impl Stop {
    fn asked(&self) -> bool {
        self.now.load(Ordering::Acquire)
    }

    fn socket(&self) -> MutexGuard<'_, Option<UnixStream>> {
        self.socket.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The server sees a connection end only once this is closed too.
    fn hang_up(&self) {
        if let Some(socket) = self.socket().take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.stop.now.store(true, Ordering::Release);
        self.stop.hang_up();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Play on the output with this [`BluetoothOutput::key`], and nowhere else. If
/// it goes away, it is played on again when it comes back. Another thread asks
/// `fill` for audio: when the output wants some, and to throw it away while
/// there is no output. `lost` is called there with the reason.
pub(crate) fn play_on(
    key: String,
    rate: u32,
    channels: usize,
    fill: Fill,
    lost: Box<dyn FnMut(String) + Send>,
) -> Result<Playback> {
    play_at(server_path()?, key, rate, channels, fill, lost)
}

fn play_at(
    path: PathBuf,
    key: String,
    rate: u32,
    channels: usize,
    fill: Fill,
    mut lost: Box<dyn FnMut(String) + Send>,
) -> Result<Playback> {
    let stop = Arc::new(Stop::default());
    let mut player = Player {
        path,
        key,
        rate,
        buffer: vec![0.0; CHUNK * channels],
        bytes: Vec::with_capacity(CHUNK * channels * size_of::<f32>()),
        channels,
        passed: Instant::now(),
        fill,
        stop: stop.clone(),
    };
    let thread = std::thread::Builder::new()
        .name("bluetooth-output".into())
        .spawn(move || {
            let mut asleep = true;
            while let Some(connected) = player.connect(asleep) {
                asleep = false;
                match connected {
                    Ok(stream) => {
                        let why = player.play(stream);
                        player.stop.hang_up();
                        if !player.stop.asked() {
                            lost(why.to_string());
                        }
                    }
                    Err(e) => debug!("no Bluetooth output {}: {e}", player.key),
                }
                player.wait(RETRY_AFTER);
            }
        })?;
    Ok(Playback {
        stop,
        thread: Some(thread),
    })
}

/// A stream that the server takes audio for.
struct Stream {
    server: Server,
    channel: u32,
    /// Bytes it wants first.
    wanted: usize,
    /// Bytes sent so far.
    written: i64,
    clock: Clock,
}

impl Stream {
    /// The server answers when the radio link is up, which can take seconds.
    fn open(path: &Path, key: &str, rate: u32, channels: usize, stop: &Stop) -> Result<Self> {
        let outputs = outputs_at(path)?.into_iter();
        let output = outputs.into_iter().find(|o| o.key == key);
        let name = output
            .ok_or_else(|| InputError::DeviceNotFound(key.into()))?
            .name;

        let socket = Server::socket(path)?;
        *stop.socket() = Some(socket.try_clone()?);
        if stop.asked() {
            return Err(failed("stopped"));
        }
        socket.set_read_timeout(Some(LINK_TIMEOUT))?;
        let mut server = Server::over(socket);
        server.introduce()?;
        let wanted = stream_to(&name, rate, channels);
        let format = wanted.sample_spec;
        let stream: pa::CreatePlaybackStreamReply =
            server.ask(Command::CreatePlaybackStream(wanted))?;
        if stream.sample_spec != format {
            return Err(InputError::InvalidFormat(format!(
                "the sound server offers {:?}",
                stream.sample_spec
            )));
        }
        let socket = server.socket.get_ref();
        socket.set_read_timeout(Some(Duration::from_millis(HELD_MS.into())))?;
        Ok(Self {
            server,
            channel: stream.channel,
            wanted: stream.requested_bytes as usize,
            written: 0,
            clock: Clock::new(rate, channels * size_of::<f32>()),
        })
    }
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
    path: PathBuf,
    key: String,
    rate: u32,
    buffer: Vec<f32>,
    bytes: Vec<u8>,
    channels: usize,
    /// When all that was given to the output is played. What comes after that
    /// is thrown away while the output takes nothing, so that the rest is
    /// heard on time when it does again.
    passed: Instant,
    fill: Fill,
    stop: Arc<Stop>,
}

impl Player {
    /// Look for the output and connect to it. Meanwhile the audio passes unheard;
    /// not if it is `asleep`, which those wait for who play it together with
    /// others. `None` when it is time to stop.
    fn connect(&mut self, asleep: bool) -> Option<Result<Stream>> {
        let (done, answer) = std::sync::mpsc::channel();
        let (path, key, stop) = (self.path.clone(), self.key.clone(), self.stop.clone());
        let (rate, channels) = (self.rate, self.channels);
        let connecting = std::thread::Builder::new()
            .name("bluetooth-connect".into())
            .spawn(move || {
                let _ = done.send(Stream::open(&path, &key, rate, channels, &stop));
            });
        if let Err(e) = connecting {
            return Some(Err(e.into()));
        }
        let wake_by = Instant::now() + WAKES_IN;
        loop {
            let connected = answer.recv_timeout(Duration::from_millis(ASKED_MS.into()));
            if self.stop.asked() {
                return None;
            }
            match connected {
                Ok(stream) => return Some(stream),
                Err(RecvTimeoutError::Disconnected) => return Some(Err(failed("no answer"))),
                Err(RecvTimeoutError::Timeout) if asleep && Instant::now() < wake_by => {
                    (self.fill)(&mut [], None);
                    self.passed = Instant::now();
                }
                Err(RecvTimeoutError::Timeout) => self.pass(),
            }
        }
    }

    fn wait(&mut self, time: Duration) {
        let until = Instant::now() + time;
        while !self.stop.asked() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(ASKED_MS.into()));
            self.pass();
        }
    }

    /// Throw away what would have been heard since the last time.
    fn pass(&mut self) {
        // Zero if that is still to come.
        let late = self.passed.elapsed().as_micros() as u64;
        let frames = late * u64::from(self.rate) / 1_000_000;
        self.passed += Duration::from_micros(frames * 1_000_000 / u64::from(self.rate));
        let mut left = frames as usize;
        while left > 0 {
            let part = left.min(CHUNK);
            (self.fill)(&mut self.buffer[..part * self.channels], None);
            left -= part;
        }
    }

    /// Play until something ends it.
    fn play(&mut self, mut stream: Stream) -> InputError {
        let mut next = Ok(stream.wanted);
        loop {
            match next {
                Ok(wanted) => next = self.step(&mut stream, wanted),
                Err(e) => return e,
            }
        }
    }

    /// Send `wanted` bytes, and wait until it wants more.
    fn step(&mut self, stream: &mut Stream, wanted: usize) -> Result<usize> {
        self.write(stream, wanted)?;
        let server = &mut stream.server;
        let question = server.send(&Command::GetPlaybackLatency(pa::LatencyParams {
            channel: stream.channel,
            now: std::time::SystemTime::now(),
        }))?;
        let mut silent = Instant::now();
        loop {
            // It waits for a message, and takes nothing from it yet.
            if let Err(e) = server.socket.fill_buf() {
                let waits = matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut);
                if !waits || silent.elapsed() > SILENT_FOR {
                    return Err(e.into());
                }
                self.pass();
                continue;
            }
            silent = Instant::now();
            match server.receive()? {
                Message::Wanted(bytes) => return Ok(bytes as usize),
                Message::Reply(seq) if seq == question => {
                    stream.clock.hear(&server.answer()?, now_ns());
                }
                Message::Killed => {
                    return Err(InputError::CaptureFailed("the output is gone".into()))
                }
                _ => {}
            }
        }
    }

    fn write(&mut self, stream: &mut Stream, wanted: usize) -> Result<()> {
        let mut left = wanted / (self.channels * size_of::<f32>());
        while left > 0 {
            let frames = left.min(CHUNK);
            let samples = &mut self.buffer[..frames * self.channels];
            (self.fill)(samples, stream.clock.heard(stream.written));
            self.bytes.clear();
            self.bytes
                .extend(samples.iter().flat_map(|s| s.to_le_bytes()));
            let socket = stream.server.socket.get_mut();
            pa::write_memblock(socket, stream.channel, &self.bytes, 0).map_err(failed)?;
            stream.written += self.bytes.len() as i64;
            left -= frames;
        }
        self.passed = Instant::now() + Duration::from_millis(HELD_MS.into());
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
