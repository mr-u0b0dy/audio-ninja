// SPDX-License-Identifier: Apache-2.0

//! What the board keeps without power.

use std::sync::Arc;

use anyhow::Result;
use audio_ninja_board_speaker::settings::{self, Chip, Settings};
use esp_idf_svc::nvs::{EspDefaultNvsPartition, EspNvs, NvsDefault};

const SETTINGS: &str = "settings";
const PASSWORD: &str = "password";
const SETUP: &str = "setup";

#[derive(Clone)]
pub struct Store {
    partition: EspDefaultNvsPartition,
    nvs: Arc<EspNvs<NvsDefault>>,
}

impl Store {
    pub fn open() -> Result<Self> {
        let partition = EspDefaultNvsPartition::take()?;
        let nvs = Arc::new(EspNvs::new(partition.clone(), "speaker", true)?);
        Ok(Self { partition, nvs })
    }

    /// For Wi-Fi, which keeps what it has measured about the radio.
    pub fn partition(&self) -> EspDefaultNvsPartition {
        self.partition.clone()
    }

    pub fn settings(&self, chip: &Chip) -> Result<Option<Settings>> {
        let mut buf = [0; 1_024];
        let kept = self.nvs.get_blob(SETTINGS, &mut buf)?;
        Ok(kept.and_then(|kept| Settings::from_json(kept, chip)))
    }

    pub fn save(&self, settings: &Settings) -> Result<()> {
        Ok(self.nvs.set_blob(SETTINGS, &settings.to_json())?)
    }

    /// The password of the setup Wi-Fi, made up when it is first needed. The radio has to be on for good random numbers.
    pub fn setup_password(&self) -> Result<String> {
        let mut buf = [0; 32];
        if let Some(kept) = self.nvs.get_str(PASSWORD, &mut buf)? {
            return Ok(kept.into());
        }
        let new = settings::password(crate::random());
        self.nvs.set_str(PASSWORD, &new)?;
        Ok(new)
    }

    /// The setup was asked for with the button. Asks once.
    pub fn take_setup_wanted(&self) -> Result<bool> {
        Ok(self.nvs.remove(SETUP)?)
    }

    pub fn want_setup(&self) -> Result<()> {
        Ok(self.nvs.set_u8(SETUP, 1)?)
    }
}
