// SPDX-License-Identifier: Apache-2.0

//! The battery that Windows shows beside a Bluetooth device in its settings. It
//! gets it over the hands-free profile, or from the GATT battery service of an
//! LE device.
//!
//! Windows keeps it with one of the several device nodes that a speaker is made
//! of. All of them, and the audio endpoint, say that they are in the same
//! container, which stands for the thing one can hold.

use std::collections::BTreeMap;

use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPROPTYPE, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID,
};
use windows::Win32::Foundation::DEVPROPKEY;

use super::Charge;
use crate::sink::{bluetooth, LOCAL_PREFIX};

/// In no header of Windows, but what its settings show: a byte, in percent.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
/// The container of everything that is part of the computer itself.
const THE_COMPUTER: u128 = 0x00000000_0000_0000_ffff_ffffffffffff;

/// By sink id.
pub(super) fn charges() -> BTreeMap<String, Charge> {
    let endpoints = bluetooth::bluetooth_ids();
    if endpoints.is_empty() {
        return BTreeMap::new();
    }
    let outputs: Vec<_> = endpoints
        .into_iter()
        .filter_map(|(name, id)| Some((name, container(&format!(r"SWD\MMDEVAPI\{id}"))?)))
        .collect();
    let batteries: Vec<_> = nodes()
        .into_iter()
        .filter(|id| id.to_ascii_uppercase().starts_with("BTH"))
        .filter_map(|id| Some((container(&id)?, battery(&id)?)))
        .collect();
    outputs_of(&batteries, &outputs)
}

/// The batteries by container, and the outputs with theirs.
fn outputs_of(batteries: &[(u128, u8)], outputs: &[(String, u128)]) -> BTreeMap<String, Charge> {
    // Two speakers with one name can't be told apart by it.
    let alone = |name: &str, container: u128| {
        let same = outputs.iter().filter(|(n, _)| n == name);
        same.into_iter().all(|(_, c)| *c == container)
    };
    outputs
        .iter()
        .filter(|(name, container)| *container != THE_COMPUTER && alone(name, *container))
        .filter_map(|(name, container)| {
            let (_, percent) = batteries.iter().find(|(c, _)| c == container)?;
            let charge = Charge::new(*percent, None)?;
            Some((format!("{LOCAL_PREFIX}{name}"), charge))
        })
        .collect()
}

/// The ids of all devices that are there, such as `BTHENUM\{0000111e-…}_…`.
fn nodes() -> Vec<String> {
    let mut size = 0;
    // SAFETY: writes only `size`; no filter string goes with this flag.
    let asked = unsafe {
        CM_Get_Device_ID_List_SizeW(&mut size, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT)
    };
    if asked != CR_SUCCESS {
        return Vec::new();
    }
    // A device may come in between.
    let mut list = vec![0u16; size as usize + 1024];
    // SAFETY: the slice brings its length.
    let asked =
        unsafe { CM_Get_Device_ID_ListW(PCWSTR::null(), &mut list, CM_GETIDLIST_FILTER_PRESENT) };
    if asked != CR_SUCCESS {
        return Vec::new();
    }
    let ids = list.split(|&c| c == 0).filter(|id| !id.is_empty());
    ids.map(String::from_utf16_lossy).collect()
}

fn container(node: &str) -> Option<u128> {
    let (kind, bytes) = property::<16>(node, &DEVPKEY_Device_ContainerId)?;
    // A GUID's first three fields are numbers in this computer's order.
    let [a, b, c, d, e, f, g, h, rest @ ..] = bytes;
    let guid = GUID::from_values(
        u32::from_ne_bytes([a, b, c, d]),
        u16::from_ne_bytes([e, f]),
        u16::from_ne_bytes([g, h]),
        rest,
    );
    (kind == DEVPROP_TYPE_GUID).then_some(guid.to_u128())
}

fn battery(node: &str) -> Option<u8> {
    let (kind, [percent]) = property::<1>(node, &BATTERY)?;
    (kind == DEVPROP_TYPE_BYTE).then_some(percent)
}

/// A property that is `N` bytes long, and its type.
fn property<const N: usize>(node: &str, key: &DEVPROPKEY) -> Option<(DEVPROPTYPE, [u8; N])> {
    let id = HSTRING::from(node);
    let mut found = 0;
    // SAFETY: `id` ends with a zero, and only `found` is written.
    let asked = unsafe { CM_Locate_DevNodeW(&mut found, &id, CM_LOCATE_DEVNODE_NORMAL) };
    if asked != CR_SUCCESS {
        return None;
    }
    let mut kind = DEVPROPTYPE::default();
    let mut value = [0u8; N];
    let mut size = N as u32;
    // SAFETY: at most `size` bytes are written to `value`, which has as many.
    let asked = unsafe {
        let buffer = Some(value.as_mut_ptr());
        CM_Get_DevNode_PropertyW(found, key, &mut kind, buffer, &mut size, 0)
    };
    (asked == CR_SUCCESS && size as usize == N).then_some((kind, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_finds_outputs_by_their_container() {
        let outputs = [
            ("Headphones (Patio)", 1),
            ("Headset (Patio Hands-Free)", 1),
            ("Headphones (Den)", 2),
            ("Headphones (Odd)", 3),
            ("Speakers (Twin)", 4),
            ("Speakers (Twin)", 5),
            ("Speakers (Built in)", THE_COMPUTER),
        ]
        .map(|(name, container)| (name.to_string(), container));
        let batteries = [(1, 64), (3, 255), (4, 80), (5, 10), (THE_COMPUTER, 50)];
        let found = outputs_of(&batteries, &outputs).into_iter();
        let found: Vec<_> = found.map(|(id, charge)| (id, charge.percent)).collect();
        let expected = [
            ("cpal:Headphones (Patio)", 64),
            ("cpal:Headset (Patio Hands-Free)", 64),
        ];
        assert_eq!(found, expected.map(|(id, p)| (id.to_string(), p)));
    }

    /// Asks Windows about the devices that every computer has.
    #[test]
    fn test_reads_the_properties_of_devices() {
        let nodes = nodes();
        assert!(nodes.len() > 5, "{nodes:?}");
        assert!(nodes.iter().any(|n| container(n) == Some(THE_COMPUTER)));
        assert!(nodes.iter().all(|n| battery(n).is_none_or(|p| p <= 100)));
        assert_eq!(container("no such device"), None);
    }
}
