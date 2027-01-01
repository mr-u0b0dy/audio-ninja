// SPDX-License-Identifier: Apache-2.0

//! The battery that Windows shows beside a Bluetooth device in its settings. It
//! gets it over the hands-free profile, or from the GATT battery service of an
//! LE device.
//!
//! Windows keeps it with one of the several device nodes that a speaker is made
//! of. All of them, and the audio endpoint, say that they are in the same
//! container, which stands for the thing one can hold.

use std::collections::BTreeMap;

use windows::core::GUID;
use windows::Win32::Devices::Properties::DEVPROP_TYPE_BYTE;
use windows::Win32::Foundation::DEVPROPKEY;

use super::Charge;
use crate::sink::{bluetooth, LOCAL_PREFIX};
use crate::windows_devices::{container, nodes, property, THE_COMPUTER};

/// In no header of Windows, but what its settings show: a byte, in percent.
const BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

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

fn battery(node: &str) -> Option<u8> {
    let (kind, [percent]) = property::<1>(node, &BATTERY)?;
    (kind == DEVPROP_TYPE_BYTE).then_some(percent)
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
        assert!(nodes().iter().all(|n| battery(n).is_none_or(|p| p <= 100)));
    }
}
