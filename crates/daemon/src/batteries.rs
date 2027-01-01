// SPDX-License-Identifier: Apache-2.0

//! The batteries of speakers, for `GET /sinks`, `GET /sinks/active` and the
//! `sinks` event.
//!
//! Network speakers say theirs by themselves. The Bluetooth outputs of this
//! computer have to be asked for, which [`watch`] does.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use audio_ninja::battery::{self, Battery};
use audio_ninja::sink::SinkInfo;
use serde_json::{json, Value};

use crate::AppState;

/// While somebody looks. Batteries report in steps of 1 to 10 percent.
const EVERY: Duration = Duration::from_secs(30);
/// While nobody does.
const SELDOM: Duration = Duration::from_secs(300);
/// How soon it notices that somebody looks.
const NOTICE: Duration = Duration::from_secs(5);

/// Ask the system for as long as the daemon runs.
pub async fn watch(state: AppState) {
    let mut asked: Option<Instant> = None;
    loop {
        let pause = match state.events.clients() {
            0 => SELDOM,
            _ => EVERY,
        };
        if asked.is_none_or(|at| at.elapsed() >= pause) {
            let _ = tokio::task::spawn_blocking(battery::refresh).await;
            asked = Some(Instant::now());
        }
        tokio::time::sleep(NOTICE).await;
    }
}

/// Every battery that is known, by output.
pub fn known() -> BTreeMap<String, Battery> {
    battery::all()
}

/// `known` without the times: what makes a change worth an event.
pub fn charges(known: &BTreeMap<String, Battery>) -> Value {
    let charges = known.iter().map(|(id, b)| (id, b.charge()));
    json!(charges.collect::<BTreeMap<_, _>>())
}

/// Each output with its `battery`, which is null where none is reported.
pub fn with_batteries(sinks: Vec<SinkInfo>) -> Vec<Value> {
    let known = known();
    sinks
        .into_iter()
        .map(|sink| {
            let battery = known.get(&sink.id);
            let mut view = json!(sink);
            view["battery"] = json!(battery);
            view
        })
        .collect()
}
