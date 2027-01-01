// SPDX-License-Identifier: Apache-2.0

//! The phone as a speaker: the same [`Speaker`] as `audio-ninja-speaker`, started and stopped from
//! Kotlin (`PhoneSpeaker.kt`). There is at most one. Nothing here waits, because Android calls it
//! on the thread that draws.

use std::net::SocketAddr;
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::runtime::Runtime;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio::task::JoinHandle;

use audio_ninja::battery::Charge;
use audio_ninja::listener::ListenerRequest;
use audio_ninja::sink::{self, OutputSettings};
use audio_ninja::speaker::{Speaker, SpeakerConfig, SpeakerStatus};
use audio_ninja::speaker_proto::valid_id;

/// How often the status is read.
const LOOK: Duration = Duration::from_millis(200);
/// After this long without the daemon the speaker starts again: the phone may have another address
/// in the network by now, or the daemon may.
const LOST: Duration = Duration::from_secs(10);
/// Between two tries to find the daemon's address.
const RETRY: Duration = Duration::from_secs(2);

/// How long the speaker may take to end.
const GOODBYE: Duration = Duration::from_secs(1);

/// What to play and for whom, as `PhoneSpeaker.kt` writes it.
#[derive(Clone, Debug, Deserialize)]
struct Wish {
    /// The daemon's address as the app has it: `http://192.168.1.20:8080`.
    address: String,
    /// The daemon's speaker port.
    port: u16,
    id: String,
    name: String,
    /// `binaural`, `stereo_zone` or `channel:<speaker>`.
    mode: String,
    #[serde(default)]
    bluetooth: bool,
    /// How slow the output is, if someone has set that.
    #[serde(default)]
    latency_ms: Option<u32>,
    /// Where to play; Android's own choice if `None`. For tests.
    #[serde(default)]
    output: Option<String>,
}

/// What the app shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Status {
    pub state: State,
    pub muted: bool,
    /// From being handed audio until it is heard.
    pub latency_ms: Option<u16>,
    /// Heard minus due.
    pub sync_error_ms: Option<f64>,
    pub packets: u64,
    pub late_packets: u64,
    pub lost_frames: u64,
    pub underruns: u64,
    /// Times the output went away and was opened again.
    pub reopened: u32,
    /// The loudest sample played lately, 0 to 1.
    pub peak: f32,
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Off,
    /// The daemon doesn't answer, or not yet.
    Connecting,
    /// The daemon is there and plays nothing.
    Waiting,
    Playing,
}

impl Status {
    fn new(s: SpeakerStatus) -> Self {
        let p = s.playout;
        Self {
            state: match (s.connected, p.playing) {
                (false, _) => State::Connecting,
                (true, false) => State::Waiting,
                (true, true) => State::Playing,
            },
            muted: s.muted,
            latency_ms: s.latency_ms,
            sync_error_ms: p.sync_error_ms.filter(|_| p.playing),
            packets: p.packets,
            late_packets: p.late_packets,
            lost_frames: p.lost_frames,
            underruns: p.underruns,
            reopened: s.reopened,
            peak: p.peak,
            error: s.error,
        }
    }
}

enum Order {
    Mute(bool),
    /// The output is another one now, or is set up differently.
    Reopen,
    /// There is news in [`BATTERY`].
    Battery,
    Stop,
}

/// The speaker that runs, or the last one, which may still be saying goodbye.
#[derive(Default)]
struct Current {
    orders: Option<UnboundedSender<Order>>,
    task: Option<JoinHandle<()>>,
    output: String,
}

static CURRENT: Mutex<Current> = Mutex::new(Current {
    orders: None,
    task: None,
    output: String::new(),
});
static STATUS: Mutex<Option<Status>> = Mutex::new(None);
/// The phone's, as last heard from Android.
static BATTERY: Mutex<Option<Charge>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("audio-ninja-speaker")
            .enable_all()
            .build()
            .expect("start the speaker's threads")
    })
}

/// Play as `wish` (JSON) says, in place of what was played before.
pub fn start(wish: &str) -> Result<(), String> {
    let wish: Wish = serde_json::from_str(wish).map_err(|e| e.to_string())?;
    let request = ListenerRequest::new(wish.mode.parse()?);
    if !valid_id(&wish.id) {
        return Err(format!("{:?} is no speaker id", wish.id));
    }
    let output = wish.output.clone().or_else(sink::default_sink_id);
    let output = output.ok_or("this phone has no audio output")?;
    set_up(&output, wish.bluetooth, wish.latency_ms)?;

    stop();
    let mut current = lock(&CURRENT);
    let before = current.task.take();
    let (orders, inbox) = unbounded_channel();
    current.orders = Some(orders);
    current.output = output.clone();
    *lock(&STATUS) = Some(Status {
        state: State::Connecting,
        ..Default::default()
    });
    current.task = Some(runtime().spawn(async move {
        // Its goodbye has the same id, and must not come after our hello.
        if let Some(task) = before {
            let _ = task.await;
        }
        run(wish, request, output, inbox).await;
    }));
    Ok(())
}

pub fn stop() {
    if let Some(orders) = lock(&CURRENT).orders.take() {
        let _ = orders.send(Order::Stop);
    }
    *lock(&STATUS) = None;
}

/// The same, and not before it has ended, but for a moment at most.
pub fn stop_and_wait() {
    stop();
    let task = lock(&CURRENT).task.take();
    if let Some(task) = task {
        let _ = runtime().block_on(async { tokio::time::timeout(GOODBYE, task).await });
    }
}

/// Silent, but still there and in time: during a phone call.
pub fn set_muted(muted: bool) {
    order(Order::Mute(muted));
}

/// Android plays somewhere else now, such as on headphones that were just plugged in.
pub fn output_changed(bluetooth: bool, latency_ms: Option<u32>) {
    let output = lock(&CURRENT).output.clone();
    match set_up(&output, bluetooth, latency_ms) {
        Ok(()) => order(Order::Reopen),
        Err(why) => tracing::warn!("{why}"),
    }
}

/// How full the phone is, for the daemon. `percent` is -1 if it has no battery.
pub fn battery(percent: i32, charging: bool) {
    *lock(&BATTERY) = Charge::new(percent, Some(charging));
    order(Order::Battery);
}

/// [`Status`] as JSON.
pub fn status() -> String {
    let status = lock(&STATUS).clone().unwrap_or_default();
    serde_json::to_string(&status).unwrap_or_default()
}

fn order(order: Order) {
    if let Some(orders) = &lock(&CURRENT).orders {
        let _ = orders.send(order);
    }
}

fn set_up(output: &str, bluetooth: bool, latency_ms: Option<u32>) -> Result<(), String> {
    let settings = OutputSettings {
        bluetooth: Some(bluetooth),
        // Someone set that for Bluetooth. A cable needs none of it.
        latency_ms: latency_ms.filter(|_| bluetooth),
        ..Default::default()
    };
    sink::set_output_settings(output, settings)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

async fn run(
    wish: Wish,
    request: ListenerRequest,
    output: String,
    mut inbox: UnboundedReceiver<Order>,
) {
    let mut muted = false;
    loop {
        let speaker = match connect(&wish, &request, &output).await {
            Ok(speaker) => speaker,
            Err(why) => {
                publish(&inbox, |s| s.error = Some(why));
                match tokio::time::timeout(RETRY, inbox.recv()).await {
                    Ok(None | Some(Order::Stop)) => return,
                    Ok(Some(Order::Mute(on))) => muted = on,
                    Ok(Some(Order::Reopen | Order::Battery)) | Err(_) => {}
                }
                continue;
            }
        };
        speaker.set_muted(muted);
        speaker.set_battery(*lock(&BATTERY));
        let mut answered = Instant::now();
        let mut look = tokio::time::interval(LOOK);
        loop {
            tokio::select! {
                order = inbox.recv() => match order {
                    Some(Order::Mute(on)) => {
                        muted = on;
                        speaker.set_muted(on);
                    }
                    Some(Order::Reopen) => speaker.reopen(),
                    Some(Order::Battery) => speaker.set_battery(*lock(&BATTERY)),
                    None | Some(Order::Stop) => {
                        speaker.stop().await;
                        return;
                    }
                },
                _ = look.tick() => {
                    let status = speaker.status();
                    if status.connected {
                        answered = Instant::now();
                    }
                    publish(&inbox, |s| *s = Status::new(status));
                    if answered.elapsed() > LOST {
                        break;
                    }
                }
            }
        }
        speaker.stop().await;
    }
}

/// Changes the status, unless the speaker has been told to stop, or there is another one.
fn publish(inbox: &UnboundedReceiver<Order>, change: impl FnOnce(&mut Status)) {
    let current = lock(&CURRENT);
    let ours = current.orders.is_some() && !inbox.is_closed();
    if let (true, Some(status)) = (ours, lock(&STATUS).as_mut()) {
        change(status);
    }
}

async fn connect(wish: &Wish, request: &ListenerRequest, output: &str) -> Result<Speaker, String> {
    let config = SpeakerConfig {
        server: resolve(&wish.address, wish.port).await?,
        id: wish.id.clone(),
        name: wish.name.clone(),
        output: Some(output.to_string()),
        request: Some(request.clone()),
    };
    Speaker::start(config).await.map_err(|e| e.to_string())
}

/// The daemon's speaker port, at the address its API has.
async fn resolve(address: &str, port: u16) -> Result<SocketAddr, String> {
    let host = host_of(address).ok_or_else(|| format!("{address:?} is no address"))?;
    let found = tokio::net::lookup_host((host, port)).await;
    let mut found: Vec<_> = found.map_err(|e| format!("{host}: {e}"))?.collect();
    // The daemon listens on IPv4 unless it is told otherwise.
    found.sort_by_key(|a| !a.is_ipv4());
    let first = found.first().copied();
    first.ok_or_else(|| format!("{host} has no address"))
}

/// `192.168.1.20` of `http://192.168.1.20:8080`.
fn host_of(address: &str) -> Option<&str> {
    let (_, rest) = address.split_once("://")?;
    let place = rest.split(['/', '?', '#']).next()?;
    let host = match place.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => place.split(':').next()?,
    };
    (!host.is_empty()).then_some(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    use audio_ninja::clock::{Clock, MonotonicClock};
    use audio_ninja::sink::rtp::RtpServer;
    use audio_ninja::sink::SpeakerSink;

    fn now() -> serde_json::Value {
        serde_json::from_str(&status()).unwrap()
    }

    fn until(what: &str, done: impl Fn(&serde_json::Value) -> bool) {
        for _ in 0..500 {
            if done(&now()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{what}: {}", status());
    }

    fn wish(port: u16, mode: &str) -> String {
        serde_json::json!({
            "address": "http://127.0.0.1:8080",
            "port": port,
            "id": "phone-1",
            "name": "Phone",
            "mode": mode,
            "output": "null:3",
        })
        .to_string()
    }

    /// One test, because there is one speaker: what a person does with it, on a daemon that plays
    /// to it as the engine does.
    #[test]
    fn test_the_phone_plays_in_time() {
        assert_eq!(now()["state"], "off");

        // Nobody there: it keeps trying, and stops when told to.
        start(&wish(9, "binaural")).unwrap();
        assert_eq!(now()["state"], "connecting");
        stop();
        assert_eq!(now()["state"], "off");

        let rt = Runtime::new().unwrap();
        let clock = Arc::new(MonotonicClock::new());
        let server = rt.block_on(async {
            let ts = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let ts_port = ts.local_addr().unwrap().port();
            tokio::spawn(audio_ninja::timesync::serve(ts, clock.clone()));
            RtpServer::bind("127.0.0.1:0".parse().unwrap(), clock.clone(), ts_port).unwrap()
        });
        rt.spawn(server.clone().serve());
        let port = server.local_addr().unwrap().port();
        start(&wish(port, "binaural")).unwrap();
        until("the daemon answers", |s| s["state"] == "waiting");
        let listener = server.listeners().remove(0);
        assert_eq!((&*listener.id, &*listener.name), ("phone-1", "Phone"));

        let alive = Arc::new(AtomicBool::new(true));
        let engine = {
            let mut sink = server.open_listener("phone-1", listener.request, 48_000);
            let (clock, alive) = (clock.clone(), alive.clone());
            std::thread::spawn(move || {
                sink.shared().running.store(true, Ordering::Release);
                let mut pts = clock.now_ns() + sink.lead_ns();
                while alive.load(Ordering::Acquire) {
                    while clock.now_ns() < pts - sink.lead_ns() {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    sink.write_timed(pts, &[0.25; 960]);
                    pts += 10_000_000;
                }
            })
        };
        let in_time = |s: &serde_json::Value| {
            s["state"] == "playing" && s["sync_error_ms"].as_f64().is_some_and(|e| e.abs() < 5.0)
        };
        until("it plays in time", |s| {
            in_time(s) && s["peak"].as_f64() > Some(0.2)
        });

        // The daemon hears of the battery, and of every change.
        let charge = || {
            let (id, battery) = server.batteries().pop()?;
            assert_eq!(id, "rtp:phone-1");
            Some((battery.percent, battery.charging))
        };
        assert_eq!(charge(), None, "Android has not said it yet");
        for (percent, charging) in [(19, false), (20, true)] {
            battery(percent, charging);
            until("the battery", |_| {
                charge() == Some((percent as u8, Some(charging)))
            });
        }

        // A call comes in, and ends.
        set_muted(true);
        until("it is silent", |s| s["muted"] == true && s["peak"] == 0.0);
        set_muted(false);
        until("it is heard", |s| s["peak"].as_f64() > Some(0.2));

        // Bluetooth headphones, and then ones that someone has measured.
        output_changed(true, None);
        until("it plays earlier", |s| s["latency_ms"] == 200 && in_time(s));
        output_changed(true, Some(260));
        until("it plays even earlier", |s| {
            s["latency_ms"] == 260 && in_time(s)
        });
        // Back to a cable, which needs nothing of it.
        output_changed(false, Some(260));
        until("it plays as before", |s| s["latency_ms"] == 0 && in_time(s));

        // Another role takes the place of the first, and is let in.
        start(&wish(port, "channel:FL")).unwrap();
        until("the other role", |s| s["state"] == "waiting");
        std::thread::sleep(Duration::from_millis(1200));
        let all = server.listeners();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].request.mode.to_string(), "channel:FL");
        assert_eq!(charge(), Some((20, Some(true))), "it knows the battery");
        // A box without one.
        battery(-1, true);
        until("no battery", |_| charge().is_none());

        stop_and_wait();
        for _ in 0..200 {
            if server.listeners().is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(server.listeners().is_empty(), "it has said goodbye");
        assert_eq!(now()["state"], "off");
        alive.store(false, Ordering::Release);
        engine.join().unwrap();
    }

    #[test]
    fn test_what_cannot_be_played_is_refused() {
        let why = |json: &str| start(json).unwrap_err();
        assert!(why("{}").contains("address"));
        assert!(why(&wish(1, "loud")).contains("binaural"));
        assert!(why(&wish(1, "binaural").replace("phone-1", "my phone")).contains("my phone"));
        let slow = "\"port\":1,\"bluetooth\":true,\"latency_ms\":900";
        let slow = wish(1, "binaural").replace("\"port\":1", slow);
        assert!(why(&slow).contains("350"), "{slow}");
    }

    #[test]
    fn test_the_host_of_an_address() {
        for (address, host) in [
            ("http://192.168.1.20:8080", Some("192.168.1.20")),
            (
                "https://music.example.com/ninja/",
                Some("music.example.com"),
            ),
            ("http://[fd00::20]:8080", Some("fd00::20")),
            ("http://den", Some("den")),
            ("http://:8080", None),
            ("den", None),
        ] {
            assert_eq!(host_of(address), host, "{address}");
        }
    }
}
