// SPDX-License-Identifier: Apache-2.0

//! `org.bluez.Battery1` of the connected Bluetooth devices. BlueZ fills it from
//! the GATT battery service, and with what the sound server hears over the
//! hands-free profile.

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use tracing::debug;
use zbus::names::OwnedInterfaceName;
use zbus::{Connection, OwnedObjectPath, OwnedVariant};

use super::{lowest, Charge};
use crate::sink::{alsa_speakers, BLUETOOTH_PREFIX, LOCAL_PREFIX};
use crate::system_audio;

const BLUEZ: &str = "org.bluez";
const TIMEOUT: Duration = Duration::from_secs(2);

/// `GetManagedObjects`: path, interface, property.
type Objects = HashMap<OwnedObjectPath, HashMap<OwnedInterfaceName, HashMap<String, OwnedVariant>>>;

/// `Device1.Sets`: the sets a device is in, and its place in each.
type Sets = HashMap<OwnedObjectPath, HashMap<String, OwnedVariant>>;

/// By sink id.
pub(super) fn charges() -> BTreeMap<String, Charge> {
    // `GET /sinks` isn't asked: it opens every sound card.
    let found = by_address();
    if found.is_empty() {
        return BTreeMap::new();
    }
    let devices = alsa_speakers::bluealsa();
    let server = alsa_speakers::of_the_sound_server();
    let plays_on = system_audio::bluetooth_address();
    let mut charges = outputs_of(&found, &devices, &server, plays_on.as_deref());
    let one = system_audio::bluetooth_outputs().unwrap_or_default();
    charges.extend(one_by_one(&found, one.into_iter().map(|o| o.key)));
    charges
}

/// The sound server's Bluetooth outputs, which are called by what `found` has.
fn one_by_one(
    found: &BTreeMap<String, Charge>,
    keys: impl Iterator<Item = String>,
) -> BTreeMap<String, Charge> {
    keys.filter_map(|key| Some((format!("{BLUETOOTH_PREFIX}{key}"), *found.get(&key)?)))
        .collect()
}

/// `devices` are BlueALSA's, each with its address in its name. `server` are the
/// devices that go through the sound server, which plays on `plays_on`.
fn outputs_of(
    found: &BTreeMap<String, Charge>,
    devices: &[String],
    server: &[String],
    plays_on: Option<&str>,
) -> BTreeMap<String, Charge> {
    let own = devices
        .iter()
        .filter_map(|name| Some((name, address_in(name)?)));
    let shared = server.iter().filter_map(|name| Some((name, plays_on?)));
    own.chain(shared)
        .filter_map(|(name, address)| {
            let charge = found.get(&address.to_uppercase())?;
            Some((format!("{LOCAL_PREFIX}{name}"), *charge))
        })
        .collect()
}

/// `00:11:22:33:44:55` of `bluealsa:DEV=00:11:22:33:44:55,PROFILE=a2dp`.
fn address_in(name: &str) -> Option<&str> {
    let (_, rest) = name.split_once("DEV=")?;
    rest.split(',').next()
}

fn by_address() -> BTreeMap<String, Charge> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    let Ok(runtime) = runtime else {
        return BTreeMap::new();
    };
    let read = runtime.block_on(async {
        let limit = tokio::time::timeout(TIMEOUT, ask_the_system());
        limit.await.unwrap_or_else(|_| Ok(BTreeMap::new()))
    });
    read.unwrap_or_else(|e| {
        debug!("no batteries from BlueZ: {e}");
        BTreeMap::new()
    })
}

async fn ask_the_system() -> zbus::Result<BTreeMap<String, Charge>> {
    let bus = Connection::system().await?;
    const BUS: &str = "org.freedesktop.DBus";
    let path = "/org/freedesktop/DBus";
    // A question to BlueZ itself would start it.
    let runs = bus
        .call_method(Some(BUS), path, Some(BUS), "NameHasOwner", &BLUEZ)
        .await?;
    if !runs.body().deserialize::<bool>()? {
        return Ok(BTreeMap::new());
    }
    ask(&bus).await
}

async fn ask(bus: &Connection) -> zbus::Result<BTreeMap<String, Charge>> {
    const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
    let answer = bus
        .call_method(Some(BLUEZ), "/", Some(MANAGER), "GetManagedObjects", &())
        .await?;
    Ok(in_objects(&answer.body().deserialize::<Objects>()?))
}

/// The charge of each connected device, by its address in capitals, and of each
/// set of them, such as a pair of earbuds, by the name of the set.
fn in_objects(objects: &Objects) -> BTreeMap<String, Charge> {
    let mut charges = of_devices(objects);
    let mut sets: BTreeMap<String, Vec<Charge>> = BTreeMap::new();
    for device in objects.values().filter_map(|i| i.get("org.bluez.Device1")) {
        let address = device.get("Address").and_then(text);
        let Some(charge) = address.and_then(|a| charges.get(&a.to_uppercase())) else {
            continue;
        };
        let member_of: Option<Sets> = device.get("Sets").and_then(|s| {
            let sets = s.try_clone().ok()?;
            sets.try_into().ok()
        });
        let member_of = member_of.unwrap_or_default();
        for set in member_of.keys().filter_map(|s| system_audio::set_key(s)) {
            sets.entry(set).or_default().push(*charge);
        }
    }
    charges.extend(
        sets.into_iter()
            .filter_map(|(set, parts)| Some((set, lowest(parts)?))),
    );
    charges
}

fn of_devices(objects: &Objects) -> BTreeMap<String, Charge> {
    let connected = objects.iter().filter_map(|(path, interfaces)| {
        let device = interfaces.get("org.bluez.Device1")?;
        if !flag(device.get("Connected")?)? {
            return None;
        }
        Some((path.as_str(), text(device.get("Address")?)?.to_uppercase()))
    });
    connected
        .filter_map(|(device, address)| {
            // A device's own battery, and those of its parts (from BlueZ 5.87 on), which are
            // below it: "left", "right" and "case". The case plays nothing.
            let parts = objects.iter().filter_map(|(path, interfaces)| {
                let below = path.as_str().strip_prefix(device)?;
                let battery = interfaces.get("org.bluez.Battery1")?;
                let part = battery.get("Identifier").and_then(text);
                let counts = (below.is_empty() || below.starts_with('/')) && part != Some("case");
                let percent: u8 = battery.get("Percentage")?.try_into().ok()?;
                let charging = battery.get("Charging").and_then(flag);
                Charge::new(percent, charging).filter(|_| counts)
            });
            Some((address, lowest(parts)?))
        })
        .collect()
}

fn flag(value: &OwnedVariant) -> Option<bool> {
    value.try_into().ok()
}

fn text(value: &OwnedVariant) -> Option<&str> {
    value.try_into().ok()
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixStream;

    use tokio::runtime::Builder;
    use zbus::connection;
    use zbus::{interface, Guid, Variant};

    use super::*;

    const PATIO: &str = "AA:BB:CC:00:00:01";

    /// What BlueZ answers `GetManagedObjects` with.
    struct BlueZ(Vec<Object>);

    #[derive(Clone)]
    struct Object {
        path: String,
        interface: &'static str,
        properties: Vec<(&'static str, Variant<'static>)>,
    }

    type Answer = HashMap<OwnedObjectPath, HashMap<String, HashMap<String, OwnedVariant>>>;

    #[interface(name = "org.freedesktop.DBus.ObjectManager")]
    impl BlueZ {
        fn get_managed_objects(&self) -> Answer {
            let mut answer = Answer::new();
            for o in &self.0 {
                let properties = o.properties.iter();
                let properties =
                    properties.map(|(k, v)| (k.to_string(), v.try_to_owned().unwrap()));
                let path = OwnedObjectPath::try_from(o.path.as_str()).unwrap();
                let interfaces = answer.entry(path).or_default();
                interfaces.insert(o.interface.to_string(), properties.collect());
            }
            answer
        }
    }

    fn device(address: &str, connected: bool) -> Object {
        Object {
            path: path(address),
            interface: "org.bluez.Device1",
            properties: vec![
                ("Address", Variant::from(address.to_string())),
                ("Connected", Variant::from(connected)),
                ("Name", Variant::from("Patio")),
            ],
        }
    }

    fn path(address: &str) -> String {
        format!("/org/bluez/hci0/dev_{}", address.replace(':', "_"))
    }

    fn battery(path: String, percent: u8) -> Object {
        Object {
            path,
            interface: "org.bluez.Battery1",
            properties: vec![("Percentage", Variant::from(percent))],
        }
    }

    fn part(address: &str, part: &'static str, percent: u8, charging: bool) -> Object {
        let mut object = battery(format!("{}/battery_{part}", path(address)), percent);
        object.properties.push(("Identifier", Variant::from(part)));
        object
            .properties
            .push(("Charging", Variant::from(charging)));
        object
    }

    /// Over a real D-Bus connection, to a BlueZ that has `objects`.
    fn read(objects: Vec<Object>) -> BTreeMap<String, Charge> {
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let bluez = connection::Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/", BlueZ(objects))
                .build();
            let us = connection::Builder::unix_stream(ours).p2p().build();
            let (bluez, us) = tokio::try_join!(bluez, us).unwrap();
            let found = ask(&us).await.unwrap();
            drop(bluez);
            found
        })
    }

    /// `cargo test -p audio-ninja --features audio-backends real_bluez -- --ignored --nocapture`
    #[test]
    #[ignore = "needs BlueZ and a connected device with a battery"]
    fn test_real_bluez() {
        let found = by_address();
        println!("{found:?}, on {:?}", charges());
        assert!(!found.is_empty());
    }

    fn charge(percent: u8) -> Charge {
        Charge::new(percent, None).unwrap()
    }

    #[test]
    fn test_reads_the_connected_devices_that_say_it() {
        let found = read(vec![
            device(PATIO, true),
            battery(path(PATIO), 64),
            // Switched off: its last charge is old.
            device("AA:BB:CC:00:00:02", false),
            battery(path("AA:BB:CC:00:00:02"), 90),
            // Connected, without a battery that it reports.
            device("AA:BB:CC:00:00:03", true),
            // One that doesn't know.
            device("AA:BB:CC:00:00:04", true),
            battery(path("AA:BB:CC:00:00:04"), 255),
        ]);
        assert_eq!(found, BTreeMap::from([(PATIO.to_string(), charge(64))]));
    }

    #[test]
    fn test_earbuds_are_as_full_as_the_emptier_one() {
        let found = read(vec![
            device(PATIO, true),
            part(PATIO, "left", 70, false),
            part(PATIO, "right", 30, false),
            part(PATIO, "case", 10, true),
        ]);
        assert_eq!(found[PATIO], Charge::new(30, Some(false)).unwrap());
    }

    /// Each is a device of its own here, and together they are one output.
    #[test]
    fn test_a_pair_of_le_audio_earbuds() {
        const SET: &str = "/org/bluez/hci0/set_0123456789abcdef";
        let other = "AA:BB:CC:00:00:02";
        let member = |address: &str, rank: u8| {
            let rank = HashMap::from([("Rank".to_string(), Variant::from(rank))]);
            let set = zbus::ObjectPath::try_from(SET).unwrap();
            let mut device = device(address, true);
            let sets = HashMap::from([(set, rank)]);
            device.properties.push(("Sets", Variant::from(sets)));
            device
        };
        let found = read(vec![
            member(PATIO, 1),
            battery(path(PATIO), 64),
            member(other, 2),
            battery(path(other), 40),
        ]);
        let of = |key: &str| one_by_one(&found, [key.to_string()].into_iter());
        let pair = BTreeMap::from([("bluetooth:set_0123456789ab".to_string(), charge(40))]);
        assert_eq!(of("set_0123456789ab"), pair);
        let one = BTreeMap::from([(format!("bluetooth:{PATIO}"), charge(64))]);
        assert_eq!(of(PATIO), one);
        assert_eq!(of("AA:BB:CC:00:00:03"), BTreeMap::new());
    }

    #[test]
    fn test_which_outputs_have_the_battery() {
        let found = BTreeMap::from([(PATIO.to_string(), charge(64))]);
        let names = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        let bluealsa = names(&[
            "bluealsa:DEV=aa:bb:cc:00:00:01,PROFILE=a2dp",
            "bluealsa:DEV=AA:BB:CC:00:00:02,PROFILE=a2dp",
        ]);
        let server = names(&["default", "pipewire"]);
        let ids = |plays_on| -> Vec<String> {
            outputs_of(&found, &bluealsa, &server, plays_on)
                .into_keys()
                .collect()
        };
        let own = "cpal:bluealsa:DEV=aa:bb:cc:00:00:01,PROFILE=a2dp";
        assert_eq!(ids(None), [own]);
        assert_eq!(ids(Some("AA:BB:CC:00:00:02")), [own]);
        assert_eq!(ids(Some(PATIO)), [own, "cpal:default", "cpal:pipewire"]);
    }
}
