// SPDX-License-Identifier: Apache-2.0

//! Firmware that makes an ESP32 board with an I2S DAC or amplifier an Audio Ninja speaker.
//!
//! What it says, when it plays what, and the setup page are in `crates/board-speaker`, which is tested on a computer.
//! Here is what needs the board: Wi-Fi ([`net`]), the I2S output ([`output`]), the memory for settings ([`store`]), the
//! button, and the threads.

mod net;
mod opus;
mod output;
mod play;
mod setup;
mod store;

use std::time::Duration;

use anyhow::Result;
use audio_ninja_board_speaker::settings::{self, Chip, Settings};
use esp_idf_svc::hal::gpio::{AnyInputPin, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::reset::restart;
use esp_idf_svc::log::EspLogger;
use esp_idf_svc::sys;
use log::{error, info, warn};

use crate::store::Store;

#[cfg(esp32s3)]
const CHIP: Chip = settings::ESP32_S3;
#[cfg(esp32)]
const CHIP: Chip = settings::ESP32;

/// How long BOOT has to be held to open the setup Wi-Fi again.
const HOLD: Duration = Duration::from_secs(3);

/// The board's clock: ns since it started.
fn now_ns() -> i64 {
    // SAFETY: reads a counter.
    unsafe { sys::esp_timer_get_time() * 1_000 }
}

fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    // SAFETY: writes N bytes.
    unsafe { sys::esp_fill_random(bytes.as_mut_ptr().cast(), N) };
    bytes
}

fn main() {
    sys::link_patches();
    EspLogger::initialize_default();
    if let Err(e) = run() {
        error!("{e:#}");
    }
    // Nothing is left to do but to try again.
    std::thread::sleep(Duration::from_secs(5));
    restart();
}

fn run() -> Result<()> {
    let peripherals = Peripherals::take()?;
    let store = Store::open()?;
    let mut mac = [0; 6];
    // SAFETY: writes 6 bytes.
    sys::esp!(unsafe {
        sys::esp_read_mac(mac.as_mut_ptr(), sys::esp_mac_type_t_ESP_MAC_WIFI_STA)
    })?;
    let id = settings::id(mac);
    info!(
        "Audio Ninja speaker {} on an {}: {id}",
        env!("CARGO_PKG_VERSION"),
        CHIP.name
    );

    watch_button(peripherals.pins.gpio0.into(), store.clone())?;
    let asked = store.take_setup_wanted()?;
    let kept = store.settings(&CHIP)?;
    let mut net = net::Net::new(peripherals.modem, store.partition())?;
    let Some(settings) = kept.filter(|_| !asked) else {
        let settings = store
            .settings(&CHIP)?
            .unwrap_or_else(|| Settings::new(&CHIP));
        return setup::run(net, &store, settings, None);
    };
    // Before Wi-Fi takes its share: the longest piece of memory of all.
    let speaker = play::Speaker::new(&id, &settings)?;
    if let Err(e) = net.join(&settings) {
        warn!("couldn't join {:?}: {e:#}", settings.wifi_name);
        drop(speaker);
        let trouble = format!(
            "It couldn't join “{}”. Is the password right?",
            settings.wifi_name
        );
        return setup::run(net, &store, settings, Some(trouble));
    }
    speaker.run(net)
}

/// Opens the setup Wi-Fi when BOOT is held. Not while the board starts: then the chip waits for a new program. And not if
/// it was never let go, because then that isn't a button.
fn watch_button(pin: AnyInputPin<'static>, store: Store) -> Result<()> {
    let button = PinDriver::input(pin, Pull::Up)?;
    std::thread::Builder::new()
        .stack_size(4_096)
        .spawn(move || {
            let step = Duration::from_millis(50);
            let mut held = Duration::ZERO;
            while button.is_low() {
                std::thread::sleep(step);
            }
            loop {
                std::thread::sleep(step);
                held = if button.is_low() {
                    held + step
                } else {
                    Duration::ZERO
                };
                if held >= HOLD {
                    info!("BOOT was held: starting the setup");
                    if let Err(e) = store.want_setup() {
                        error!("{e:#}");
                    }
                    restart();
                }
            }
        })?;
    Ok(())
}
