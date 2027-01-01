// SPDX-License-Identifier: Apache-2.0

//! Against a small sound server that keeps outputs, modules and streams as
//! the real ones do, and plays what the test tells it to.

use std::os::unix::net::UnixListener;
use std::time::Instant;

use super::*;
use crate::live::LiveRead;

pub(super) const RATE: u32 = 48_000;
/// The output that is there from the start.
const SPEAKERS: u32 = 1;

#[derive(Default)]
pub(super) struct World {
    pub(super) outputs: Vec<pa::SinkInfo>,
    /// What our streams to one output sent there.
    pub(super) played: BTreeMap<u32, Vec<f32>>,
    pub(super) modules: Vec<pa::ModuleInfo>,
    streams: Vec<pa::SinkInputInfo>,
    default: CString,
    next: u32,
    /// Connections that asked for events, and ones that record, by output.
    listening: Vec<UnixStream>,
    recording: Vec<(UnixStream, u32)>,
    /// As PulseAudio calls itself, and PipeWire in its place.
    pub(super) called: &'static str,
    /// What people see instead of an output's name.
    label: Option<&'static str>,
}

impl World {
    pub(super) fn add_output(&mut self, name: &str, flags: pa::SinkFlags) -> u32 {
        self.next += 1;
        let mut output = pa::SinkInfo::new_dummy(self.next);
        output.name = c_string(name);
        output.monitor_source_name = Some(c_string(&format!("{name}.monitor")));
        output.flags = flags;
        self.outputs.push(output);
        self.next
    }

    fn sources(&self) -> Vec<pa::SourceInfo> {
        let mut sources: Vec<_> = self
            .outputs
            .iter()
            .map(|o| pa::SourceInfo {
                index: o.index + 100,
                name: o.monitor_source_name.clone().unwrap(),
                description: Some(c_string(&format!(
                    "Monitor of {}",
                    self.label.unwrap_or(&text(&o.name))
                ))),
                monitor_of_sink_index: Some(o.index),
                sample_spec: o.sample_spec,
                channel_map: pa::ChannelMap::stereo(),
                ..Default::default()
            })
            .collect();
        sources.push(pa::SourceInfo {
            index: 99,
            name: c_string("microphone"),
            sample_spec: self.outputs[0].sample_spec,
            channel_map: pa::ChannelMap::stereo(),
            ..Default::default()
        });
        sources
    }

    /// A stream of process `pid` starts to play.
    fn add_stream(&mut self, pid: u32, output: u32) -> u32 {
        self.next += 1;
        let mut props = Props::new();
        props.set(Prop::ApplicationProcessId, c_string(&pid.to_string()));
        self.streams.push(pa::SinkInputInfo {
            index: self.next,
            sink_index: output,
            sample_spec: self.outputs[0].sample_spec,
            channel_map: pa::ChannelMap::stereo(),
            cvolume: pa::ChannelVolume::norm(2),
            props,
            ..Default::default()
        });
        let event = Command::SubscribeEvent(pa::SubscriptionEvent {
            event_facility: pa::SubscriptionEventFacility::SinkInput,
            event_type: pa::SubscriptionEventType::New,
            index: Some(self.next),
        });
        for socket in &mut self.listening {
            let _ = pa::write_command_message(socket, u32::MAX, &event, pa::MAX_VERSION);
        }
        self.next
    }

    fn output_of(&self, stream: u32) -> u32 {
        let stream = self.streams.iter().find(|s| s.index == stream);
        stream.unwrap().sink_index
    }

    fn output(&self, name: &str) -> Option<u32> {
        let output = self.outputs.iter().find(|o| text(&o.name) == name)?;
        Some(output.index)
    }

    /// What is heard on `output`, to those that record it.
    fn play(&mut self, output: u32, samples: &[f32]) {
        let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        for (socket, heard) in &mut self.recording {
            if *heard == output {
                let _ = pa::write_memblock(socket, 0, &bytes, 0);
            }
        }
    }
}

pub(super) struct FakeServer {
    pub(super) path: PathBuf,
    world: Arc<Mutex<World>>,
    _dir: tempfile::TempDir,
}

impl FakeServer {
    pub(super) fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("native");
        let listener = UnixListener::bind(&path).unwrap();
        let mut world = World::default();
        assert_eq!(
            world.add_output("speakers", pa::SinkFlags::HARDWARE),
            SPEAKERS
        );
        world.default = c_string("speakers");
        let world = Arc::new(Mutex::new(world));
        {
            let world = world.clone();
            std::thread::spawn(move || {
                for socket in listener.incoming().flatten() {
                    let world = world.clone();
                    std::thread::spawn(move || serve(socket, &world));
                }
            });
        }
        Self {
            path,
            world,
            _dir: dir,
        }
    }

    pub(super) fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap()
    }

    fn connect(&self) -> Server {
        Server::connect(&self.path).unwrap()
    }
}

/// Answer one connection until it ends.
fn serve(socket: UnixStream, world: &Mutex<World>) {
    let version = pa::MAX_VERSION;
    let mut reader = BufReader::new(socket.try_clone().unwrap());
    let mut out = socket.try_clone().unwrap();
    while let Ok((seq, command)) = pa::read_command_message(&mut reader, version) {
        if let Command::CreatePlaybackStream(asked) = command {
            return play(reader, out, seq, asked, world);
        }
        // Held while answering, so that events and audio come in between.
        let mut world = world.lock().unwrap();
        macro_rules! reply {
            ($r:expr) => {
                pa::write_reply_message(&mut out, seq, &$r, version)
            };
        }
        let sent = match command {
            Command::Auth(_) => reply!(pa::AuthReply {
                version,
                ..Default::default()
            }),
            Command::SetClientName(_) => reply!(pa::SetClientNameReply { client_id: 7 }),
            Command::GetServerInfo => reply!(pa::ServerInfo {
                default_sink_name: Some(world.default.clone()),
                sample_spec: world.outputs[0].sample_spec,
                channel_map: pa::ChannelMap::stereo(),
                server_name: Some(c_string(world.called)),
                ..Default::default()
            }),
            Command::GetSinkInfoList => reply!(world.outputs),
            Command::GetSourceInfoList => reply!(world.sources()),
            Command::GetSinkInputInfoList => reply!(world.streams),
            Command::GetClientInfoList => reply!(Vec::<pa::ClientInfo>::new()),
            Command::GetCardInfoList => reply!(Vec::<pa::CardInfo>::new()),
            Command::GetModuleInfoList => reply!(world.modules),
            Command::LoadModule(module) => {
                let output = world.add_output("audio_ninja", pa::SinkFlags::empty());
                world.modules.push(pa::ModuleInfo {
                    index: output,
                    name: module.name,
                    argument: module.arguments,
                    ..Default::default()
                });
                reply!(pa::LookupReply(output))
            }
            Command::UnloadModule(index) => {
                world.modules.retain(|m| m.index != index);
                world.outputs.retain(|o| o.index != index);
                pa::write_ack_message(&mut out, seq)
            }
            Command::MoveSinkInput(to) => {
                for s in &mut world.streams {
                    if Some(s.index) == to.index {
                        s.sink_index = to.device_index.unwrap();
                    }
                }
                pa::write_ack_message(&mut out, seq)
            }
            Command::Subscribe(_) => {
                world.listening.push(socket.try_clone().unwrap());
                pa::write_ack_message(&mut out, seq)
            }
            Command::CreateRecordStream(asked) => {
                assert!(asked.flags.no_move);
                let sources = world.sources();
                let source = sources
                    .iter()
                    .find(|s| Some(&s.name) == asked.source_name.as_ref());
                let heard = source.unwrap().monitor_of_sink_index.unwrap();
                world.recording.push((socket.try_clone().unwrap(), heard));
                reply!(pa::CreateRecordStreamReply {
                    sample_spec: asked.sample_spec,
                    channel_map: asked.channel_map,
                    ..Default::default()
                })
            }
            other => panic!("unexpected {other:?}"),
        };
        if sent.is_err() {
            break;
        }
    }
}

/// What an output holds before it is heard.
const LINK_USEC: u64 = 150_000;

/// Take what a stream sends, as fast as it would be heard, until its output is gone.
fn play(
    mut reader: BufReader<UnixStream>,
    mut out: UnixStream,
    seq: u32,
    asked: pa::PlaybackStreamParams,
    world: &Mutex<World>,
) {
    let version = pa::MAX_VERSION;
    assert!(asked.flags.no_move, "it would go to other speakers");
    let name = text(asked.sink_name.as_ref().unwrap());
    let Some(output) = world.lock().unwrap().output(&name) else {
        let _ = pa::write_error(&mut out, seq, &pa::PulseError::NoEntity);
        return;
    };
    let wanted = asked.buffer_attr.target_length;
    let reply = pa::CreatePlaybackStreamReply {
        channel: 3,
        requested_bytes: wanted,
        sample_spec: asked.sample_spec,
        channel_map: asked.channel_map,
        buffer_attr: asked.buffer_attr,
        ..Default::default()
    };
    pa::write_reply_message(&mut out, seq, &reply, version).unwrap();
    let part = asked.buffer_attr.minimum_request_length;
    let frame = u32::from(asked.sample_spec.channels) * 4;
    let pause = Duration::from_secs(1) * (part / frame) / asked.sample_spec.sample_rate;
    let (mut sent, mut heard) = (0i64, 0i64);
    while let Ok(head) = pa::read_descriptor(&mut reader) {
        let mut message = vec![0; head.length as usize];
        if reader.read_exact(&mut message).is_err() {
            return;
        }
        if head.channel != u32::MAX {
            let (samples, _) = message.as_chunks::<4>();
            let samples = samples.iter().map(|s| f32::from_le_bytes(*s));
            world
                .lock()
                .unwrap()
                .played
                .entry(output)
                .or_default()
                .extend(samples);
            sent += message.len() as i64;
            continue;
        }
        // The only question on this connection: the latency.
        let mut message = &message[..];
        let mut fields = pa::TagStructReader::new(&mut message, version);
        let (_tag, seq) = (fields.read_u32().unwrap(), fields.read_u32().unwrap());
        let now = std::time::SystemTime::now();
        let latency = pa::PlaybackLatency {
            sink_usec: LINK_USEC,
            source_usec: 0,
            playing: true,
            local_time: now,
            remote_time: now,
            write_offset: sent,
            read_offset: heard,
            underrun_for: 0,
            playing_for: heard as u64,
        };
        let _ = pa::write_reply_message(&mut out, seq, &latency, version);
        std::thread::sleep(pause);
        let there = world.lock().unwrap().output(&name).is_some();
        let next = if there {
            heard += i64::from(part);
            Command::Request(pa::Request {
                channel: 3,
                length: part,
            })
        } else {
            Command::PlaybackStreamKilled(3)
        };
        if pa::write_command_message(&mut out, u32::MAX, &next, version).is_err() {
            return;
        }
    }
}

pub(super) fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let give_up = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < give_up, "{what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Read until audio other than silence comes, and return its first samples.
fn heard(input: &mut LiveInput) -> Vec<f32> {
    let mut got = None;
    eventually("nothing is heard", || {
        if let LiveRead::Block(b) = input.read_block(480, 0) {
            got = Some(b.channels.iter().map(|c| c[0]).collect());
        }
        got.is_some()
    });
    got.unwrap()
}

#[test]
fn test_plays_what_is_sent_to_our_output() {
    let server = FakeServer::start();
    let mut input = open_at(&server.path, RATE, 10).unwrap();
    assert_eq!(input.info().channels, 2);
    let ours = server.world().output("audio_ninja").expect("our output");

    let frames: Vec<f32> = [0.5, -0.25].repeat(2048);
    server.world().play(SPEAKERS, &[0.9; 4096]);
    server.world().play(ours, &frames);
    assert_eq!(heard(&mut input), [0.5, -0.25]);
    assert_eq!(input.stats().error, None);

    drop(input);
    assert_eq!(server.world().output("audio_ninja"), None, "it is removed");
}

/// Loading it again opens the new capture before the old one ends.
#[test]
fn test_captures_share_our_output() {
    let server = FakeServer::start();
    let first = open_at(&server.path, RATE, 10).unwrap();
    let mut second = open_at(&server.path, RATE, 10).unwrap();
    assert_eq!(server.world().modules.len(), 1);
    drop(first);
    let ours = server.world().output("audio_ninja").expect("still in use");
    server.world().play(ours, &[0.5; 4096]);
    assert_eq!(heard(&mut second), [0.5, 0.5]);
    drop(second);
    assert_eq!(server.world().modules.len(), 0);
}

#[test]
fn test_our_own_streams_leave_our_output() {
    let server = FakeServer::start();
    let me = std::process::id();
    let input = open_at(&server.path, RATE, 10).unwrap();
    let ours = server.world().output("audio_ninja").unwrap();
    // The user chose our output for everything.
    server.world().default = c_string("audio_ninja");
    let (mine, other) = {
        let mut world = server.world();
        (world.add_stream(me, ours), world.add_stream(me + 1, ours))
    };
    eventually("it stays on our output", || {
        server.world().output_of(mine) == SPEAKERS
    });
    assert_eq!(server.world().output_of(other), ours, "others stay");
    assert_eq!(input.stats().error, None);
}

#[test]
fn test_ends_when_there_is_nowhere_else_to_play() {
    let server = FakeServer::start();
    let input = open_at(&server.path, RATE, 10).unwrap();
    {
        let mut world = server.world();
        let ours = world.output("audio_ninja").unwrap();
        world.outputs.retain(|o| o.index == ours);
        world.add_stream(std::process::id(), ours);
    }
    eventually("no error", || input.stats().error.is_some());
    let error = input.stats().error.unwrap();
    assert!(error.contains("choose another output"), "{error}");
}

#[test]
fn test_monitors_of_other_outputs() {
    let server = FakeServer::start();
    let _ours = open_at(&server.path, RATE, 10).unwrap();
    let found = monitor_sources(&mut server.connect()).unwrap();
    let names: Vec<_> = found.into_iter().map(|(label, ..)| label).collect();
    assert_eq!(names, ["Monitor of speakers"], "not ours, no microphone");

    for device in ["Monitor of speakers", "speakers.monitor"] {
        let mut input = open_monitor_at(&server.path, device, RATE, 10)
            .expect("a monitor")
            .unwrap();
        assert_eq!(input.name(), "Monitor of speakers");
        server.world().play(SPEAKERS, &[0.5; 4096]);
        assert_eq!(heard(&mut input), [0.5, 0.5]);
    }
    assert!(open_monitor_at(&server.path, "microphone", RATE, 10).is_none());
}

/// Two sound cards of one kind have one name. The second is told apart.
#[test]
fn test_monitors_with_the_same_name() {
    let server = FakeServer::start();
    let second = server.world().add_output("second", pa::SinkFlags::empty());
    server.world().label = Some("Twin");
    let found = monitors_at(&server.path).unwrap();
    let names: Vec<_> = found.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(names, ["Monitor of Twin", "Monitor of Twin #2"]);

    for device in &found {
        let playing = if device.name.ends_with("#2") {
            second
        } else {
            SPEAKERS
        };
        for choice in [&device.id, &device.name] {
            let mut input = open_monitor_at(&server.path, choice, RATE, 10)
                .expect("a monitor")
                .unwrap();
            assert_eq!(input.name(), device.name);
            server.world().play(playing, &[0.5; 4096]);
            assert_eq!(heard(&mut input), [0.5, 0.5], "{choice}");
        }
    }
}

/// What we play can't be taken off speakers the user chose: refused at the
/// start, and an error later.
#[test]
fn test_a_monitor_never_hears_us() {
    let server = FakeServer::start();
    let me = std::process::id();
    let input = open_monitor_at(&server.path, "speakers.monitor", RATE, 10).unwrap();
    let input = input.unwrap();
    let mine = server.world().add_stream(me, SPEAKERS);
    eventually("no error", || input.stats().error.is_some());
    assert_eq!(server.world().output_of(mine), SPEAKERS);
    assert!(open_monitor_at(&server.path, "speakers.monitor", RATE, 10)
        .unwrap()
        .is_err());
}

fn leave_output(server: &FakeServer, owner: &str) {
    let mut world = server.world();
    let index = world.add_output("audio_ninja", pa::SinkFlags::empty());
    world.modules.push(pa::ModuleInfo {
        index,
        name: c_string("module-null-sink"),
        argument: Some(c_string(&format!(
            "sink_name=audio_ninja sink_properties='{OWNER}=\"{owner}\" x=\"y\"'"
        ))),
        ..Default::default()
    });
}

#[test]
fn test_removes_what_a_killed_daemon_left() {
    let server = FakeServer::start();
    // A number no process has, and ours with the name of another program.
    leave_output(&server, "4194999:audio-ninja-dae");
    leave_output(&server, &format!("{}:gone", std::process::id()));
    remove_stale(&mut server.connect()).unwrap();
    assert_eq!(server.world().modules.len(), 0);

    leave_output(&server, "4194999:audio-ninja-dae");
    let _input = open_at(&server.path, RATE, 10).unwrap();
    let modules = our_modules(&mut server.connect()).unwrap();
    assert_eq!(modules.len(), 1);
    assert!(is_mine(&modules[0].1), "{modules:?}");
}

#[test]
fn test_leaves_another_daemon_its_output() {
    let server = FakeServer::start();
    leave_output(&server, &owner(1).expect("the first process"));
    remove_stale(&mut server.connect()).unwrap();
    assert_eq!(server.world().modules.len(), 1);
    let Err(refused) = open_at(&server.path, RATE, 10) else {
        panic!("it was opened");
    };
    assert!(matches!(refused, InputError::DeviceBusy(_)), "{refused}");
}

#[test]
fn test_says_when_the_server_goes() {
    let server = FakeServer::start();
    let input = open_at(&server.path, RATE, 10).unwrap();
    for (socket, _) in &server.world().recording {
        socket.shutdown(Shutdown::Both).unwrap();
    }
    eventually("no error", || input.stats().error.is_some());
}

/// `cargo test -p audio-ninja --features audio-backends real_server --
/// --ignored`, on a desktop. Plays nothing.
#[test]
#[ignore = "needs PipeWire or PulseAudio"]
fn test_real_server() {
    let input = open(RATE, 30).unwrap();
    let mut server = Server::connect(&server_path().unwrap()).unwrap();
    assert!(has_our_output(&mut server).unwrap());
    let outputs = server.outputs().unwrap();
    let ours = outputs.iter().find(|o| text(&o.name) == OUTPUT).unwrap();
    assert_eq!(text(ours.description.as_ref().unwrap()), OUTPUT_LABEL);
    assert_eq!(input.stats().error, None);
    drop(input);
    assert!(!has_our_output(&mut server).unwrap());
}

#[test]
fn test_channels_of_the_default_output() {
    let server = FakeServer::start();
    let name = server.world().outputs[0].name.clone();
    server.world().default = name;
    server.world().outputs[0].sample_spec.channels = 6;
    assert_eq!(channels_of_default(&mut server.connect()), Some(6));
    // Ours stands for no speakers.
    let ours = c_string(OUTPUT);
    server.world().add_output(OUTPUT, Default::default());
    server.world().default = ours;
    assert_eq!(channels_of_default(&mut server.connect()), None);
}

#[test]
fn test_which_bluetooth_device_we_play_on() {
    let server = FakeServer::start();
    let address = || address_we_play_on(&mut server.connect());
    assert_eq!(address(), None, "wired speakers");

    let bluetooth = |name: &str, props: &[(&CStr, &str)]| {
        let index = server.world().add_output(name, pa::SinkFlags::HARDWARE);
        let mut world = server.world();
        let output = world.outputs.iter_mut().find(|o| o.index == index);
        let output = output.unwrap();
        for (key, value) in props {
            let value = c_string(value).into_bytes_with_nul();
            output.props.set_bytes(*key, &value);
        }
        index
    };
    let pipewire = bluetooth("patio", &[(c"api.bluez5.address", "AA:00:00:00:00:01")]);
    let pulse = [
        (c"device.api", "bluez"),
        (c"device.string", "AA:00:00:00:00:02"),
    ];
    let pulse = bluetooth("den", &pulse);
    bluetooth(
        "card",
        &[(c"device.api", "alsa"), (c"device.string", "front:0")],
    );

    // The default output, while we play nothing.
    for (default, expected) in [
        ("patio", Some("AA:00:00:00:00:01")),
        ("den", Some("AA:00:00:00:00:02")),
        ("card", None),
    ] {
        server.world().default = c_string(default);
        assert_eq!(address().as_deref(), expected, "{default}");
    }
    // Where our sound is, if somebody has moved it. Others' don't count.
    server.world().add_stream(1, pulse);
    server.world().add_stream(std::process::id(), pipewire);
    assert_eq!(address().as_deref(), Some("AA:00:00:00:00:01"));
    // In two places, a device of ours could be either.
    server.world().add_stream(std::process::id(), pulse);
    assert_eq!(address(), None);
}
