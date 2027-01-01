// SPDX-License-Identifier: Apache-2.0

//! Capture from the sound server of a Linux desktop: PulseAudio, or PipeWire
//! through its PulseAudio side. cpal only sees ALSA's devices, which have
//! neither virtual outputs nor monitors.
//!
//! Our output is a `module-null-sink` that is there while something captures
//! it. The sound server would keep it after we are gone, so it is removed by
//! the last capture, by [`shut_down`], and, after a crash, by the next
//! daemon's [`clean_up`].
//!
//! A thread per capture reads the audio and hears of every new stream on the
//! server. One of our own on the captured output would go round in circles: it
//! is moved to another output, or, when a real output is captured, the capture
//! ends with an error.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
use std::io::{BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use pulseaudio::protocol::{self as pa, Command, CommandReply, Prop, Props};

use super::{InputDevice, InputError, LiveInput};
use crate::device_names::unique;
use crate::live::{self, LiveWriter};

pub(super) mod bluetooth;
#[cfg(feature = "auracast")]
pub(super) mod broadcast;

/// Our output's name on the server and in the sound settings.
const OUTPUT: &str = "audio_ninja";
pub(super) const OUTPUT_LABEL: &str = "Audio Ninja";
/// Which process an output of ours belongs to, in its module's arguments.
const OWNER: &str = "audio_ninja.owner";
/// How long the server may take to answer.
const REPLY_TIMEOUT: Duration = Duration::from_secs(1);
/// Audio the server sends at a time.
const FRAGMENT_MS: u32 = 10;
/// Stereo: programs with more channels are mixed down by the server, and
/// ones with fewer spread over both.
const CHANNELS: usize = 2;
const COOKIE_LENGTH: usize = 256;
/// The largest message taken from the server: the most it sends at once.
const MAX_MESSAGE: usize = pa::MAX_MEMBLOCKQ_LENGTH;
/// Moves of our own streams in a row before giving up: something moves them
/// back.
const MAX_MOVES: u32 = 20;
/// Moves this far apart are not in a row.
const MOVES_APART: Duration = Duration::from_secs(5);

type Result<T> = std::result::Result<T, InputError>;

fn failed(e: impl std::fmt::Display) -> InputError {
    InputError::CaptureFailed(format!("the sound server: {e}"))
}

fn text(s: &CStr) -> String {
    s.to_string_lossy().into_owned()
}

fn c_string(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

fn prop(props: &Props, key: Prop) -> Option<String> {
    let value = props.get(key)?;
    let value = value.strip_suffix(&[0]).unwrap_or(value);
    Some(String::from_utf8_lossy(value).into_owned())
}

// ===== Talking to the server =====

/// One connection. Requests are answered one at a time.
struct Server {
    socket: BufReader<UnixStream>,
    version: u16,
    seq: u32,
    /// The payload of the last message.
    payload: Vec<u8>,
}

/// What the server sent; the payload is in [`Server::payload`].
#[derive(Debug, PartialEq)]
enum Message {
    Audio,
    /// The answer to a request, with its number.
    Reply(u32),
    Refused(u32, String),
    /// The streams on the server changed.
    Streams,
    /// The server wants this many more bytes of what we play.
    Wanted(u32),
    /// The output that is captured or played on is gone.
    Killed,
    Other,
}

impl Server {
    fn connect(path: &Path) -> Result<Self> {
        let mut server = Self::over(Self::socket(path)?);
        server.introduce()?;
        Ok(server)
    }

    fn socket(path: &Path) -> Result<UnixStream> {
        let socket = UnixStream::connect(path)
            .map_err(|e| InputError::BackendError(format!("no answer from it: {e}")))?;
        socket.set_read_timeout(Some(REPLY_TIMEOUT))?;
        socket.set_write_timeout(Some(REPLY_TIMEOUT))?;
        Ok(socket)
    }

    fn over(socket: UnixStream) -> Self {
        Self {
            socket: BufReader::new(socket),
            version: pa::MAX_VERSION,
            seq: 0,
            payload: Vec::new(),
        }
    }

    /// Say who we are. Comes before everything else.
    fn introduce(&mut self) -> Result<()> {
        let auth: pa::AuthReply = self.ask(Command::Auth(pa::AuthParams {
            version: pa::MAX_VERSION,
            supports_shm: false,
            supports_memfd: false,
            // PipeWire looks at nothing but its length.
            cookie: pulseaudio::cookie_path_from_env()
                .and_then(|p| std::fs::read(p).ok())
                .unwrap_or_else(|| vec![0; COOKIE_LENGTH]),
        }))?;
        self.version = self.version.min(auth.version);
        let mut props = Props::new();
        props.set(Prop::ApplicationName, c_string(OUTPUT_LABEL));
        props.set(
            Prop::ApplicationProcessId,
            c_string(&std::process::id().to_string()),
        );
        let _: pa::SetClientNameReply = self.ask(Command::SetClientName(props))?;
        Ok(())
    }

    fn send(&mut self, command: &Command) -> Result<u32> {
        self.seq += 1;
        let mut message = Vec::new();
        pa::write_command_message(&mut message, self.seq, command, self.version).map_err(failed)?;
        self.socket.get_mut().write_all(&message)?;
        Ok(self.seq)
    }

    fn receive(&mut self) -> Result<Message> {
        let head = pa::read_descriptor(&mut self.socket).map_err(failed)?;
        let length = head.length as usize;
        if length > MAX_MESSAGE {
            return Err(failed("a message is too long"));
        }
        self.payload.resize(length, 0);
        self.socket.read_exact(&mut self.payload)?;
        if head.channel != u32::MAX {
            return Ok(Message::Audio);
        }
        let mut payload = &self.payload[..];
        let mut fields = pa::TagStructReader::new(&mut payload, self.version);
        let (Ok(tag), Ok(seq)) = (fields.read_enum::<pa::CommandTag>(), fields.read_u32()) else {
            return Ok(Message::Other);
        };
        Ok(match tag {
            pa::CommandTag::Reply => Message::Reply(seq),
            pa::CommandTag::Error => Message::Refused(
                seq,
                fields
                    .read_enum::<pa::PulseError>()
                    .map_or("it refused".into(), |e| format!("{e:?}")),
            ),
            pa::CommandTag::SubscribeEvent => Message::Streams,
            // Its first field is the stream: there is one to a connection.
            pa::CommandTag::Request => match (fields.read_u32(), fields.read_u32()) {
                (Ok(_), Ok(bytes)) => Message::Wanted(bytes),
                _ => Message::Other,
            },
            pa::CommandTag::RecordStreamKilled | pa::CommandTag::PlaybackStreamKilled => {
                Message::Killed
            }
            _ => Message::Other,
        })
    }

    /// Send a request and wait for its answer to be the payload. Audio and
    /// events that come first are dropped.
    fn request(&mut self, command: Command) -> Result<()> {
        let sent = self.send(&command)?;
        loop {
            match self.receive()? {
                Message::Reply(seq) if seq == sent => return Ok(()),
                Message::Refused(seq, why) if seq == sent => return Err(failed(why)),
                _ => {}
            }
        }
    }

    fn ask<R: CommandReply>(&mut self, command: Command) -> Result<R> {
        self.request(command)?;
        self.answer()
    }

    /// The last message, which is a reply.
    fn answer<R: CommandReply>(&self) -> Result<R> {
        let mut payload = &self.payload[..];
        let mut fields = pa::TagStructReader::new(&mut payload, self.version);
        // Tag and number, read before.
        fields.read_u32().map_err(failed)?;
        fields.read_u32().map_err(failed)?;
        fields.read().map_err(failed)
    }

    fn outputs(&mut self) -> Result<Vec<pa::SinkInfo>> {
        self.ask(Command::GetSinkInfoList)
    }

    fn default_output(&mut self) -> Result<Option<CString>> {
        let info: pa::ServerInfo = self.ask(Command::GetServerInfo)?;
        Ok(info.default_sink_name)
    }

    /// Our own streams that play on output `index`.
    fn own_streams_on(&mut self, index: u32) -> Result<Vec<u32>> {
        let streams = self.streams()?;
        let there = streams.into_iter().filter(|s| s.sink_index == index);
        let ours = self.ours_of(there.collect())?;
        Ok(ours.iter().map(|s| s.index).collect())
    }

    /// Our own streams that play anywhere.
    fn own_streams(&mut self) -> Result<Vec<pa::SinkInputInfo>> {
        let streams = self.streams()?;
        self.ours_of(streams)
    }

    fn streams(&mut self) -> Result<Vec<pa::SinkInputInfo>> {
        self.ask(Command::GetSinkInputInfoList)
    }

    fn ours_of(&mut self, mut streams: Vec<pa::SinkInputInfo>) -> Result<Vec<pa::SinkInputInfo>> {
        if streams.is_empty() {
            return Ok(streams);
        }
        let us = std::process::id().to_string();
        let ours = |props: &Props| prop(props, Prop::ApplicationProcessId).as_ref() == Some(&us);
        let clients: Vec<pa::ClientInfo> = self.ask(Command::GetClientInfoList)?;
        streams.retain(|s| {
            ours(&s.props)
                || clients
                    .iter()
                    .any(|c| Some(c.index) == s.client_index && ours(&c.props))
        });
        Ok(streams)
    }
}

fn server_path() -> Result<PathBuf> {
    pulseaudio::socket_path_from_env()
        .ok_or_else(|| InputError::BackendError("none is running for this user".into()))
}

// ===== Our output =====

/// How many captures use our output, by the server's socket. Held while the
/// output is made or removed.
static USERS: Mutex<BTreeMap<PathBuf, usize>> = Mutex::new(BTreeMap::new());

fn users() -> MutexGuard<'static, BTreeMap<PathBuf, usize>> {
    USERS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps our output on the server.
struct OurOutput {
    path: PathBuf,
}

impl OurOutput {
    fn hold(path: &Path, server: &mut Server) -> Result<Self> {
        let mut users = users();
        if !has_our_output(server)? {
            remove_stale(server)?;
            let me = owner(std::process::id()).unwrap_or_default();
            // `monitor.channel-volumes` is PipeWire's: without it the volume
            // of the output would change nothing.
            let arguments = format!(
                "sink_name={OUTPUT} channels={CHANNELS} channel_map=front-left,front-right \
                 sink_properties='device.description=\"{OUTPUT_LABEL}\" {OWNER}=\"{me}\" \
                 monitor.channel-volumes=\"true\"'"
            );
            server.request(Command::LoadModule(pa::LoadModuleParams {
                name: c_string("module-null-sink"),
                arguments: Some(c_string(&arguments)),
            }))?;
        }
        *users.entry(path.to_path_buf()).or_default() += 1;
        Ok(Self {
            path: path.to_path_buf(),
        })
    }
}

impl Drop for OurOutput {
    fn drop(&mut self) {
        let mut users = users();
        let Some(count) = users.get_mut(&self.path) else {
            return;
        };
        *count -= 1;
        if *count > 0 {
            return;
        }
        users.remove(&self.path);
        // A server that is gone took the output with it.
        let _ = Server::connect(&self.path).and_then(|mut s| remove_outputs(&mut s, is_mine));
    }
}

/// A process as "1234:audio-ninja-dae": its number alone is used again.
fn owner(pid: u32) -> Option<String> {
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let name: String = name
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        .collect();
    Some(format!("{pid}:{name}"))
}

/// The owner in the arguments of a module of ours.
fn owner_in(arguments: &str) -> Option<&str> {
    let (_, rest) = arguments.split_once(OWNER)?;
    let rest = rest.trim_start_matches(['=', '"', '\\', '\'']);
    Some(rest.split(['"', '\\', '\'', ' ']).next().unwrap_or(rest))
}

fn is_mine(owner_of_output: &str) -> bool {
    owner(std::process::id()).as_deref() == Some(owner_of_output)
}

/// Its process no longer runs.
fn is_stale(owner_of_output: &str) -> bool {
    let pid = owner_of_output.split(':').next().unwrap_or_default();
    pid.parse().ok().and_then(owner).as_deref() != Some(owner_of_output)
}

/// The modules of outputs called Audio Ninja, with their owners.
fn our_modules(server: &mut Server) -> Result<Vec<(u32, String)>> {
    let modules: Vec<pa::ModuleInfo> = server.ask(Command::GetModuleInfoList)?;
    Ok(modules
        .iter()
        .filter(|m| m.name.as_c_str() == c"module-null-sink")
        .filter_map(|m| {
            let arguments = text(m.argument.as_ref()?);
            Some((m.index, owner_in(&arguments)?.to_string()))
        })
        .collect())
}

/// Our output is there; an error if it is another Audio Ninja's.
fn has_our_output(server: &mut Server) -> Result<bool> {
    let owners = our_modules(server)?;
    if owners.iter().any(|(_, o)| is_mine(o)) {
        return Ok(true);
    }
    if owners.iter().any(|(_, o)| !is_stale(o)) {
        return Err(InputError::DeviceBusy(
            "another Audio Ninja on this computer already plays its sound".into(),
        ));
    }
    Ok(false)
}

fn remove_outputs(server: &mut Server, which: impl Fn(&str) -> bool) -> Result<()> {
    for (module, owner) in our_modules(server)? {
        if which(&owner) {
            server.request(Command::UnloadModule(module))?;
        }
    }
    Ok(())
}

fn remove_stale(server: &mut Server) -> Result<()> {
    remove_outputs(server, is_stale)
}

pub fn clean_up() {
    if let Ok(path) = server_path() {
        let _ = Server::connect(&path).and_then(|mut s| remove_stale(&mut s));
    }
}

pub fn shut_down() {
    let paths: Vec<PathBuf> = std::mem::take(&mut *users()).into_keys().collect();
    for path in paths {
        let _ = Server::connect(&path).and_then(|mut s| remove_outputs(&mut s, is_mine));
    }
}

// ===== Capturing =====

/// What is captured.
struct Captured {
    /// The source to record.
    source: CString,
    /// The output it hears.
    output: u32,
    label: String,
    ours: Option<OurOutput>,
}

pub fn check() -> Result<()> {
    Server::connect(&server_path()?).map(|_| ())
}

pub fn open(rate: u32, target_ms: u32) -> Result<LiveInput> {
    open_at(&server_path()?, rate, target_ms)
}

fn open_at(path: &Path, rate: u32, target_ms: u32) -> Result<LiveInput> {
    let mut server = Server::connect(path)?;
    let before = server.default_output()?;
    let ours = OurOutput::hold(path, &mut server)?;
    let output = server
        .outputs()?
        .into_iter()
        .find(|o| o.name.as_c_str() == c_string(OUTPUT).as_c_str())
        .ok_or_else(|| failed("the output “Audio Ninja” did not appear"))?;
    let captured = Captured {
        source: output
            .monitor_source_name
            .unwrap_or_else(|| c_string(&format!("{OUTPUT}.monitor"))),
        output: output.index,
        label: "This computer's sound".into(),
        ours: Some(ours),
    };
    capture(path, server, captured, before, rate, target_ms)
}

pub fn monitors() -> Vec<InputDevice> {
    server_path()
        .and_then(|path| monitors_at(&path))
        .unwrap_or_default()
}

fn monitors_at(path: &Path) -> Result<Vec<InputDevice>> {
    let sources = monitor_sources(&mut Server::connect(path)?)?;
    let devices = sources.into_iter().map(|(label, source, _)| {
        let rate = source.sample_spec.sample_rate;
        let mut device = InputDevice::new(
            text(&source.name),
            label,
            "monitor".into(),
            CHANNELS as u32,
            rate,
        );
        // The server converts to any rate.
        device.sample_rates = vec![44_100, 48_000, 96_000];
        device
    });
    Ok(devices.collect())
}

pub fn default_output_channels() -> Option<usize> {
    let mut server = Server::connect(&server_path().ok()?).ok()?;
    channels_of_default(&mut server)
}

fn channels_of_default(server: &mut Server) -> Option<usize> {
    let default = server.default_output().ok()??;
    let outputs = server.outputs().ok()?;
    let output = outputs.into_iter().find(|o| o.name == default)?;
    let ours = text(&output.name).starts_with(OUTPUT);
    (!ours).then_some(usize::from(output.sample_spec.channels))
}

pub fn bluetooth_address() -> Option<String> {
    let mut server = Server::connect(&server_path().ok()?).ok()?;
    address_we_play_on(&mut server)
}

/// `None` also if our streams are on several outputs: which one a device of ours
/// stands for can't be told then.
fn address_we_play_on(server: &mut Server) -> Option<String> {
    let outputs = server.outputs().ok()?;
    let mut ours = server.own_streams().ok()?;
    ours.retain(|s| !bluetooth::is_on_one_output(s));
    let mut on = ours.iter().map(|s| s.sink_index);
    let output = match on.next() {
        Some(first) if on.all(|i| i == first) => outputs.iter().find(|o| o.index == first)?,
        Some(_) => return None,
        None => {
            let default = server.default_output().ok()??;
            outputs.iter().find(|o| o.name == default)?
        }
    };
    bluetooth::address(&output.props)
}

fn label(source: &pa::SourceInfo) -> String {
    let name = source.description.as_ref().unwrap_or(&source.name);
    text(name)
}

/// The monitors of all outputs but ours, by the names they are listed under,
/// with the outputs they hear.
fn monitor_sources(server: &mut Server) -> Result<Vec<(String, pa::SourceInfo, u32)>> {
    let sources: Vec<pa::SourceInfo> = server.ask(Command::GetSourceInfoList)?;
    let mut monitors: Vec<(String, pa::SourceInfo, u32)> = Vec::new();
    for source in sources {
        let Some(output) = source.monitor_of_sink_index else {
            continue;
        };
        if text(&source.name).starts_with(OUTPUT) {
            continue;
        }
        let taken = |name: &str| monitors.iter().any(|(known, ..)| known == name);
        let label = unique(&label(&source), taken);
        monitors.push((label, source, output));
    }
    Ok(monitors)
}

pub fn open_monitor(device: &str, rate: u32, target_ms: u32) -> Option<Result<LiveInput>> {
    open_monitor_at(&server_path().ok()?, device, rate, target_ms)
}

fn open_monitor_at(
    path: &Path,
    device: &str,
    rate: u32,
    target_ms: u32,
) -> Option<Result<LiveInput>> {
    let mut server = Server::connect(path).ok()?;
    let (label, source, output) = monitor_sources(&mut server)
        .ok()?
        .into_iter()
        .find(|(label, s, _)| text(&s.name) == device || label == device)?;
    let captured = Captured {
        label,
        source: source.name,
        output,
        ours: None,
    };
    Some(capture(path, server, captured, None, rate, target_ms))
}

fn capture(
    path: &Path,
    control: Server,
    captured: Captured,
    before: Option<CString>,
    rate: u32,
    target_ms: u32,
) -> Result<LiveInput> {
    let mut keeper = Keeper {
        control,
        output: captured.output,
        ours: captured.ours.is_some(),
        before,
        moves: 0,
        moved: Instant::now(),
    };
    keeper.keep_out()?;

    let mut stream = Server::connect(path)?;
    stream.request(Command::Subscribe(pa::SubscriptionMask::SINK_INPUT))?;
    let frame = CHANNELS * size_of::<f32>();
    let format = pa::SampleSpec {
        format: pa::SampleFormat::Float32Le,
        channels: CHANNELS as u8,
        sample_rate: rate,
    };
    let mut props = Props::new();
    props.set(Prop::MediaName, c_string("Playing through Audio Ninja"));
    let reply: pa::CreateRecordStreamReply =
        stream.ask(Command::CreateRecordStream(pa::RecordStreamParams {
            sample_spec: format,
            channel_map: pa::ChannelMap::stereo(),
            source_name: Some(captured.source),
            buffer_attr: pa::stream::BufferAttr {
                max_length: u32::MAX,
                fragment_size: rate * FRAGMENT_MS / 1000 * frame as u32,
                ..Default::default()
            },
            flags: pa::stream::StreamFlags {
                // Without its output it would record a microphone.
                no_move: true,
                adjust_latency: true,
                ..Default::default()
            },
            props,
            ..Default::default()
        }))?;
    if reply.sample_spec != format {
        return Err(InputError::InvalidFormat(format!(
            "the sound server offers {:?}",
            reply.sample_spec
        )));
    }

    let (writer, mut input) = live::channel(&captured.label, rate, CHANNELS, target_ms);
    // From here on audio may pause for as long as it likes.
    stream.socket.get_ref().set_read_timeout(None)?;
    let socket = stream.socket.get_ref().try_clone()?;
    let stopping = Arc::new(AtomicBool::new(false));
    let thread = {
        let stopping = stopping.clone();
        let ours = captured.ours;
        std::thread::Builder::new()
            .name("system-audio".into())
            .spawn(move || {
                run(stream, keeper, writer, &stopping);
                drop(ours);
            })?
    };
    input.set_guard(Box::new(Capture {
        socket,
        stopping,
        thread: Some(thread),
    }));
    Ok(input)
}

/// Capture until told to stop or an error, which goes to the engine.
fn run(mut stream: Server, mut keeper: Keeper, mut writer: LiveWriter, stopping: &AtomicBool) {
    let error = loop {
        match stream.receive() {
            Ok(Message::Audio) => {
                let (samples, _) = stream.payload.as_chunks::<4>();
                writer.push(samples, CHANNELS, f32::from_le_bytes);
            }
            Ok(Message::Streams) => {
                if let Err(e) = keeper.keep_out() {
                    break e;
                }
            }
            Ok(Message::Killed) => break InputError::CaptureFailed("the output is gone".into()),
            Ok(_) => {}
            Err(e) => break e,
        }
    };
    if !stopping.load(Ordering::Acquire) {
        writer.fail(error.to_string());
    }
}

/// Stops a capture when the live input goes away.
struct Capture {
    socket: UnixStream,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = self.socket.shutdown(Shutdown::Both);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Keeps what we play out of what we capture.
struct Keeper {
    control: Server,
    /// The captured output.
    output: u32,
    /// It is ours, which nothing of ours has to play on.
    ours: bool,
    /// The default output before the user chose ours.
    before: Option<CString>,
    /// Moves in a row, and when the last one was.
    moves: u32,
    moved: Instant,
}

impl Keeper {
    fn keep_out(&mut self) -> Result<()> {
        let streams = self.control.own_streams_on(self.output)?;
        if streams.is_empty() {
            return Ok(());
        }
        if self.moved.elapsed() > MOVES_APART {
            self.moves = 0;
        }
        self.moved = Instant::now();
        let to = if self.ours { self.elsewhere()? } else { None };
        let Some(to) = to.filter(|_| self.moves < MAX_MOVES) else {
            return Err(InputError::CaptureFailed(
                "Audio Ninja plays on the output it captures; choose another output for it".into(),
            ));
        };
        for stream in streams {
            self.moves += 1;
            // One that has just ended is no loss.
            let _ = self
                .control
                .request(Command::MoveSinkInput(pa::MoveStreamParams {
                    index: Some(stream),
                    device_index: Some(to),
                    device_name: None,
                }));
        }
        Ok(())
    }

    /// Where our streams go instead: the default output, now or before, or
    /// else a real one.
    fn elsewhere(&mut self) -> Result<Option<u32>> {
        let default = self.control.default_output()?;
        let outputs = self.control.outputs()?;
        let others: Vec<_> = outputs.iter().filter(|o| o.index != self.output).collect();
        let named = |name: &Option<CString>| {
            let name = name.as_ref()?;
            others.iter().find(|o| o.name == *name)
        };
        let real = others
            .iter()
            .find(|o| o.flags.contains(pa::SinkFlags::HARDWARE));
        Ok(named(&default)
            .or_else(|| named(&self.before))
            .or(real)
            .or(others.first())
            .map(|o| o.index))
    }
}

#[cfg(test)]
mod tests;
