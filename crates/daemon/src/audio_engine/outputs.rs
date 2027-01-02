// SPDX-License-Identifier: Apache-2.0

//! The open sinks, the router feeding them, and the write path.

use std::sync::atomic::Ordering;
use std::time::Duration;

use audio_ninja::clock::{Clock, MediaTimeline, MonotonicClock};
use audio_ninja::latency::LatencyBudget;
use audio_ninja::listener::Limiter;
use audio_ninja::meter::ChannelLevels;
use audio_ninja::room_noise::PlayedOn;
use audio_ninja::router::{ChannelRouter, ZoneDownmix};
use audio_ninja::sink::{time_origin, SinkInfo, SinkKind, SpeakerSink, MAX_LATENCY_MS};
use audio_ninja::AudioBlock;

use super::listeners::Listeners;
use super::{LatencyStageMs, SinkStatus, SpeakerLevel, BLOCK_FRAMES, FLUSH_TIMEOUT};

/// The open sinks and, in manual mode, the router feeding them.
pub(super) struct Outputs {
    /// `sinks[0]` is the master.
    pub(super) sinks: Vec<Box<dyn SpeakerSink>>,
    pub(super) rate: u32,
    pub(super) router: Option<ChannelRouter>,
    pub(super) blocks: Vec<AudioBlock>,
    /// `sinks[..routed]` are routed (or the auto-routing sink); the rest
    /// are stereo zones.
    pub(super) routed: usize,
    /// Folds the layout into the stereo zones' two channels.
    pub(super) zone_mix: ZoneDownmix,
    pub(super) zone_block: AudioBlock,
    /// The mix of many speakers can add up to more than full scale.
    pub(super) zone_limiter: Limiter,
    /// Network speakers that ask for what they hear.
    pub(super) listeners: Listeners,
    /// When each frame of the current run is due; set when output starts.
    pub(super) timeline: Option<MediaTimeline>,
    /// Frames written since the timeline was anchored.
    pub(super) emitted: u64,
    /// Each sink's `frames_played` when the current run started.
    pub(super) run_start: Vec<u64>,
    /// Sinks whose start has been aligned to the timeline in this run.
    pub(super) aligned: Vec<bool>,
    /// Each sink's smoothed timeline error (ms) for drift slips.
    pub(super) drift_ms: Vec<Option<f64>>,
    /// Frames each sink skipped (+) or repeated (−) this run to follow the
    /// timeline.
    pub(super) slipped: Vec<i64>,
    /// A measurement plays, on one output alone: its frames don't slip, which
    /// would move some of its speakers against the others.
    pub(super) steady: bool,
    /// When drift is next checked, on the engine clock.
    pub(super) next_drift_ns: i64,
    /// How the sinks start together in this run.
    pub(super) start: StartPlan,
    /// What [`Self::lead_ns`] was then.
    pub(super) started_lead_ns: i64,
    /// The outputs of this computer had their time to wake up.
    pub(super) awaited: bool,
    /// When the master ran empty at the end of the stream (engine clock).
    pub(super) emptied_ns: Option<i64>,
}

/// When each sink starts, so that what they play is heard together although
/// a Bluetooth output is late. Planned at the start of every run.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct StartPlan {
    /// What the timeline allows for from handing audio over until it is
    /// heard: the slowest output of the room.
    pub(super) budget_ns: i64,
    /// An output of the room is late in a way its device does not tell, and
    /// the others wait for it.
    pub(super) waits: bool,
    pub(super) sinks: Vec<SinkStart>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SinkStart {
    /// How long the sink holds back at the start.
    pub(super) hold_ns: i64,
    /// Latency the device does not report.
    pub(super) unreported_ns: i64,
    /// How far behind the room it plays: a zone that is slower than that.
    pub(super) behind_ns: i64,
}

impl StartPlan {
    /// `sinks`: each sink's description, reported latency and whether the
    /// timeline paces it (network sinks). The first `routed` are the room.
    pub(super) fn new(sinks: &[(&SinkInfo, u64, bool)], routed: usize) -> Self {
        let latency = |&(info, reported, paced): &(&SinkInfo, u64, bool)| match info.local {
            Some(l) if !paced => l.latency_ns(reported) as i64,
            _ => reported as i64,
        };
        let corrected = |&(info, _, paced): &(&SinkInfo, u64, bool)| {
            !paced && info.local.is_some_and(|l| l.corrects_latency())
        };
        let slowest = sinks[..routed.max(1).min(sinks.len())]
            .iter()
            .filter(|s| corrected(s))
            .map(latency)
            .max();
        let budget_ns = match slowest {
            Some(slow) => slow
                .max(sinks.first().map_or(0, latency))
                .min(i64::from(MAX_LATENCY_MS) * 1_000_000),
            None => sinks.first().map_or(0, latency),
        };
        let starts = sinks.iter().map(|s| {
            let own = latency(s);
            SinkStart {
                hold_ns: if slowest.is_some() && !s.2 {
                    (budget_ns - own).max(0)
                } else {
                    0
                },
                unreported_ns: own - s.1 as i64,
                behind_ns: if corrected(s) {
                    (own - budget_ns).max(0)
                } else {
                    0
                },
            }
        });
        Self {
            budget_ns,
            waits: slowest.is_some(),
            sinks: starts.collect(),
        }
    }

    fn sink(&self, i: usize) -> SinkStart {
        self.sinks.get(i).copied().unwrap_or_default()
    }
}

/// Start errors beyond this are left alone: something else is wrong.
const MAX_ALIGN_MS: f64 = 250.0;
/// Times a device has asked for audio when it plays: the first fills its own
/// buffer at once, whether or not anything takes from that, and the second
/// comes with it still partly empty.
const AWAKE: u64 = 3;
/// How often each sink's drift from the timeline is checked.
const DRIFT_CHECK_NS: i64 = 100_000_000;
/// A smoothed error past this is walked back by slipping single frames.
const DRIFT_TOLERANCE_MS: f64 = 0.3;
/// Longest the others may play on after the master has run empty, beyond what
/// they were held back at the start.
const TAIL_NS: i64 = 100_000_000;
/// Weight of a new measurement in the smoothed error.
const DRIFT_SMOOTHING: f64 = 0.2;
/// Most frames slipped per check: 4 every 100 ms is over 800 ppm at
/// 48 kHz, far beyond any crystal.
const MAX_SLIP_FRAMES: i64 = 4;

/// Players that fetch a stream play it when they like.
fn is_timed(kind: SinkKind) -> bool {
    !matches!(kind, SinkKind::HttpStream | SinkKind::Dlna | SinkKind::Cast)
}

impl Outputs {
    pub(super) fn master(&self) -> &dyn SpeakerSink {
        self.sinks[0].as_ref()
    }

    pub(super) fn ids(&self) -> Vec<String> {
        self.sinks.iter().map(|s| s.id().to_string()).collect()
    }

    /// What was just written, for those who listen to the room: without the
    /// outputs of [`Self::untimed`], and without headphones.
    pub(super) fn played(&self) -> Vec<PlayedOn> {
        let zone = self.sinks[self.routed..].iter().map(|_| &self.zone_block);
        let blocks = self.blocks.iter().take(self.routed).chain(zone);
        let sinks = self.sinks.iter().zip(blocks).enumerate();
        sinks
            .filter(|(_, (sink, _))| is_timed(sink.info().kind))
            .map(|(i, (sink, block))| PlayedOn {
                output: sink.id().to_string(),
                behind_ns: self.start.sink(i).behind_ns,
                channels: block.channels.clone(),
            })
            .chain(self.listeners.played())
            .collect()
    }

    /// An output that plays nobody knows how much later.
    pub(super) fn untimed(&self) -> Option<String> {
        let mut sinks = self.sinks.iter();
        let sink = sinks.find(|s| !is_timed(s.info().kind))?;
        Some(sink.info().name.clone())
    }

    pub(super) fn set_running(&self, on: bool) {
        let since = time_origin().elapsed().as_nanos() as i64;
        for s in &self.sinks {
            if on {
                s.shared()
                    .running_since_ns
                    .store(since.max(1), Ordering::Release);
            }
            s.shared().running.store(on, Ordering::Release);
        }
        self.listeners.set_running(on);
    }

    pub(super) fn set_draining(&self, on: bool) {
        for s in &self.sinks {
            s.shared().draining.store(on, Ordering::Release);
        }
        self.listeners.set_draining(on);
    }

    /// The stream ends here: sinks send what they hold back to fill a packet.
    pub(super) fn end_of_stream(&mut self) {
        for s in &mut self.sinks {
            s.end_of_stream();
        }
        self.listeners.end_of_stream();
    }

    /// Drop queued audio everywhere. False if a consumer did not respond.
    pub(super) fn flush(&mut self) -> bool {
        if let Some(r) = &mut self.router {
            r.reset();
        }
        self.sinks
            .iter()
            .all(|s| s.shared().flush_and_wait(FLUSH_TIMEOUT))
            && self.listeners.flush()
    }

    pub(super) fn frames_played(&self) -> u64 {
        self.master().shared().frames_played.load(Ordering::Relaxed)
    }

    /// What [`Self::frames_played`] will be once everything queued has been
    /// played.
    pub(super) fn frames_written(&self) -> u64 {
        loop {
            let played = self.frames_played();
            let queued = self.queued_frames() as u64;
            if self.frames_played() == played {
                return played + queued;
            }
        }
    }

    pub(super) fn queued_frames(&self) -> usize {
        self.master().queued_frames()
    }

    /// The longest lead any open sink needs (network sinks send ahead).
    pub(super) fn lead_ns(&self) -> i64 {
        let sinks = self.sinks.iter().map(|s| s.lead_ns()).max();
        sinks.unwrap_or(0).max(self.listeners.lead_ns())
    }

    /// Somebody hears a mix of the whole layout, so the bed has to be that
    /// even when auto routing plays less of it.
    pub(super) fn mixes_layout(&self) -> bool {
        self.routed < self.sinks.len() || !self.listeners.is_empty()
    }

    /// Frames to keep queued: ~100 ms, so meters and seek track what is
    /// heard, or more when a sink needs audio further ahead; never more than
    /// the master can hold, or filling would never stop.
    pub(super) fn target_fill(&self) -> usize {
        let lead = (self.lead_ns().max(0) as u128 * self.rate as u128 / 1_000_000_000) as usize;
        let master = self.master();
        let capacity = master.queued_frames() + master.free_frames();
        // A slower output takes its audio this long before the master.
        let ahead = self.frames(self.start.sink(0).hold_ns);
        (self.rate as usize / 10 + ahead)
            .max(2 * BLOCK_FRAMES)
            .max(lead + BLOCK_FRAMES)
            .min(capacity)
    }

    fn frames(&self, ns: i64) -> usize {
        (ns.max(0) as u128 * self.rate as u128 / 1_000_000_000) as usize
    }

    /// An output of this computer does not play yet since it was opened: a
    /// sound server or a card that was asleep can take a second or two. A run
    /// started before that would be heard that much too late.
    pub(super) fn asleep(&self) -> bool {
        self.sinks
            .iter()
            .filter(|s| s.info().local.is_some())
            .any(|s| s.shared().asked.load(Ordering::Acquire) < AWAKE)
    }

    /// The master, or a device whose latency is corrected, has not reported
    /// one yet.
    pub(super) fn latency_unknown(&self) -> bool {
        self.sinks.iter().enumerate().any(|(i, s)| {
            let info = s.info();
            info.kind == SinkKind::LocalDevice
                && (i == 0 || info.local.is_some_and(|l| l.corrects_latency()))
                && s.shared().device_latency_ns.load(Ordering::Relaxed) == 0
        })
    }

    /// Work out how the sinks start together, from the latencies the devices
    /// report by now.
    pub(super) fn plan_start(&mut self) {
        let sinks: Vec<_> = self
            .sinks
            .iter()
            .map(|s| {
                let reported = s.shared().device_latency_ns.load(Ordering::Relaxed);
                (s.info(), reported, s.lead_ns() > 0)
            })
            .collect();
        self.start = StartPlan::new(&sinks, self.routed);
    }

    /// The end of the stream has been played: by the master, and by outputs
    /// that were held back for a slower one. An output that stopped taking
    /// audio (a speaker switched off) is not waited for.
    pub(super) fn played_out(&mut self, clock: &MonotonicClock) -> bool {
        if self.queued_frames() > 0 {
            self.emptied_ns = None;
            return false;
        }
        if !self.start.waits {
            return true;
        }
        let local = self.sinks.iter().filter(|s| s.lead_ns() == 0);
        let now = clock.now_ns();
        let since = *self.emptied_ns.get_or_insert(now);
        local.map(|s| s.queued_frames()).max() == Some(0)
            || now - since > self.start.budget_ns + TAIL_NS
    }

    /// What is queued differs from sink to sink, or was sent ahead, so a
    /// pause cannot simply go on from it.
    pub(super) fn requeues_after_pause(&self) -> bool {
        self.lead_ns() > 0 || self.start.waits
    }

    /// How long the room waits for a Bluetooth output that is one of its
    /// speakers.
    pub(super) fn added_delay_ms(&self) -> f64 {
        let holds = self.start.sinks.iter().map(|s| s.hold_ns);
        holds.max().unwrap_or(0) as f64 / 1e6
    }

    pub(super) fn needs_fill(&self) -> bool {
        self.queued_frames() < self.target_fill()
    }

    /// Mark the start of a run: from here on, frames are measured against
    /// the timeline.
    pub(super) fn begin_run(&mut self) {
        self.run_start = self
            .sinks
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let sh = s.shared();
                let hold = self.frames(self.start.sink(i).hold_ns) as i64;
                sh.align_frames.store(-hold, Ordering::Release);
                sh.frames_played.load(Ordering::Relaxed)
            })
            .collect();
        self.emptied_ns = None;
        self.aligned = vec![false; self.sinks.len()];
        self.drift_ms = vec![None; self.sinks.len()];
        self.slipped = vec![0; self.sinks.len()];
        self.next_drift_ns = 0;
    }

    /// How far sink `i` is behind (+) or ahead (−) of the timeline, in ms;
    /// `None` unless it is running and has reported when a frame of this
    /// run is heard. A zone that plays behind the room on purpose is measured
    /// against that.
    ///
    /// Compares the latest frame the sink knows the hearing time of with
    /// the frame the timeline has due at that time, so the size of the
    /// device's buffers does not show up as error.
    pub(super) fn sink_timeline_error_ms(&self, i: usize, clock: &MonotonicClock) -> Option<f64> {
        let timeline = self.timeline?;
        let sh = self.sinks.get(i)?.shared();
        let start = *self.run_start.get(i)?;
        if !sh.running.load(Ordering::Acquire) {
            return None;
        }
        let at_ns = sh.heard_at_ns.load(Ordering::Acquire);
        let frame = sh.heard_frame.load(Ordering::Relaxed);
        if at_ns <= 0 || frame < start {
            return None;
        }
        let plan = self.start.sink(i);
        let heard_at = clock.ns_at(time_origin() + Duration::from_nanos(at_ns as u64))
            + plan.unreported_ns
            - plan.behind_ns;
        let due = timeline.frames_due(heard_at) as f64;
        Some((due - (frame - start) as f64) * 1000.0 / self.rate as f64)
    }

    pub(super) fn timeline_error_ms(&self, clock: &MonotonicClock) -> Option<f64> {
        self.sink_timeline_error_ms(0, clock)
    }

    /// Once per run, as soon as a sink reports its first heard frame, skip
    /// or hold back the frames it starts late or early by. Devices start on
    /// their next callback after the scheduled moment; this takes that
    /// granularity out.
    ///
    /// After that, each device's clock drifts from the timeline (the
    /// system clock, which network sinks follow): the error is smoothed and
    /// walked back by skipping or repeating single frames, a few at a time.
    pub(super) fn align(&mut self, clock: &MonotonicClock) {
        let now = clock.now_ns();
        let check_drift = now >= self.next_drift_ns;
        if check_drift {
            self.next_drift_ns = now + DRIFT_CHECK_NS;
        }
        for i in 0..self.sinks.len() {
            if self.aligned.get(i) == Some(&true) {
                if check_drift && !self.steady {
                    self.follow_drift(i, clock);
                }
                continue;
            }
            if self.aligned.get(i).is_none() {
                continue;
            }
            let Some(err) = self.sink_timeline_error_ms(i, clock) else {
                continue;
            };
            self.aligned[i] = true;
            let frames = (err * self.rate as f64 / 1000.0).round() as i64;
            if frames != 0 && err.abs() <= MAX_ALIGN_MS {
                self.sinks[i]
                    .shared()
                    .align_frames
                    .store(frames, Ordering::Release);
            }
        }
    }

    /// Slip sink `i` toward the timeline once its smoothed error passes
    /// [`DRIFT_TOLERANCE_MS`]. Errors past [`MAX_ALIGN_MS`] are left alone.
    /// Network sinks paced by the timeline (a lead time) play their audio
    /// at its stamped time already and ignore slips.
    fn follow_drift(&mut self, i: usize, clock: &MonotonicClock) {
        if self.sinks[i].lead_ns() > 0 {
            return;
        }
        let Some(err) = self.sink_timeline_error_ms(i, clock) else {
            return;
        };
        if err.abs() > MAX_ALIGN_MS {
            return;
        }
        let e = match self.drift_ms.get(i).copied().flatten() {
            Some(prev) => prev + DRIFT_SMOOTHING * (err - prev),
            None => err,
        };
        let mut e2 = e;
        if e.abs() > DRIFT_TOLERANCE_MS {
            let frames =
                ((e.abs() * self.rate as f64 / 1000.0 / 8.0) as i64).clamp(1, MAX_SLIP_FRAMES);
            let frames = if e > 0.0 { frames } else { -frames };
            self.sinks[i]
                .shared()
                .align_frames
                .store(frames, Ordering::Release);
            if let Some(s) = self.slipped.get_mut(i) {
                *s += frames;
            }
            // The slip moves the error by this much; do not count it twice.
            e2 = e - frames as f64 * 1000.0 / self.rate as f64;
        }
        if let Some(d) = self.drift_ms.get_mut(i) {
            *d = Some(e2);
        }
    }

    pub(super) fn status(&self, clock: &MonotonicClock) -> Vec<SinkStatus> {
        self.sinks
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let sh = s.shared();
                let plan = self.start.sink(i);
                let reported = sh.device_latency_ns.load(Ordering::Relaxed) as i64;
                let device = Duration::from_nanos((reported + plan.unreported_ns).max(0) as u64);
                // What waits for a slower output sits in the queue.
                let queued = s.queued_frames();
                let held = queued.min(self.frames(plan.hold_ns));
                let mut budget = LatencyBudget::new()
                    .with("block", frames_to_duration(BLOCK_FRAMES, self.rate))
                    .with("queue", frames_to_duration(queued - held, self.rate));
                if held > 0 {
                    budget.add("wait", frames_to_duration(held, self.rate));
                }
                budget.add("device", device);
                SinkStatus {
                    id: s.id().to_string(),
                    channels: s.channels(),
                    sample_rate: s.sample_rate(),
                    queued_frames: s.queued_frames(),
                    underruns: sh.underruns.load(Ordering::Relaxed),
                    overruns: sh.overruns.load(Ordering::Relaxed),
                    device_errors: sh.device_errors.load(Ordering::Relaxed),
                    master: i == 0,
                    timeline_error_ms: self.sink_timeline_error_ms(i, clock),
                    slipped_frames: self.slipped.get(i).copied().unwrap_or(0),
                    behind_ms: plan.behind_ns as f64 / 1e6,
                    device_latency_ms: ms(device),
                    total_latency_ms: ms(budget.total()),
                    latency: budget
                        .stages()
                        .iter()
                        .map(|st| LatencyStageMs {
                            name: st.name.clone(),
                            ms: ms(st.latency),
                        })
                        .collect(),
                }
            })
            .collect()
    }
}

/// Interleave `block` and queue it; frames that do not fit are overruns.
pub(super) fn write_block(
    sink: &mut dyn SpeakerSink,
    block: &AudioBlock,
    pts_ns: i64,
    scratch: &mut Vec<f32>,
) {
    let frames = block.frame_len();
    scratch.clear();
    for i in 0..frames {
        for ch in &block.channels {
            scratch.push(ch[i]);
        }
    }
    let written = sink.write_timed(pts_ns, scratch);
    if written < frames {
        sink.shared()
            .overruns
            .fetch_add((frames - written) as u64, Ordering::Relaxed);
    }
}

/// Pair layout speakers with levels by index, reusing the vector.
pub(super) fn update_speaker_levels(
    dst: &mut Vec<SpeakerLevel>,
    speakers: &[String],
    src: &[ChannelLevels],
) {
    if dst.len() != speakers.len() || dst.iter().zip(speakers).any(|(d, s)| d.speaker_id != *s) {
        *dst = speakers
            .iter()
            .map(|s| SpeakerLevel {
                speaker_id: s.clone(),
                levels: ChannelLevels::default(),
            })
            .collect();
    }
    for (i, d) in dst.iter_mut().enumerate() {
        d.levels = src.get(i).copied().unwrap_or_default();
    }
}

fn frames_to_duration(frames: usize, rate: u32) -> Duration {
    Duration::from_nanos((frames as u64).saturating_mul(1_000_000_000) / rate.max(1) as u64)
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}
