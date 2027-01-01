// SPDX-License-Identifier: Apache-2.0

//! Shows the setup page until somebody has filled it in.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::Result;
use audio_ninja_board_speaker::portal::{dns_reply, Portal, MAX_REQUEST};
use audio_ninja_board_speaker::settings::Settings;
use esp_idf_svc::hal::reset::restart;
use log::{debug, info};

use crate::net::Net;
use crate::store::Store;
use crate::{random, CHIP};

/// A board that was set up before tries its Wi-Fi again when nobody has used the page for this long. Maybe the router was
/// only slower to start.
const PATIENCE: Duration = Duration::from_secs(300);

/// Returns when it is time to start again.
pub fn run(mut net: Net, store: &Store, settings: Settings, trouble: Option<String>) -> Result<()> {
    let known = !settings.wifi_name.is_empty();
    let name = format!("Audio Ninja setup {:02x}{:02x}", mac()[4], mac()[5]);
    let password = store.setup_password()?;
    let (around, address) = net.open_setup(&name, &password)?;

    std::thread::Builder::new()
        .stack_size(4_096)
        .spawn(move || answer_names(address))?;
    let nonce = u64::from_le_bytes(random());
    let portal = Portal::new(CHIP, &address.to_string(), around, settings, trouble, nonce);
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 80))?;
    listener.set_nonblocking(true)?;

    info!("----------------------------------------");
    info!("To set up this speaker, join this Wi-Fi with your phone:");
    info!("  Wi-Fi:    {name}");
    info!("  Password: {password}");
    info!("  Then open http://{address}");
    info!("----------------------------------------");
    let mut used = Instant::now();
    while !known || used.elapsed() < PATIENCE {
        match listener.accept() {
            Ok((stream, _)) => {
                used = Instant::now();
                match serve(stream, &portal) {
                    Ok(Some(settings)) => {
                        store.save(&settings)?;
                        info!("saved: {settings:?}");
                        // The phone still shows "Saved".
                        std::thread::sleep(Duration::from_secs(1));
                        restart();
                    }
                    Ok(None) => {}
                    Err(e) => debug!("a connection to the setup page ended: {e}"),
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    info!("nobody used the setup page: trying the Wi-Fi again");
    restart();
}

fn mac() -> [u8; 6] {
    let mut mac = [0; 6];
    // SAFETY: writes 6 bytes.
    unsafe {
        esp_idf_svc::sys::esp_read_mac(
            mac.as_mut_ptr(),
            esp_idf_svc::sys::esp_mac_type_t_ESP_MAC_WIFI_STA,
        )
    };
    mac
}

/// Answer one request. The settings, if it brought good ones.
fn serve(mut stream: TcpStream, portal: &Portal) -> std::io::Result<Option<Settings>> {
    stream.set_nonblocking(false)?;
    // Browsers open connections that they may never use.
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut received = Vec::new();
    let mut buf = [0; 512];
    while received.len() <= MAX_REQUEST {
        let n = stream.read(&mut buf)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        received.extend_from_slice(&buf[..n]);
        if let Some(reply) = portal.answer(&received) {
            stream.write_all(&reply.bytes)?;
            return Ok(reply.save);
        }
    }
    Ok(None)
}

fn answer_names(address: Ipv4Addr) {
    let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 53)) else {
        return;
    };
    let mut buf = [0; 512];
    loop {
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                if let Some(reply) = dns_reply(&buf[..n], address.octets()) {
                    let _ = socket.send_to(&reply, from);
                }
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
}
