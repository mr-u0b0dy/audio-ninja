// SPDX-License-Identifier: Apache-2.0

//! The network: the Wi-Fi at home, or one of the board's own for the setup.

#[cfg(feature = "emulator")]
pub use emulated::Net;
#[cfg(not(feature = "emulator"))]
pub use wifi::Net;

#[cfg(not(feature = "emulator"))]
mod wifi {
    use std::net::Ipv4Addr;
    use std::time::{Duration, Instant};

    use anyhow::{anyhow, Result};
    use audio_ninja_board_speaker::settings::Settings;
    use esp_idf_svc::eventloop::EspSystemEventLoop;
    use esp_idf_svc::hal::modem::Modem;
    use esp_idf_svc::ipv4::{Configuration as Ip, Mask, RouterConfiguration, Subnet};
    use esp_idf_svc::netif::{EspNetif, NetifConfiguration};
    use esp_idf_svc::nvs::EspDefaultNvsPartition;
    use esp_idf_svc::wifi::{
        AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration,
        EspWifi, PowerSaveMode, ScanMethod, ScanSortMethod,
    };
    use log::{info, warn};

    /// How long it tries to get on the network before it opens the setup Wi-Fi.
    const PATIENCE: Duration = Duration::from_secs(60);
    /// The board in its own Wi-Fi.
    const SETUP_ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);

    pub struct Net {
        wifi: BlockingWifi<EspWifi<'static>>,
    }

    impl Net {
        pub fn new(modem: Modem<'static>, kept: EspDefaultNvsPartition) -> Result<Self> {
            let events = EspSystemEventLoop::take()?;
            let wifi = EspWifi::new(modem, events.clone(), Some(kept))?;
            let wifi = BlockingWifi::wrap(wifi, events)?;
            Ok(Self { wifi })
        }

        pub fn join(&mut self, settings: &Settings) -> Result<()> {
            let text = |_| anyhow!("too long");
            let auth_method = if settings.wifi_password.is_empty() {
                AuthMethod::None
            } else {
                AuthMethod::WPA2Personal
            };
            let config = ClientConfiguration {
                ssid: settings.wifi_name.as_str().try_into().map_err(text)?,
                password: settings.wifi_password.as_str().try_into().map_err(text)?,
                auth_method,
                // The nearest of several with this name.
                scan_method: ScanMethod::CompleteScan(ScanSortMethod::Signal),
                ..Default::default()
            };
            self.wifi
                .set_configuration(&Configuration::Client(config))?;
            self.wifi.start()?;
            // Otherwise the radio sleeps between two beacons, and packets wait for it.
            self.wifi.wifi_mut().set_power_save(PowerSaveMode::None)?;
            let start = Instant::now();
            loop {
                match self.wifi.connect().and_then(|()| self.wifi.wait_netif_up()) {
                    Ok(()) => {
                        let ip = self.wifi.wifi().sta_netif().get_ip_info()?.ip;
                        info!("on {:?} as {ip}", settings.wifi_name);
                        return Ok(());
                    }
                    Err(e) if start.elapsed() > PATIENCE => return Err(e.into()),
                    Err(e) => warn!("not on the Wi-Fi yet: {e}"),
                }
                std::thread::sleep(Duration::from_secs(1));
            }
        }

        /// Call this now and then: it joins again after the Wi-Fi was away.
        pub fn keep(&mut self) {
            if !self.wifi.is_connected().unwrap_or(false) {
                warn!("the Wi-Fi is away");
                // Waits for it a while, and the next call tries again.
                let _ = self.wifi.connect();
            }
        }

        /// The Wi-Fis around, then one of our own. Gives back the board's address in it.
        pub fn open_setup(
            &mut self,
            name: &str,
            password: &str,
        ) -> Result<(Vec<String>, Ipv4Addr)> {
            let text = |_| anyhow!("too long");
            let _ = self.wifi.stop();
            self.wifi
                .set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
            self.wifi.start()?;
            let around = self.wifi.scan().unwrap_or_default();
            let around = around.into_iter().map(|n| n.ssid.as_str().into()).collect();
            self.wifi.stop()?;

            // Phones ask the board for every name, and get to the setup page.
            let router = RouterConfiguration {
                subnet: Subnet {
                    gateway: SETUP_ADDRESS,
                    mask: Mask(24),
                },
                dns: Some(SETUP_ADDRESS),
                ..Default::default()
            };
            self.wifi
                .wifi_mut()
                .swap_netif_ap(EspNetif::new_with_conf(&NetifConfiguration {
                    ip_configuration: Some(Ip::Router(router)),
                    ..NetifConfiguration::wifi_default_router()
                })?)?;
            let config = AccessPointConfiguration {
                ssid: name.try_into().map_err(text)?,
                password: password.try_into().map_err(text)?,
                auth_method: AuthMethod::WPA2Personal,
                max_connections: 2,
                ..Default::default()
            };
            self.wifi
                .set_configuration(&Configuration::AccessPoint(config))?;
            self.wifi.start()?;
            self.wifi.wait_netif_up()?;
            Ok((around, SETUP_ADDRESS))
        }
    }
}

#[cfg(feature = "emulator")]
mod emulated {
    use std::net::Ipv4Addr;

    use anyhow::Result;
    use audio_ninja_board_speaker::settings::Settings;
    use esp_idf_svc::eth::{BlockingEth, EspEth, EthConfiguration, EthDriver, OpenEth};
    use esp_idf_svc::eventloop::EspSystemEventLoop;
    use esp_idf_svc::hal::{mac::MAC, modem::Modem};
    use esp_idf_svc::nvs::EspDefaultNvsPartition;

    pub struct Net {
        eth: BlockingEth<EspEth<'static, OpenEth>>,
    }

    impl Net {
        pub fn new(_: Modem<'static>, _: EspDefaultNvsPartition) -> Result<Self> {
            let events = EspSystemEventLoop::take()?;
            // SAFETY: nothing else uses it. Only the emulated chip has one.
            let mac = unsafe { MAC::steal() };
            let eth = EspEth::wrap(EthDriver::new_openeth(
                mac,
                &EthConfiguration::default(),
                events.clone(),
            )?)?;
            let eth = BlockingEth::wrap(eth, events)?;
            Ok(Self { eth })
        }

        fn start(&mut self) -> Result<Ipv4Addr> {
            self.eth.start()?;
            self.eth.wait_netif_up()?;
            Ok(self.eth.eth().netif().get_ip_info()?.ip)
        }

        pub fn join(&mut self, _: &Settings) -> Result<()> {
            log::info!("on an emulated network as {}", self.start()?);
            Ok(())
        }

        pub fn keep(&mut self) {}

        pub fn open_setup(&mut self, _: &str, _: &str) -> Result<(Vec<String>, Ipv4Addr)> {
            Ok((vec!["Emulated".into()], self.start()?))
        }
    }
}
