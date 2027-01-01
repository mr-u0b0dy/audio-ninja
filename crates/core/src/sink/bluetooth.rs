// SPDX-License-Identifier: Apache-2.0

//! Which of cpal's devices are Bluetooth ones, and which of those are LE Audio.
//!
//! macOS (transport type) and Windows (device enumerator) say so for each
//! device, matched to cpal's devices by name. Windows also lets LE Audio be
//! told from classic Bluetooth; macOS has no LE Audio. On Linux cpal sees ALSA's
//! devices: BlueALSA names its own, which are classic. Behind PipeWire and
//! PulseAudio a Bluetooth speaker is only ever `default`, `pipewire` or
//! `pulse`, whatever those play on at the moment. That is not something to go
//! by: the server's Bluetooth outputs are sinks of their own
//! (`super::sound_server`), and for the others the user has to say it
//! ([`super::OutputSettings::bluetooth`]).

use super::local::Link;

/// Looks at the system's devices once.
pub(super) struct Detector {
    found: Vec<(String, Link)>,
}

impl Detector {
    pub fn new() -> Self {
        Self {
            found: system::bluetooth_outputs(),
        }
    }

    pub fn link(&self, device_name: &str) -> Link {
        // Two with one name can't be told apart: then it is the one that is
        // later, rather than to promise too much.
        let of_it = self.found.iter().filter(|(n, _)| n == device_name);
        let links: Vec<Link> = of_it.map(|(_, link)| *link).collect();
        match links.as_slice() {
            [] if says_bluetooth(device_name) => Link::Classic,
            [] => Link::Wired,
            all if all.iter().all(|l| *l == Link::LeAudio) => Link::LeAudio,
            _ => Link::Classic,
        }
    }
}

/// Names that only Bluetooth devices have: BlueALSA's, and Windows' for the
/// call profile ("Headset (WH-1000XM4 Hands-Free AG Audio)").
fn says_bluetooth(name: &str) -> bool {
    let name = name.to_lowercase();
    ["bluetooth", "bluealsa", "bluez", "a2dp", "hands-free ag"]
        .iter()
        .any(|word| name.contains(word))
}

/// How Windows' endpoint on `bus` is connected. `has_le_audio`: the device that it
/// is part of has the services of LE Audio.
#[cfg(any(test, target_os = "windows"))]
fn windows_link(bus: &str, has_le_audio: impl FnOnce() -> bool) -> Link {
    let bus = bus.to_ascii_uppercase();
    if bus.starts_with("BTHLE") {
        Link::LeAudio
    } else if bus.starts_with("BTH") {
        // Also what a device that can do both plays over classic Bluetooth.
        Link::Classic
    } else if has_le_audio() {
        Link::LeAudio
    } else {
        Link::Wired
    }
}

/// Windows has a device node for each service of an LE device. This one is the
/// Audio Stream Control Service, which everything that plays LE Audio has.
#[cfg(any(test, target_os = "windows"))]
fn is_le_audio_service(node: &str) -> bool {
    let node = node.to_ascii_uppercase();
    node.starts_with("BTHLE") && node.contains(r"\{0000184E-0000-1000-8000-00805F9B34FB}")
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    pub fn bluetooth_outputs() -> Vec<(String, super::Link)> {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
pub(crate) use system::{aggregate_devices, bluetooth_ids};

#[cfg(target_os = "macos")]
mod system {
    //! `kAudioDevicePropertyTransportType` of every Core Audio device.

    use std::ffi::{c_char, c_void};
    use std::ptr::null;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    const fn code(c: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*c)
    }

    const SYSTEM: u32 = 1;
    const DEVICES: u32 = code(b"dev#");
    const TRANSPORT: u32 = code(b"tran");
    /// The name cpal reads, with the scope it uses.
    const NAME: u32 = code(b"lnam");
    const UID: u32 = code(b"uid ");
    const GLOBAL: u32 = code(b"glob");
    const OUTPUT: u32 = code(b"outp");
    const AGGREGATE: u32 = code(b"grup");
    const BLUETOOTH: u32 = code(b"blue");
    /// Hearing aids made for Apple's devices, for one. Not LE Audio, which macOS
    /// doesn't have (as of macOS 26).
    const BLUETOOTH_LE: u32 = code(b"blea");
    const UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreAudio", kind = "framework")]
    extern "C" {
        fn AudioObjectGetPropertyDataSize(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
        ) -> i32;
        fn AudioObjectGetPropertyData(
            object: u32,
            address: *const Address,
            qualifier_size: u32,
            qualifier: *const c_void,
            size: *mut u32,
            data: *mut c_void,
        ) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFStringGetCString(
            string: *const c_void,
            buffer: *mut c_char,
            size: isize,
            encoding: u32,
        ) -> u8;
        fn CFRelease(object: *const c_void);
    }

    fn bluetooth_devices() -> impl Iterator<Item = u32> {
        devices().into_iter().filter(|&d| {
            let transport = read(d, TRANSPORT, GLOBAL, 0u32);
            matches!(transport, Some(BLUETOOTH | BLUETOOTH_LE))
        })
    }

    pub fn bluetooth_outputs() -> Vec<(String, super::Link)> {
        let names = bluetooth_devices().filter_map(name);
        names.map(|n| (n, super::Link::Classic)).collect()
    }

    /// The name and the id of each, for example `AA-BB-CC-DD-EE-FF:output`. A
    /// headset is two devices, one of them a microphone with the same name.
    pub fn bluetooth_ids() -> Vec<(String, String)> {
        bluetooth_devices()
            .filter_map(|d| Some((name(d)?, text(d, UID, GLOBAL)?)))
            .collect()
    }

    /// Devices made of others, in Audio MIDI Setup.
    pub fn aggregate_devices() -> Vec<String> {
        devices()
            .into_iter()
            .filter(|&d| read(d, TRANSPORT, GLOBAL, 0u32) == Some(AGGREGATE))
            .filter_map(name)
            .collect()
    }

    /// Read a property of the same size as `value`.
    fn read<T: Copy>(object: u32, selector: u32, scope: u32, mut value: T) -> Option<T> {
        let address = Address {
            selector,
            scope,
            element: 0,
        };
        let mut size = size_of::<T>() as u32;
        // SAFETY: Core Audio writes at most `size` bytes to `value`, which is
        // that big; the callers use types the property is documented to have.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                &address,
                0,
                null(),
                &mut size,
                (&mut value as *mut T).cast(),
            )
        };
        (status == 0 && size as usize == size_of::<T>()).then_some(value)
    }

    fn devices() -> Vec<u32> {
        let address = Address {
            selector: DEVICES,
            scope: GLOBAL,
            element: 0,
        };
        let mut size = 0u32;
        // SAFETY: only writes `size`.
        let status =
            unsafe { AudioObjectGetPropertyDataSize(SYSTEM, &address, 0, null(), &mut size) };
        if status != 0 {
            return Vec::new();
        }
        let mut ids = vec![0u32; size as usize / size_of::<u32>()];
        size = (ids.len() * size_of::<u32>()) as u32;
        // SAFETY: `ids` holds `size` bytes; fewer may be written if a device
        // went away in between.
        let status = unsafe {
            AudioObjectGetPropertyData(
                SYSTEM,
                &address,
                0,
                null(),
                &mut size,
                ids.as_mut_ptr().cast(),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        ids.truncate(size as usize / size_of::<u32>());
        ids
    }

    fn name(device: u32) -> Option<String> {
        text(device, NAME, OUTPUT)
    }

    fn text(device: u32, selector: u32, scope: u32) -> Option<String> {
        let string = read(device, selector, scope, null::<c_void>())?;
        if string.is_null() {
            return None;
        }
        let mut buffer = [0u8; 512];
        // SAFETY: `string` is a CFString this call owns (released once here),
        // and CFStringGetCString writes a terminated string of at most the
        // given size.
        let ok = unsafe {
            let ok = CFStringGetCString(
                string,
                buffer.as_mut_ptr().cast(),
                buffer.len() as isize,
                UTF8,
            );
            CFRelease(string);
            ok
        };
        let end = buffer.iter().position(|&b| b == 0)?;
        (ok != 0).then(|| String::from_utf8_lossy(&buffer[..end]).into_owned())
    }
}

#[cfg(target_os = "windows")]
pub(crate) use system::bluetooth_ids;

#[cfg(target_os = "windows")]
mod system {
    //! `DEVPKEY_Device_EnumeratorName` of every render endpoint: `BTHENUM`,
    //! `BTHHFENUM` or another `BTH…` for Bluetooth, `HDAUDIO` or `USB` for others.
    //! The endpoint of an LE Audio device can come from the driver of the
    //! computer's own sound chip, which carries the audio to the radio. What it
    //! belongs to ([`container`]) tells then.

    use crate::windows_devices::{container, nodes, THE_COMPUTER};
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_EnumeratorName, DEVPKEY_Device_FriendlyName,
    };
    use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
    use windows::Win32::Media::Audio::{
        eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_APARTMENTTHREADED, STGM_READ,
    };

    pub fn bluetooth_outputs() -> Vec<(String, super::Link)> {
        let found = bluetooth_endpoints().into_iter();
        found.map(|(name, _, link)| (name, link)).collect()
    }

    /// The name of each Bluetooth endpoint, and the id that Windows has for it.
    pub fn bluetooth_ids() -> Vec<(String, String)> {
        let found = bluetooth_endpoints().into_iter();
        found.map(|(name, id, _)| (name, id)).collect()
    }

    fn bluetooth_endpoints() -> Vec<(String, String, super::Link)> {
        let all = all_endpoints();
        if all.is_empty() {
            return Vec::new();
        }
        let le_audio: Vec<u128> = nodes()
            .iter()
            .filter(|node| super::is_le_audio_service(node))
            .filter_map(|node| container(node))
            .filter(|c| *c != THE_COMPUTER)
            .collect();
        all.into_iter()
            .filter_map(|(name, id, bus)| {
                let part_of = || container(&format!(r"SWD\MMDEVAPI\{id}"));
                let has_le_audio = || part_of().is_some_and(|c| le_audio.contains(&c));
                let link = super::windows_link(&bus, has_le_audio);
                (link != super::Link::Wired).then_some((name, id, link))
            })
            .collect()
    }

    /// The name, the id and the bus of each.
    fn all_endpoints() -> Vec<(String, String, String)> {
        // SAFETY: COM is initialised on this thread for the calls between
        // (as cpal does; an apartment of another kind is fine too), and every
        // successful initialisation is undone.
        unsafe {
            let initialised = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let names = endpoints().unwrap_or_default();
            if initialised {
                CoUninitialize();
            }
            names
        }
    }

    /// # Safety
    /// COM must be initialised on this thread.
    unsafe fn endpoints() -> windows::core::Result<Vec<(String, String, String)>> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let endpoints = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut names = Vec::new();
        for i in 0..endpoints.GetCount()? {
            let device = endpoints.Item(i)?;
            let bus = text(&device, &DEVPKEY_Device_EnumeratorName).unwrap_or_default();
            let Ok(name) = text(&device, &DEVPKEY_Device_FriendlyName) else {
                continue;
            };
            names.push((name, id(&device)?, bus));
        }
        Ok(names)
    }

    /// # Safety
    /// COM must be initialised on this thread.
    unsafe fn id(device: &IMMDevice) -> windows::core::Result<String> {
        let id = device.GetId()?;
        let text = id.to_string();
        CoTaskMemFree(Some(id.as_ptr().cast()));
        Ok(text?)
    }

    /// # Safety
    /// COM must be initialised on this thread.
    unsafe fn text(device: &IMMDevice, key: &DEVPROPKEY) -> windows::core::Result<String> {
        let key = PROPERTYKEY {
            fmtid: key.fmtid,
            pid: key.pid,
        };
        let value = device.OpenPropertyStore(STGM_READ)?.GetValue(&key)?;
        Ok(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_names_that_say_bluetooth() {
        for name in [
            "bluealsa:DEV=00:11:22:33:44:55,PROFILE=a2dp",
            "Headset (WH-1000XM4 Hands-Free AG Audio)",
            "Bluetooth Speaker",
        ] {
            assert!(says_bluetooth(name), "{name}");
        }
        for name in [
            "default",
            "pipewire",
            "hw:CARD=PCH,DEV=0",
            "MacBook Speakers",
        ] {
            assert!(!says_bluetooth(name), "{name}");
        }
    }

    #[test]
    fn test_le_audio_on_windows() {
        let link = |bus, has_le_audio| windows_link(bus, || has_le_audio);
        assert_eq!(link("HDAUDIO", false), Link::Wired);
        assert_eq!(link("BTHENUM", false), Link::Classic);
        assert_eq!(link("BTHLEDevice", true), Link::LeAudio);
        // The sound chip's driver plays for the headphones.
        assert_eq!(link("INTELAUDIO", true), Link::LeAudio);
        // They can do both, and play over classic Bluetooth now.
        assert_eq!(link("BTHENUM", true), Link::Classic);

        let node = |service| format!(r"BTHLEDEVICE\{{{service}}}_AABBCCDDEEFF\8&1&0&0016");
        for (node, expected) in [
            (node("0000184e-0000-1000-8000-00805f9b34fb"), true),
            (node("0000180f-0000-1000-8000-00805f9b34fb"), false),
            (r"BTHLE\DEV_AABBCCDDEEFF\8&1&0".to_string(), false),
            (r"SWD\MMDEVAPI\{0.0.0.00000000}".to_string(), false),
        ] {
            assert_eq!(is_le_audio_service(&node), expected, "{node}");
        }
    }

    #[test]
    fn test_devices_by_their_names() {
        let found = [
            ("Patio", Link::LeAudio),
            ("Den", Link::Classic),
            ("Twin", Link::LeAudio),
            ("Twin", Link::Classic),
        ];
        let found = Detector {
            found: found.map(|(name, link)| (name.to_string(), link)).to_vec(),
        };
        assert_eq!(found.link("Patio"), Link::LeAudio);
        assert_eq!(found.link("Den"), Link::Classic);
        assert_eq!(found.link("Twin"), Link::Classic);
        assert_eq!(found.link("default"), Link::Wired);
        assert_eq!(found.link("Bluetooth Speaker"), Link::Classic);
    }

    /// Runs the system calls; build machines have no Bluetooth speaker.
    #[test]
    fn test_asking_the_system_does_not_fail() {
        let detector = Detector::new();
        assert_eq!(detector.link("no such device"), Link::Wired);
        assert!(detector.found.iter().all(|(n, _)| !n.is_empty()));
    }
}
