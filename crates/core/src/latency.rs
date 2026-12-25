// SPDX-License-Identifier: Apache-2.0

//! Latency accounting: the latency budget of each output path, and the delays
//! that line the paths up.

use std::time::Duration;

/// One stage of an output path, e.g. the engine queue or a network hop.
#[derive(Clone, Debug, PartialEq)]
pub struct LatencyStage {
    pub name: String,
    pub latency: Duration,
}

/// Where the time goes between decoding a frame and hearing it, for one
/// output path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LatencyBudget {
    stages: Vec<LatencyStage>,
}

impl LatencyBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a stage, or add to it if it is already listed.
    pub fn add(&mut self, name: &str, latency: Duration) {
        match self.stages.iter_mut().find(|s| s.name == name) {
            Some(s) => s.latency += latency,
            None => self.stages.push(LatencyStage {
                name: name.to_string(),
                latency,
            }),
        }
    }

    pub fn with(mut self, name: &str, latency: Duration) -> Self {
        self.add(name, latency);
        self
    }

    pub fn stages(&self) -> &[LatencyStage] {
        &self.stages
    }

    pub fn get(&self, name: &str) -> Option<Duration> {
        self.stages
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.latency)
    }

    pub fn total(&self) -> Duration {
        self.stages.iter().map(|s| s.latency).sum()
    }
}

/// Extra delay for each path so that all of them finish together with the
/// slowest one.
pub fn align(budgets: &[LatencyBudget]) -> Vec<Duration> {
    let slowest = budgets
        .iter()
        .map(LatencyBudget::total)
        .max()
        .unwrap_or_default();
    budgets
        .iter()
        .map(|b| slowest.saturating_sub(b.total()))
        .collect()
}
