// SPDX-License-Identifier: Apache-2.0

//! The speaker: four threads that hand each other as little as they can.
//!
//! - *play* fills the output's buffers. It is never kept waiting longer than it takes to copy a packet.
//! - *clock* asks the daemon for the time, and notes the answer's as soon as it is there.
//! - *receive* finds the daemon, says hello, and puts what it sends into the [`Playout`].
//! - The main thread looks after the Wi-Fi, and says now and then how it goes.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use anyhow::Result;
use audio_ninja_board_speaker::decoder::Decoder;
use audio_ninja_board_speaker::playout::Playout;
use audio_ninja_board_speaker::session::{Event, Session};
use audio_ninja_board_speaker::settings::Settings;
use audio_ninja_board_speaker::sync::{Line, Sync};
use audio_ninja_board_speaker::{discovery, Frame};
use esp_idf_svc::hal::cpu::Core;
use esp_idf_svc::hal::task::thread::ThreadSpawnConfiguration;
use esp_idf_svc::sys;
use log::{info, warn};

use crate::net::Net;
use crate::now_ns;
use crate::opus::Opus;
use crate::output::{Output, LATENCY_MS};

/// What the daemon sends (`audio_ninja::sink::rtp`).
const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];
/// A daemon that is silent for this long is looked for again.
const GONE: Duration = Duration::from_secs(10);
const SECOND: i64 = 1_000_000_000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct Shared {
    line: Mutex<Option<Line>>,
    /// Where the daemon's clock is asked for the time.
    timesync: Mutex<Option<SocketAddr>>,
    /// Buffers that were filled too late.
    late_buffers: AtomicU32,
    /// The longest it took to take in a packet, in µs, and the time for all of them together.
    slowest_packet: AtomicU32,
    busy_us: AtomicU32,
    round_trip_us: AtomicU32,
    /// The least that was ever free of the stacks of *play*, *clock* and *receive*, in bytes.
    stacks: [AtomicU32; 3],
}

impl Shared {
    fn note_stack(&self, thread: usize) {
        // SAFETY: looks at the stack of the thread that calls.
        let free = unsafe { sys::uxTaskGetStackHighWaterMark(core::ptr::null_mut()) };
        self.stacks[thread].store(free, Ordering::Relaxed);
    }
}

pub struct Speaker {
    id: String,
    settings: Settings,
    playout: Arc<Mutex<Playout>>,
    output: Output,
}

fn thread(
    name: &'static core::ffi::CStr,
    priority: u8,
    core: Core,
    stack_size: usize,
    run: impl FnOnce() + Send + 'static,
) -> Result<()> {
    ThreadSpawnConfiguration {
        name: Some(name),
        priority,
        pin_to_core: Some(core),
        stack_size,
        ..Default::default()
    }
    .set()?;
    std::thread::Builder::new()
        .stack_size(stack_size)
        .spawn(run)?;
    ThreadSpawnConfiguration::default().set()?;
    Ok(())
}

impl Speaker {
    /// Takes the memory it needs, and starts the output, which is silent.
    pub fn new(id: &str, settings: &Settings) -> Result<Self> {
        let rate = 48_000;
        Ok(Self {
            id: id.into(),
            settings: settings.clone(),
            playout: Arc::new(Mutex::new(Playout::new(rate))),
            output: Output::open(&settings.pins, rate)?,
        })
    }

    /// Plays until the board is switched off.
    pub fn run(self, mut net: Net) -> Result<()> {
        let Self {
            id,
            settings,
            playout,
            output,
        } = self;
        let shared = Arc::new(Shared::default());
        // Wi-Fi and the network run on the first core, above all of these.
        {
            let (playout, shared) = (playout.clone(), shared.clone());
            thread(c"play", 20, Core::Core1, 6_144, move || {
                play(output, &playout, &shared)
            })?;
        }
        {
            let shared = shared.clone();
            thread(c"clock", 17, Core::Core0, 10_240, move || {
                keep_time(&shared)
            })?;
        }
        {
            let (playout, shared) = (playout.clone(), shared.clone());
            thread(c"receive", 15, Core::Core1, 18_432, move || {
                let mut decoder = Decoder::<Opus>::default();
                loop {
                    let daemon = find(&settings);
                    follow(daemon, &id, &settings, &mut decoder, &playout, &shared);
                    warn!("{daemon} is silent: looking for Audio Ninja again");
                }
            })?;
        }
        loop {
            for _ in 0..5 {
                std::thread::sleep(Duration::from_secs(2));
                net.keep();
            }
            report(&playout, &shared);
        }
    }
}

fn play(mut output: Output, playout: &Mutex<Playout>, shared: &Shared) {
    let mut rate = lock(playout).rate();
    loop {
        let wanted = lock(playout).rate();
        if wanted != rate {
            match output.set_rate(wanted) {
                Ok(()) => info!("the output runs at {wanted} Hz"),
                Err(e) => warn!("the output can't run at {wanted} Hz: {e:#}"),
            }
            rate = wanted;
        }
        let in_time = output.next(|out: &mut [Frame], heard| {
            let line = *lock(&shared.line);
            lock(playout).fill(out, line.map(|l| l.to_daemon(heard)));
        });
        if !in_time {
            shared.late_buffers.fetch_add(1, Ordering::Relaxed);
        }
        shared.note_stack(0);
    }
}

fn keep_time(shared: &Shared) {
    let mut sync = Sync::default();
    let mut asked: Option<(SocketAddr, UdpSocket)> = None;
    let mut buf = [0; 64];
    loop {
        let server = *lock(&shared.timesync);
        if asked.as_ref().map(|a| a.0) != server {
            asked = server.and_then(|s| Some((s, connect(s).ok()?)));
        }
        let Some((_, socket)) = &asked else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        shared.note_stack(1);
        if let Some(question) = sync.ask(now_ns()) {
            let _ = socket.send(&question);
        }
        // Not zero, which would be for ever.
        let wait = Duration::from_nanos(sync.wait(now_ns()) as u64).max(Duration::from_millis(2));
        let _ = socket.set_read_timeout(Some(wait));
        match socket.recv(&mut buf) {
            Ok(n) => {
                let now = now_ns();
                if sync.answer(&buf[..n], now) {
                    *lock(&shared.line) = sync.line(now);
                    let trip = sync.round_trip().unwrap_or(0) / 1_000;
                    shared.round_trip_us.store(trip as u32, Ordering::Relaxed);
                }
            }
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut => {}
            // While the network is away this fails at once.
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

fn connect(to: SocketAddr) -> std::io::Result<UdpSocket> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // Only the daemon's datagrams are accepted.
    socket.connect(to)?;
    Ok(socket)
}

/// The daemon: the one in the settings, or the first that answers.
fn find(settings: &Settings) -> SocketAddr {
    loop {
        let found = match settings.server() {
            Some((host, port)) => (host, port)
                .to_socket_addrs()
                .ok()
                .and_then(|mut a| a.find(SocketAddr::is_ipv4)),
            None => discover().unwrap_or_default(),
        };
        if let Some(daemon) = found {
            return daemon;
        }
        info!("no Audio Ninja found yet (its daemon needs --speaker-port and --timesync-port); still looking");
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn discover() -> std::io::Result<Option<SocketAddr>> {
    let group = Ipv4Addr::from(discovery::GROUP);
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, discovery::PORT))?;
    socket.join_multicast_v4(&group, &Ipv4Addr::UNSPECIFIED)?;
    socket.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut buf = [0; 1_500];
    for _ in 0..3 {
        socket.send_to(&discovery::question(), (group, discovery::PORT))?;
        let end = now_ns() + SECOND;
        while now_ns() < end {
            let Ok((n, from)) = socket.recv_from(&mut buf) else {
                continue;
            };
            if let Some(found) = discovery::answer(&buf[..n]) {
                let daemon = SocketAddr::new(from.ip(), found.port);
                info!("found {} at {daemon}", found.name);
                return Ok(Some(daemon));
            }
        }
    }
    Ok(None)
}

/// Play what `daemon` sends, until it is silent for [`GONE`].
fn follow(
    daemon: SocketAddr,
    id: &str,
    settings: &Settings,
    decoder: &mut Decoder<Opus>,
    playout: &Mutex<Playout>,
    shared: &Shared,
) {
    let Ok(socket) = connect(daemon) else {
        return std::thread::sleep(Duration::from_secs(1));
    };
    let _ = socket.set_read_timeout(Some(Duration::from_millis(100)));
    let name = if settings.name.is_empty() {
        id
    } else {
        &settings.name
    };
    let mut session = Session::new(id, name, settings.mode(), LATENCY_MS);
    let mut buf = vec![0; 2_048];
    let mut heard = now_ns();
    while now_ns() - heard < GONE.as_nanos() as i64 {
        if let Some(hello) = session.hello(now_ns()) {
            shared.note_stack(2);
            let _ = socket.send(hello);
        }
        let n = match socket.recv(&mut buf) {
            Ok(n) => n,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue
            }
            Err(_) => {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        };
        let now = now_ns();
        match session.receive(&buf[..n], now) {
            Some(Event::Connected) => {
                info!("connected to {daemon}, which lists this speaker as rtp:{id}")
            }
            Some(Event::Media(p)) if RATES.contains(&p.sample_rate) => {
                {
                    let mut playout = lock(playout);
                    if playout.rate() != p.sample_rate {
                        playout.set_rate(p.sample_rate);
                    }
                }
                decoder.decode(&p, |p, channels, samples| {
                    lock(playout).push(p, channels, samples)
                });
                let took = ((now_ns() - now) / 1_000) as u32;
                shared.slowest_packet.fetch_max(took, Ordering::Relaxed);
                shared.busy_us.fetch_add(took, Ordering::Relaxed);
            }
            _ => {}
        }
        if session.connected(now) {
            heard = now;
            if let Some(port) = session.timesync_port() {
                *lock(&shared.timesync) = Some(SocketAddr::new(daemon.ip(), port));
            }
        }
    }
}

/// The same words as `audio-ninja-speaker` uses, and what only a board has to watch.
fn report(playout: &Mutex<Playout>, shared: &Shared) {
    let s = lock(playout).stats();
    let clock = match *lock(&shared.line) {
        Some(_) => {
            let trip = f64::from(shared.round_trip_us.load(Ordering::Relaxed)) / 1_000.0;
            format!("clock in step (round trip {trip:.1} ms)")
        }
        None => "clock not in step yet".into(),
    };
    let playing = match s.error_ns.filter(|_| s.playing) {
        Some(e) => format!("playing, timing {:+.2} ms, peak {}", e as f64 / 1e6, s.peak),
        None => "idle".into(),
    };
    // SAFETY: both only look.
    let (free, least) = unsafe {
        (
            sys::esp_get_free_heap_size(),
            sys::esp_get_minimum_free_heap_size(),
        )
    };
    info!(
        "{clock}; {playing}; {} packets, {} late, {} frames lost, {} corrections, {} frames slipped, \
         {} buffers late; packets took {} ms of 10 s, the slowest {} us; {free} bytes of memory free, {least} at least, \
         and {:?} of the stacks",
        s.packets,
        s.late_packets,
        s.lost_frames,
        s.corrections,
        s.slipped_frames,
        shared.late_buffers.load(Ordering::Relaxed),
        shared.busy_us.swap(0, Ordering::Relaxed) / 1_000,
        shared.slowest_packet.swap(0, Ordering::Relaxed),
        shared.stacks,
    );
}
