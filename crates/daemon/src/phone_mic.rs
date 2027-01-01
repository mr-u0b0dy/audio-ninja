// SPDX-License-Identifier: Apache-2.0

//! The microphone of a phone, for a calibration: the Android app connects to
//! `GET /api/v1/calibration/microphone`, a WebSocket, and records when a run
//! asks for it. `input_device` of that run is the phone's id.
//!
//! The phone says who it is, in JSON:
//!
//! ```json
//! {"type": "hello", "id": "phone-1a2b3c4d", "name": "Pixel"}
//! ```
//!
//! The daemon answers `{"type": "ready"}`, and later `{"type": "record",
//! "run": 1, "sample_rate": 48000}` and `{"type": "stop", "run": 1}`. The
//! phone begins with what it knows about its microphone:
//!
//! ```json
//! {"type": "recording", "run": 1, "processed": false,
//!  "response": [[20, -12.5], [1000, 0], [20000, 3.1]]}
//! ```
//!
//! `response` is what the phone's maker says, in Hz and dB, or is empty.
//! `processed` is true if the phone doesn't promise to leave the sound as it
//! is. Then it sends what it records as binary messages (little-endian):
//!
//! | bytes | field |
//! |---|---|
//! | 0–3 | `run` |
//! | 4–11 | number of the first sample, from 0 |
//! | 12–19 | when that was recorded, by any steady clock of the phone, in ns; -1 if unknown |
//! | 20– | mono samples, `f32` |
//!
//! After `stop` it sends what is left, and then `{"type": "stopped", "run":
//! 1}`. `{"type": "failed", "run": 1, "why": "busy"}` ends a recording too.
//!
//! How late all this arrives doesn't matter. The samples are counted where
//! they are recorded, and the analysis only compares arrivals within one
//! recording: it takes the phone's clock to run at another rate, and not to
//! know when the recording began. What would spoil it is a hole in the
//! recording. The times are there to notice one.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use audio_ninja::input::{InputError, Recorder, MAX_RECORDING_SECONDS};
use audio_ninja::microphone::{Hearing, MicCurve};
use audio_ninja::speaker_proto::valid_id;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tracing::info;

use crate::calibrate::RecorderFactory;
use crate::AppState;

/// What a phone's id begins with, which no other input's name does.
const PREFIX: &str = "phone-";
const HEADER: usize = 20;
/// A fifth of a second at 96 kHz.
const MAX_MESSAGE: usize = 80 * 1024;
const MAX_NAME: usize = 60;
/// Points of a frequency response that are looked at.
const MAX_POINTS: usize = 2_000;
/// Phones connected at once. More are turned away.
const MAX_PHONES: usize = 8;
/// A phone that hasn't said who it is by then is let go.
const HELLO: Duration = Duration::from_secs(5);
/// From asking a phone to record until it does.
const BEGIN: Duration = Duration::from_secs(5);
/// Without anything from the phone for this long, it is gone. Wi-Fi can stop
/// for seconds, and nothing is lost by that.
const SILENCE: Duration = Duration::from_secs(12);
const PING: Duration = Duration::from_secs(3);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The phones that offer their microphone now.
#[derive(Default)]
pub struct PhoneMics {
    phones: Mutex<HashMap<String, Phone>>,
    sessions: AtomicU64,
    /// An emulated phone may hear nothing at all.
    may_be_deaf: AtomicBool,
}

#[derive(Clone)]
struct Phone {
    orders: UnboundedSender<Order>,
    /// Tells this connection from an older one of the same phone.
    session: u64,
}

enum Order {
    Record { rate: u32, take: Arc<Take> },
    Stop,
}

/// One recording, filled by the connection and read by the calibration.
struct Take {
    rate: u32,
    heard: Mutex<Heard>,
    changed: Condvar,
}

struct Heard {
    hearing: Hearing,
    samples: Vec<f32>,
    holes: Holes,
    last: Instant,
    end: Option<Result<(), String>>,
}

impl Take {
    fn new(rate: u32) -> Self {
        Self {
            rate,
            heard: Mutex::new(Heard {
                hearing: Hearing::Phone {
                    curve: None,
                    processed: true,
                },
                samples: Vec::new(),
                holes: Holes::new(rate),
                last: Instant::now(),
                end: None,
            }),
            changed: Condvar::new(),
        }
    }

    fn end(&self, how: Result<(), String>) {
        let mut heard = lock(&self.heard);
        if heard.end.is_none() {
            heard.end = Some(how);
        }
        self.changed.notify_all();
    }

    /// A message of samples, without `run`.
    fn push(&self, message: &[u8]) -> Result<(), String> {
        let broken = || "the phone sent something that is no sound".to_string();
        let field = |at: usize| {
            let bytes = message.get(at..at + 8).and_then(|b| b.try_into().ok());
            bytes.ok_or_else(broken)
        };
        let first = u64::from_le_bytes(field(0)?);
        let time_ns = i64::from_le_bytes(field(8)?);
        let (samples, rest) = message[HEADER - 4..].as_chunks::<4>();
        if !rest.is_empty() {
            return Err(broken());
        }
        let mut heard = lock(&self.heard);
        if heard.end.is_some() {
            return Ok(());
        }
        let lost = || {
            "the phone lost a part of the recording. Close other apps on it, and measure again"
                .to_string()
        };
        if first != heard.samples.len() as u64 {
            return Err(lost());
        }
        if heard.samples.len() + samples.len() > (MAX_RECORDING_SECONDS * self.rate) as usize {
            return Err("the phone's recording got too long".into());
        }
        if time_ns >= 0 && heard.holes.after(first, time_ns) {
            return Err(lost());
        }
        let samples = samples.iter().map(|b| f32::from_le_bytes(*b));
        heard
            .samples
            .extend(samples.map(|x| if x.is_finite() { x } else { 0.0 }));
        heard.last = Instant::now();
        self.changed.notify_all();
        Ok(())
    }
}

/// Finds a hole in a recording by the time of its parts: from then on, every
/// sample is later than its number says. Each single time can be a few
/// milliseconds off, and the phone's clock may run at a slightly different
/// rate, so this compares a second with the one before it.
struct Holes {
    rate: f64,
    /// How much later than its number says each part was recorded, in ms.
    late: VecDeque<(f64, f64)>,
}

/// Far more than clocks drift apart in a second. A sound system loses at
/// least a buffer at a time.
const HOLE_MS: f64 = 8.0;
const COMPARED_S: f64 = 1.0;

impl Holes {
    fn new(rate: u32) -> Self {
        Self {
            rate: rate as f64,
            late: VecDeque::new(),
        }
    }

    /// Whether there is one before or in the newest second, now that the part
    /// from sample `first` on is from `time_ns`.
    fn after(&mut self, first: u64, time_ns: i64) -> bool {
        let at = first as f64 / self.rate;
        self.late.push_back((at, time_ns as f64 / 1e6 - at * 1e3));
        while self
            .late
            .front()
            .is_some_and(|p| p.0 < at - 2.0 * COMPARED_S)
        {
            self.late.pop_front();
        }
        let median = |newer: bool| {
            let part = self
                .late
                .iter()
                .filter(|p| (p.0 > at - COMPARED_S) == newer);
            let mut part: Vec<f64> = part.map(|p| p.1).collect();
            part.sort_by(f64::total_cmp);
            // A few say too little.
            (part.len() >= 20).then(|| part[part.len() / 2])
        };
        match (median(false), median(true)) {
            (Some(before), Some(now)) => (now - before).abs() > HOLE_MS,
            _ => false,
        }
    }
}

/// A recording on a phone.
struct PhoneRecorder {
    may_be_deaf: bool,
    take: Arc<Take>,
    orders: UnboundedSender<Order>,
}

impl PhoneRecorder {
    /// Waits, for at most `patience` without anything new, until `done`.
    fn wait(&self, patience: Duration, done: impl Fn(&Heard) -> bool) -> Result<(), InputError> {
        let mut heard = lock(&self.take.heard);
        loop {
            if let Some(Err(why)) = &heard.end {
                return Err(InputError::Remote(why.clone()));
            }
            if done(&heard) {
                return Ok(());
            }
            let Some(left) = patience.checked_sub(heard.last.elapsed()) else {
                return Err(InputError::Remote(
                    "the phone has stopped sending what it hears".into(),
                ));
            };
            let woken = self.take.changed.wait_timeout(heard, left);
            heard = woken.unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

impl Recorder for PhoneRecorder {
    fn sample_rate(&self) -> u32 {
        self.take.rate
    }

    fn read_from(&self, from: usize) -> Result<Vec<f32>, InputError> {
        self.wait(SILENCE, |heard| heard.last.elapsed() < SILENCE)?;
        let heard = lock(&self.take.heard);
        // Every microphone has some noise of its own.
        let first = heard.samples.get(..self.take.rate as usize);
        if !self.may_be_deaf && first.is_some_and(|s| s.iter().all(|x| *x == 0.0)) {
            return Err(InputError::Remote(Why::Silenced.text(self.take.rate)));
        }
        Ok(heard.samples.get(from..).unwrap_or_default().to_vec())
    }

    fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError> {
        let _ = self.orders.send(Order::Stop);
        self.wait(SILENCE, |heard| heard.end.is_some())?;
        Ok(std::mem::take(&mut lock(&self.take.heard).samples))
    }

    fn hearing(&self) -> Hearing {
        lock(&self.take.heard).hearing.clone()
    }
}

impl Drop for PhoneRecorder {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Stop);
    }
}

impl PhoneMics {
    /// Whether an input is a phone, connected or not.
    pub fn is_phone(device: Option<&str>) -> bool {
        device.is_some_and(|d| d.starts_with(PREFIX))
    }

    /// The phones that could record now.
    pub fn ids(&self) -> Vec<String> {
        lock(&self.phones).keys().cloned().collect()
    }

    /// Records on the phone `id`, once its first sound is here. Blocks.
    pub fn open(&self, id: &str, rate: u32) -> Result<Box<dyn Recorder>, String> {
        let phone = lock(&self.phones).get(id).cloned().ok_or(
            "the phone that should listen isn't connected. Start the measurement in the app on \
             that phone",
        )?;
        let take = Arc::new(Take::new(rate));
        let recorder = PhoneRecorder {
            take: take.clone(),
            orders: phone.orders.clone(),
            may_be_deaf: self.may_be_deaf.load(Ordering::Relaxed),
        };
        let order = Order::Record { rate, take };
        phone.orders.send(order).map_err(|_| "the phone is gone")?;
        recorder
            .wait(BEGIN, |heard| !heard.samples.is_empty())
            .map_err(|e| e.to_string())?;
        Ok(Box::new(recorder))
    }

    fn join(&self, id: String, phone: Phone) -> bool {
        let mut phones = lock(&self.phones);
        if phones.len() >= MAX_PHONES && !phones.contains_key(&id) {
            return false;
        }
        phones.insert(id, phone);
        true
    }

    fn leave(&self, id: &str, session: u64) {
        let mut phones = lock(&self.phones);
        if phones.get(id).is_some_and(|p| p.session == session) {
            phones.remove(id);
        }
    }
}

/// Records on a phone if `input_device` is one, and with `other` if not.
pub fn or_phone(phones: Arc<PhoneMics>, other: RecorderFactory) -> RecorderFactory {
    Arc::new(move |device, rate, at| match device {
        Some(id) if PhoneMics::is_phone(device) => phones.open(id, rate),
        _ => other(device, rate, at),
    })
}

/// A phone that records, and what somebody else hears meanwhile: for the
/// tests of the app, whose emulated phone is in no room.
struct Rehearsal {
    phone: Box<dyn Recorder>,
    hears: Box<dyn Recorder>,
}

impl Recorder for Rehearsal {
    fn sample_rate(&self) -> u32 {
        self.phone.sample_rate()
    }

    fn read_from(&self, from: usize) -> Result<Vec<f32>, InputError> {
        self.phone.read_from(from)?;
        self.hears.read_from(from)
    }

    fn finish(self: Box<Self>) -> Result<Vec<f32>, InputError> {
        let heard = self.hears.finish()?;
        let recorded = self.phone.finish()?;
        info!(
            "the phone recorded {} samples of {}",
            recorded.len(),
            heard.len()
        );
        // An emulator is not always quick to begin and to end.
        if recorded.len() * 100 < heard.len() * 97 {
            return Err(InputError::Remote(format!(
                "the phone recorded {} samples of {}",
                recorded.len(),
                heard.len()
            )));
        }
        Ok(heard)
    }

    fn hearing(&self) -> Hearing {
        self.phone.hearing()
    }
}

/// [`or_phone`] with a microphone that isn't there: a phone has to record,
/// but `simulated` is what was heard.
pub fn rehearse(phones: Arc<PhoneMics>, simulated: RecorderFactory) -> RecorderFactory {
    phones.may_be_deaf.store(true, Ordering::Relaxed);
    Arc::new(move |device, rate, at| match device {
        Some(id) if PhoneMics::is_phone(device) => Ok(Box::new(Rehearsal {
            phone: phones.open(id, rate)?,
            hears: simulated(None, rate, at)?,
        })),
        _ => simulated(device, rate, at),
    })
}

// ===== WebSocket =====

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum FromPhone {
    Hello {
        id: String,
        name: String,
    },
    Recording {
        run: u32,
        processed: bool,
        #[serde(default)]
        response: Vec<(f64, f64)>,
    },
    Stopped {
        run: u32,
    },
    Failed {
        run: u32,
        why: Why,
    },
}

/// Why a phone can't go on recording.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Why {
    /// Another app has the microphone, or Android's switch for it is off.
    Silenced,
    /// It can't record at that rate.
    Rate,
    #[serde(other)]
    Other,
}

impl Why {
    fn text(&self, rate: u32) -> String {
        match self {
            Self::Silenced => "Android gives the phone's microphone to another app, or has it \
                               switched off"
                .into(),
            Self::Rate => format!(
                "the phone can't record at {rate} Hz, which is the rate that the outputs play at"
            ),
            Self::Other => "the phone's microphone has stopped working".into(),
        }
    }
}

/// GET /api/v1/calibration/microphone - A phone offers its microphone
pub async fn connect(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| serve(state.phones.clone(), socket))
}

async fn send(socket: &mut WebSocket, message: serde_json::Value) -> bool {
    let text = Message::Text(message.to_string().into());
    socket.send(text).await.is_ok()
}

async fn hello(socket: &mut WebSocket) -> Result<String, String> {
    let first = tokio::time::timeout(HELLO, socket.recv()).await;
    let Ok(Some(Ok(Message::Text(text)))) = first else {
        return Err("a phone has to say who it is first".into());
    };
    let message = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let FromPhone::Hello { id, name } = message else {
        return Err("a phone has to say who it is first".into());
    };
    if !id.starts_with(PREFIX) || !valid_id(&id) {
        return Err(format!("a phone's id begins with {PREFIX}"));
    }
    let name: String = name.chars().take(MAX_NAME).collect();
    info!("{name:?} offers its microphone as {id}");
    Ok(id)
}

async fn serve(phones: Arc<PhoneMics>, mut socket: WebSocket) {
    let id = match hello(&mut socket).await {
        Ok(who) => who,
        Err(why) => {
            send(&mut socket, json!({ "type": "error", "message": why })).await;
            return;
        }
    };
    let (orders, mut inbox) = unbounded_channel();
    let session = phones.sessions.fetch_add(1, Ordering::Relaxed);
    let phone = Phone { orders, session };
    if !phones.join(id.clone(), phone) {
        let why = "too many phones are connected";
        send(&mut socket, json!({ "type": "error", "message": why })).await;
        return;
    }

    /// Counts the recordings, so that a late message of one isn't taken for
    /// the next.
    static RUNS: AtomicU32 = AtomicU32::new(1);
    let mut now: Option<(u32, Arc<Take>)> = None;
    let mut ping = tokio::time::interval(PING);
    let mut last = Instant::now();
    let mut there = send(&mut socket, json!({ "type": "ready" })).await;
    while there {
        tokio::select! {
            order = inbox.recv() => match order {
                Some(Order::Record { rate, take }) => {
                    let run = RUNS.fetch_add(1, Ordering::Relaxed);
                    if let Some((_, before)) = now.replace((run, take)) {
                        before.end(Err("another measurement began".into()));
                    }
                    let record = json!({ "type": "record", "run": run, "sample_rate": rate });
                    there = send(&mut socket, record).await;
                }
                Some(Order::Stop) => if let Some((run, _)) = &now {
                    there = send(&mut socket, json!({ "type": "stop", "run": run })).await;
                }
                // Another connection of this phone took its place.
                None => break,
            },
            _ = ping.tick() => {
                there = last.elapsed() < SILENCE
                    && socket.send(Message::Ping(Default::default())).await.is_ok();
            }
            message = socket.recv() => {
                last = Instant::now();
                there = match message {
                    Some(Ok(Message::Binary(data))) => {
                        sound(&mut now, &data);
                        true
                    }
                    Some(Ok(Message::Text(text))) => {
                        said(&mut now, &text);
                        true
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => false,
                    Some(Ok(_)) => true,
                };
            }
        }
    }
    phones.leave(&id, session);
    if let Some((_, take)) = now {
        take.end(Err(
            "the phone has stopped listening. Keep the app open on it, in the same Wi-Fi, until \
             all is measured"
                .into(),
        ));
    }
}

fn sound(now: &mut Option<(u32, Arc<Take>)>, data: &[u8]) {
    let run = data.first_chunk().map(|b| u32::from_le_bytes(*b));
    let Some((_, take)) = now.as_ref().filter(|(of, _)| Some(*of) == run) else {
        return;
    };
    if let Err(why) = take.push(&data[4..]) {
        take.end(Err(why));
    }
}

fn said(now: &mut Option<(u32, Arc<Take>)>, text: &str) {
    let (of, how) = match serde_json::from_str(text) {
        Ok(FromPhone::Stopped { run }) => (run, None),
        Ok(FromPhone::Failed { run, why }) => (run, Some(why)),
        Ok(FromPhone::Recording {
            run,
            processed,
            mut response,
        }) => {
            response.truncate(MAX_POINTS);
            let curve = MicCurve::new(response);
            let hearing = Hearing::Phone { curve, processed };
            info!("recording with a phone: {hearing:?}");
            if let Some((_, take)) = now.as_ref().filter(|(of, _)| *of == run) {
                lock(&take.heard).hearing = hearing;
            }
            return;
        }
        _ => return,
    };
    if let Some((_, take)) = now.take_if(|(run, _)| *run == of) {
        take.end(how.map_or(Ok(()), |why| Err(why.text(take.rate))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parts of 20 ms. `ppm` is how much faster the phone's recording runs
    /// than its clock, `jitter_ms` how far off a single time can be.
    fn holes(ppm: f64, jitter_ms: f64, lost_ms: f64) -> Option<f64> {
        let mut holes = Holes::new(48_000);
        let mut random = 1u32;
        for part in 0..15_000u64 {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            let jitter = (random as f64 / u32::MAX as f64 * 2.0 - 1.0) * jitter_ms;
            let lost = if part >= 7_000 { lost_ms } else { 0.0 };
            let ms = part as f64 * 20.0 * (1.0 + ppm * 1e-6) + jitter + lost;
            if holes.after(part * 960, 9_000_000_000_000 + (ms * 1e6) as i64) {
                return Some(part as f64 * 0.02);
            }
        }
        None
    }

    #[test]
    fn test_five_minutes_without_a_hole() {
        for ppm in [-200.0, 0.0, 200.0] {
            assert_eq!(holes(ppm, 0.0, 0.0), None);
            assert_eq!(holes(ppm, 8.0, 0.0), None, "{ppm} ppm with jitter");
        }
    }

    #[test]
    fn test_a_hole_is_noticed_within_a_second() {
        for lost_ms in [10.0, 20.0, 400.0] {
            let at = holes(50.0, 3.0, lost_ms).expect("a hole");
            assert!((140.0..141.1).contains(&at), "{lost_ms} ms: {at}");
        }
    }

    #[test]
    fn test_samples_have_to_follow_each_other() {
        let message = |first: u64, samples: &[f32]| {
            let mut m = first.to_le_bytes().to_vec();
            m.extend((-1i64).to_le_bytes());
            samples.iter().for_each(|x| m.extend(x.to_le_bytes()));
            m
        };
        let take = Take::new(48_000);
        take.push(&message(0, &[0.5, f32::NAN])).unwrap();
        take.push(&message(2, &[-0.5])).unwrap();
        assert_eq!(lock(&take.heard).samples, [0.5, 0.0, -0.5]);
        assert!(take.push(&message(4, &[0.1])).unwrap_err().contains("lost"));
        assert!(take.push(&message(3, &[0.1])[..18]).is_err());
        assert!(take.push(&[0; 7]).is_err());
    }
}
