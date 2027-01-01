// SPDX-License-Identifier: Apache-2.0

//! How full the battery of a speaker is.

use serde::{Deserialize, Serialize};

/// What a battery says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Charge {
    /// 0 to 100.
    pub percent: u8,
    /// `None` where that isn't reported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
}

impl Charge {
    /// `None` for what can't be a percentage: some devices send 255 for "unknown".
    pub fn new(percent: impl TryInto<u8>, charging: Option<bool>) -> Option<Self> {
        let percent = percent.try_into().ok().filter(|p| *p <= 100)?;
        Some(Self { percent, charging })
    }
}
