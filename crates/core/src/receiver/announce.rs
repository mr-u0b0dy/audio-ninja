// SPDX-License-Identifier: Apache-2.0

//! Announcing a receiver or a stream over mDNS, at the IPv4 addresses it
//! listens on.

use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr};

/// The IPv4 addresses to announce: `bind` if it is one address, or every
/// local-network address of this computer.
fn addresses(bind: Ipv4Addr) -> Vec<IpAddr> {
    if !bind.is_unspecified() {
        return vec![bind.into()];
    }
    let mut found: Vec<IpAddr> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.ip())
        .filter(|ip| ip.is_ipv4() && !ip.is_loopback() && super::is_local_network(*ip))
        .collect();
    found.sort();
    found.dedup();
    found
}

/// What to announce.
pub(crate) struct Service {
    /// The service type, such as `_raop._tcp.local.`.
    pub kind: &'static str,
    pub instance: String,
    /// The host name, ending in `.local.`.
    pub host: String,
    /// The TXT record.
    pub properties: HashMap<String, String>,
}

/// Announces a service until dropped.
pub struct Announcement {
    daemon: mdns_sd::ServiceDaemon,
    service: Service,
    bind: Ipv4Addr,
    port: u16,
    announced: Vec<IpAddr>,
    /// The full name it is announced under, to take that back.
    fullname: String,
}

impl Announcement {
    pub(crate) fn start(
        service: Service,
        bind: Ipv4Addr,
        port: u16,
    ) -> Result<Self, mdns_sd::Error> {
        let mut ad = Self {
            daemon: mdns_sd::ServiceDaemon::new()?,
            service,
            bind,
            port,
            announced: Vec::new(),
            fullname: String::new(),
        };
        ad.register(addresses(bind))?;
        Ok(ad)
    }

    /// Announce again if this computer's addresses have changed.
    pub fn refresh(&mut self) -> Result<(), mdns_sd::Error> {
        let now = addresses(self.bind);
        if now != self.announced {
            self.register(now)?;
        }
        Ok(())
    }

    fn register(&mut self, addresses: Vec<IpAddr>) -> Result<(), mdns_sd::Error> {
        // Only IPv4 addresses: that is what the receiver listens on.
        let info = mdns_sd::ServiceInfo::new(
            self.service.kind,
            &self.service.instance,
            &self.service.host,
            &addresses[..],
            self.port,
            Some(self.service.properties.clone()),
        )?;
        self.fullname = info.get_fullname().to_string();
        self.daemon.register(info)?;
        self.announced = addresses;
        Ok(())
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Says goodbye, so senders forget it at once.
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(std::time::Duration::from_millis(500));
        }
        let _ = self.daemon.shutdown();
    }
}
