// SPDX-License-Identifier: Apache-2.0

//! The devices that Windows knows, by their ids, and what it says about them.

use windows::core::{GUID, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPROPTYPE, DEVPROP_TYPE_GUID,
};
use windows::Win32::Foundation::DEVPROPKEY;

/// The container of everything that is part of the computer itself.
pub(crate) const THE_COMPUTER: u128 = 0x00000000_0000_0000_ffff_ffffffffffff;

/// The ids of all devices that are there, such as `BTHENUM\{0000111e-…}_…`.
pub(crate) fn nodes() -> Vec<String> {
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

/// What the device is part of: the thing that one can hold.
pub(crate) fn container(node: &str) -> Option<u128> {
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

/// A property that is `N` bytes long, and its type.
pub(crate) fn property<const N: usize>(
    node: &str,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, [u8; N])> {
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

    /// Asks Windows about the devices that every computer has.
    #[test]
    fn test_asks_about_devices() {
        let nodes = nodes();
        assert!(nodes.len() > 5, "{nodes:?}");
        assert!(nodes.iter().any(|n| container(n) == Some(THE_COMPUTER)));
        assert_eq!(container("no such device"), None);
    }
}
