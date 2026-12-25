// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use audio_ninja::latency::{align, LatencyBudget};

#[test]
fn test_budget_totals_and_alignment() {
    let ms = Duration::from_millis;
    let local = LatencyBudget::new()
        .with("queue", ms(100))
        .with("device", ms(10));
    let mut network = LatencyBudget::new()
        .with("queue", ms(100))
        .with("network", ms(3))
        .with("jitter_buffer", ms(40));
    network.add("network", ms(2)); // adds to the existing stage

    assert_eq!(local.total(), ms(110));
    assert_eq!(network.get("network"), Some(ms(5)));
    assert_eq!(network.total(), ms(145));
    assert_eq!(network.stages().len(), 3);
    assert_eq!(align(&[local, network]), vec![ms(35), Duration::ZERO]);
    assert!(align(&[]).is_empty());
}
