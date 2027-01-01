// SPDX-License-Identifier: Apache-2.0

//! What BlueZ does for a broadcast: it knows which adapter can, and announces
//! the name. The kernel puts PipeWire's part of the announcement in the same
//! advertisement, so this has to be there before anything plays.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Notify;
use zbus::names::OwnedInterfaceName;
use zbus::{Connection, ObjectPath, OwnedObjectPath, OwnedVariant, Variant};

use super::{Broadcast, Quality};

const BLUEZ: &str = "org.bluez";
const MANAGER: &str = "org.bluez.LEAdvertisingManager1";
/// Where our advertisement is on the bus.
const PATH: &str = "/io/github/mr_u0b0dy/audioninja/auracast";
/// "Broadcast Audio Announcement Service": an adapter that has it can broadcast.
const CAN_BROADCAST: &str = "00001852-0000-1000-8000-00805f9b34fb";
/// "Public Broadcast Announcement Service".
const PUBLIC: &str = "00001856-0000-1000-8000-00805f9b34fb";
/// The advertising data type "Broadcast Name".
const BROADCAST_NAME: u8 = 0x30;
/// The appearance "Broadcasting Device" of an audio source.
const APPEARANCE: u16 = 0x0885;

/// `GetManagedObjects`: path, interface, property.
type Objects = HashMap<OwnedObjectPath, HashMap<OwnedInterfaceName, HashMap<String, OwnedVariant>>>;

/// BlueZ's advertisement with the public part of a broadcast.
#[derive(Clone)]
struct Announcement {
    name: String,
    /// "Public Broadcast Announcement features", and no metadata.
    public: Vec<u8>,
    over: Arc<Notify>,
}

impl Announcement {
    fn of(broadcast: &Broadcast) -> Self {
        let quality = match broadcast.quality {
            Quality::Standard => 1 << 1,
            Quality::High => 1 << 2,
        };
        let encrypted = u8::from(broadcast.code.is_some());
        Self {
            name: broadcast.name.clone(),
            public: vec![quality | encrypted, 0],
            over: Arc::default(),
        }
    }
}

#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Announcement {
    /// Nobody connects to a broadcast.
    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "broadcast"
    }

    #[zbus(property)]
    fn service_data(&self) -> HashMap<String, Variant<'_>> {
        HashMap::from([(PUBLIC.into(), Variant::from(self.public.clone()))])
    }

    #[zbus(property)]
    fn data(&self) -> HashMap<u8, Variant<'_>> {
        let name = self.name.clone().into_bytes();
        HashMap::from([(BROADCAST_NAME, Variant::from(name))])
    }

    #[zbus(property)]
    fn appearance(&self) -> u16 {
        APPEARANCE
    }

    /// The kernel removes the advertisement together with the broadcast.
    fn release(&self) {
        self.over.notify_one();
    }
}

/// BlueZ, and the adapter that broadcasts.
pub(super) struct Bluez {
    bus: Connection,
    /// Another one means that BlueZ was started again and forgot us.
    owner: String,
    /// `/org/bluez/hci0`.
    pub adapter: String,
    over: Arc<Notify>,
}

impl Bluez {
    pub async fn find(bus: &Connection) -> Result<Self, String> {
        let owner = owner(bus).await;
        let owner = owner.ok_or("Bluetooth isn't running on this computer.")?;
        const MANAGER: &str = "org.freedesktop.DBus.ObjectManager";
        let answer = bus
            .call_method(Some(BLUEZ), "/", Some(MANAGER), "GetManagedObjects", &())
            .await
            .map_err(|e| format!("Bluetooth doesn't answer: {e}"))?;
        let body = answer.body();
        let objects: Objects = body.deserialize().map_err(|e| e.to_string())?;
        Ok(Self {
            adapter: adapter_in(&objects)?,
            bus: bus.clone(),
            owner,
            over: Arc::default(),
        })
    }

    pub async fn is_gone(&self) -> bool {
        owner(&self.bus).await.as_ref() != Some(&self.owner)
    }

    pub async fn announce(&mut self, broadcast: &Broadcast) -> Result<(), String> {
        let failed = |e: zbus::Error| format!("Bluetooth doesn't announce the broadcast: {e}");
        let objects = self.bus.object_server();
        let _ = objects.remove::<Announcement, _>(PATH).await;
        let announcement = Announcement::of(broadcast);
        self.over = announcement.over.clone();
        objects.at(PATH, announcement).await.map_err(failed)?;
        let path = ObjectPath::try_from(PATH).map_err(|e| e.to_string())?;
        let options: HashMap<&str, Variant<'_>> = HashMap::new();
        self.bus
            .call_method(
                Some(BLUEZ),
                self.adapter.as_str(),
                Some(MANAGER),
                "RegisterAdvertisement",
                &(path, options),
            )
            .await
            .map_err(failed)?;
        Ok(())
    }
}

impl Bluez {
    /// When the broadcast that was announced has ended.
    pub async fn over(&self) {
        self.over.notified().await;
    }

    /// Switch the adapter off and on, which ends everything on it. Its devices
    /// connect again.
    pub async fn start_again(&self) -> zbus::Result<()> {
        const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
        for on in [false, true] {
            let adapter = self.adapter.as_str();
            let what = ("org.bluez.Adapter1", "Powered", Variant::from(on));
            self.bus
                .call_method(Some(BLUEZ), adapter, Some(PROPERTIES), "Set", &what)
                .await?;
        }
        Ok(())
    }
}

async fn owner(bus: &Connection) -> Option<String> {
    const BUS: &str = "org.freedesktop.DBus";
    let path = "/org/freedesktop/DBus";
    let answer = bus
        .call_method(Some(BUS), path, Some(BUS), "GetNameOwner", &BLUEZ)
        .await;
    answer.ok()?.body().deserialize().ok()
}

/// The first adapter that can broadcast and is on.
fn adapter_in(objects: &Objects) -> Result<String, String> {
    let property = |path: &OwnedObjectPath, interface: &str, name: &str| {
        let interfaces = objects.get(path)?;
        let (_, properties) = interfaces.iter().find(|(i, _)| i.as_str() == interface)?;
        properties.get(name)?.try_to_owned().ok()
    };
    let mut adapters: Vec<&OwnedObjectPath> = objects
        .iter()
        .filter(|(_, interfaces)| {
            interfaces
                .keys()
                .any(|i| i.as_str() == "org.bluez.Adapter1")
        })
        .map(|(path, _)| path)
        .collect();
    adapters.sort_unstable_by_key(|p| p.as_str());
    if adapters.is_empty() {
        return Err("This computer has no Bluetooth adapter.".into());
    }
    adapters.retain(|path| {
        let services = property(path, "org.bluez.Media1", "SupportedUUIDs");
        let services = services.and_then(|s| Vec::<String>::try_from(s).ok());
        let can = |s: &String| s.eq_ignore_ascii_case(CAN_BROADCAST);
        services.is_some_and(|s| s.iter().any(can))
    });
    if adapters.is_empty() {
        return Err("No Bluetooth adapter of this computer can broadcast. It needs one for                     Auracast, and LE Audio turned on in the system."
            .into());
    }
    let on = |path: &&&OwnedObjectPath| {
        let powered = property(path, "org.bluez.Adapter1", "Powered");
        powered.and_then(|p| bool::try_from(p).ok()) == Some(true)
    };
    let adapter = adapters.iter().find(on);
    adapter
        .map(|path| path.to_string())
        .ok_or_else(|| "Bluetooth is off.".into())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::os::unix::net::UnixStream;
    use std::sync::Mutex;

    use tokio::runtime::Builder;
    use zbus::{connection, interface, Guid};

    use super::*;

    fn adapter(path: &str, services: &[&str], powered: bool) -> (OwnedObjectPath, Interfaces) {
        let services: Vec<String> = services.iter().map(|s| s.to_string()).collect();
        let one = |name: &str, key: &str, value: Variant<'_>| {
            let name = OwnedInterfaceName::try_from(name).unwrap();
            let value = value.try_to_owned().unwrap();
            (name, HashMap::from([(key.to_string(), value)]))
        };
        let interfaces = HashMap::from([
            one("org.bluez.Adapter1", "Powered", Variant::from(powered)),
            one(
                "org.bluez.Media1",
                "SupportedUUIDs",
                Variant::from(services),
            ),
        ]);
        (OwnedObjectPath::try_from(path).unwrap(), interfaces)
    }

    type Interfaces = HashMap<OwnedInterfaceName, HashMap<String, OwnedVariant>>;
    const CLASSIC: &str = "0000110b-0000-1000-8000-00805f9b34fb";

    #[test]
    fn test_takes_the_first_adapter_that_can_and_is_on() {
        let find = |adapters: Vec<_>| adapter_in(&adapters.into_iter().collect());
        let problem = |adapters| find(adapters).unwrap_err();
        assert!(problem(vec![]).contains("no Bluetooth adapter"));
        let old = || adapter("/org/bluez/hci0", &[CLASSIC], true);
        assert!(problem(vec![old()]).contains("can broadcast"));
        let off = || adapter("/org/bluez/hci1", &[CLASSIC, CAN_BROADCAST], false);
        assert_eq!(problem(vec![old(), off()]), "Bluetooth is off.");
        let on = |path| adapter(path, &[CAN_BROADCAST], true);
        let all = vec![on("/org/bluez/hci3"), old(), off(), on("/org/bluez/hci2")];
        assert_eq!(find(all), Ok("/org/bluez/hci2".into()));
    }

    /// Reads an advertisement as BlueZ does when it is registered.
    struct Advertising(Arc<Mutex<BTreeMap<String, OwnedVariant>>>);

    #[interface(name = "org.bluez.LEAdvertisingManager1")]
    impl Advertising {
        async fn register_advertisement(
            &self,
            path: OwnedObjectPath,
            _options: HashMap<String, OwnedVariant>,
            #[zbus(connection)] bus: &Connection,
        ) {
            const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
            let what = "org.bluez.LEAdvertisement1";
            let answer = bus
                .call_method(None::<&str>, &path, Some(PROPERTIES), "GetAll", &what)
                .await
                .unwrap();
            *self.0.lock().unwrap() = answer.body().deserialize().unwrap();
        }
    }

    fn announced(broadcast: &Broadcast) -> BTreeMap<String, OwnedVariant> {
        let heard = Arc::default();
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        runtime.block_on(async {
            let (ours, theirs) = UnixStream::pair().unwrap();
            let bluez = connection::Builder::unix_stream(theirs)
                .server(Guid::generate())
                .p2p()
                .serve_at("/org/bluez/hci0", Advertising(Arc::clone(&heard)))
                .build();
            let us = connection::Builder::unix_stream(ours).p2p().build();
            let (bluez, us) = tokio::try_join!(bluez, us).unwrap();
            let mut us = Bluez {
                over: Arc::default(),
                bus: us,
                owner: String::new(),
                adapter: "/org/bluez/hci0".into(),
            };
            us.announce(broadcast).await.unwrap();
            drop(bluez);
        });
        let heard = heard.lock().unwrap();
        heard.clone()
    }

    #[test]
    fn test_what_is_announced() {
        let broadcast = Broadcast {
            name: "Café".into(),
            code: Some("Quiet please".into()),
            quality: Quality::High,
        };
        let said = announced(&broadcast);
        let bytes = |key: &str| format!("{:?}", said[key]);
        assert!(bytes("Type").contains("broadcast"));
        assert!(!format!("{said:?}").contains("Quiet"));
        let data: HashMap<u8, OwnedVariant> = said["Data"].clone().try_into().unwrap();
        let name: Vec<u8> = data[&0x30].clone().try_into().unwrap();
        assert_eq!(name, "Café".as_bytes());
        let features = |said: &BTreeMap<String, OwnedVariant>| -> Vec<u8> {
            let data = said["ServiceData"].clone();
            let data: HashMap<String, OwnedVariant> = data.try_into().unwrap();
            data[PUBLIC].clone().try_into().unwrap()
        };
        assert_eq!(features(&said), [0b101, 0], "encrypted, high quality");
        let open = Broadcast {
            code: None,
            quality: Quality::Standard,
            ..broadcast
        };
        assert_eq!(features(&announced(&open)), [0b010, 0]);
    }
}
