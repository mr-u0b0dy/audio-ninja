// SPDX-License-Identifier: Apache-2.0

//! Which audio devices are Bluetooth ones.
//!
//! macOS (transport type) and Windows (device enumerator) say so for each
//! device, matched to cpal's devices by name. On Linux cpal sees ALSA's
//! devices: BlueALSA names its own, but behind PipeWire and PulseAudio a
//! Bluetooth speaker is only ever `default`, `pipewire` or `pulse`, whatever
//! those play on at the moment. That is not something to go by, so the user
//! has to say it ([`super::OutputSettings::bluetooth`]).

/// Looks at the system's devices once.
pub(super) struct Detector {
    names: Vec<String>,
}

impl Detector {
    pub fn new() -> Self {
        Self {
            names: system::bluetooth_outputs(),
        }
    }

    pub fn is_bluetooth(&self, device_name: &str) -> bool {
        self.names.iter().any(|n| n == device_name) || says_bluetooth(device_name)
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

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod system {
    pub fn bluetooth_outputs() -> Vec<String> {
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

    pub fn bluetooth_outputs() -> Vec<String> {
        bluetooth_devices().filter_map(name).collect()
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

    pub fn bluetooth_outputs() -> Vec<String> {
        bluetooth_ids().into_iter().map(|(name, _)| name).collect()
    }

    /// The name of each endpoint, and the id that Windows has for it.
    pub fn bluetooth_ids() -> Vec<(String, String)> {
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
    unsafe fn endpoints() -> windows::core::Result<Vec<(String, String)>> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let endpoints = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut names = Vec::new();
        for i in 0..endpoints.GetCount()? {
            let device = endpoints.Item(i)?;
            let bus = text(&device, &DEVPKEY_Device_EnumeratorName);
            if bus.is_ok_and(|b| b.to_ascii_uppercase().starts_with("BTH")) {
                let Ok(name) = text(&device, &DEVPKEY_Device_FriendlyName) else {
                    continue;
                };
                names.push((name, id(&device)?));
            }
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

    /// Runs the system calls; build machines have no Bluetooth speaker.
    #[test]
    fn test_asking_the_system_does_not_fail() {
        let found = Detector::new();
        assert!(!found.is_bluetooth("no such device"));
        assert!(found.names.iter().all(|n| !n.is_empty()));
    }
}
