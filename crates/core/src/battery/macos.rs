// SPDX-License-Identifier: Apache-2.0

//! `system_profiler SPBluetoothDataType`: what the Mac knows of its Bluetooth
//! devices. It lists the charge of Apple's and Beats' devices, and of some others.
//! macOS has no public function for it.

use std::collections::BTreeMap;
use std::process::Command;

use serde_json::Value;
use tracing::debug;

use super::{lowest, Charge};
use crate::sink::{bluetooth, LOCAL_PREFIX};

/// By sink id.
pub(super) fn charges() -> BTreeMap<String, Charge> {
    let outputs = bluetooth::bluetooth_ids();
    if outputs.is_empty() {
        return BTreeMap::new();
    }
    let answer = Command::new("/usr/sbin/system_profiler")
        .args(["SPBluetoothDataType", "-json", "-timeout", "10"])
        .output();
    let list = answer
        .map_err(|e| e.to_string())
        .and_then(|a| serde_json::from_slice::<Value>(&a.stdout).map_err(|e| e.to_string()));
    match list {
        Ok(list) => outputs_of(&in_list(&list), &outputs),
        Err(e) => {
            debug!("no batteries from system_profiler: {e}");
            BTreeMap::new()
        }
    }
}

/// `outputs`: the name and Core Audio's id of each.
fn outputs_of(
    found: &BTreeMap<String, Charge>,
    outputs: &[(String, String)],
) -> BTreeMap<String, Charge> {
    // Two speakers with one name can't be told apart by it.
    let address = |uid: &str| uid.split(':').next().map(plain);
    let alone = |name: &str, uid: &str| {
        let same = outputs.iter().filter(|(n, _)| n == name);
        same.into_iter().all(|(_, u)| address(u) == address(uid))
    };
    outputs
        .iter()
        .filter(|(name, uid)| alone(name, uid))
        .filter_map(|(name, uid)| {
            let charge = found.get(&address(uid)?)?;
            Some((format!("{LOCAL_PREFIX}{name}"), *charge))
        })
        .collect()
}

/// `AABBCCDDEEFF`, however the address was written.
fn plain(address: &str) -> String {
    let hex = address.chars().filter(char::is_ascii_hexdigit);
    hex.collect::<String>().to_ascii_uppercase()
}

/// The charge of each connected device, by its plain address.
fn in_list(list: &Value) -> BTreeMap<String, Charge> {
    let sections = list["SPBluetoothDataType"].as_array().into_iter().flatten();
    let connected = sections
        .filter_map(|s| s["device_connected"].as_array())
        .flatten();
    // Each is an object with one field, called like the device.
    let devices = connected
        .filter_map(Value::as_object)
        .flat_map(|d| d.values());
    devices
        .filter_map(|device| {
            // "58%". The case of earbuds has one too, and plays nothing.
            let parts = ["Main", "Left", "Right"].iter().filter_map(|part| {
                let level = device[format!("device_batteryLevel{part}")].as_str()?;
                let percent: u8 = level.trim().trim_end_matches('%').trim().parse().ok()?;
                Charge::new(percent, None)
            });
            let address = plain(device["device_address"].as_str()?);
            Some((address, lowest(parts)?))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the form that macOS 12 and later print.
    const LIST: &str = r#"{ "SPBluetoothDataType": [ {
        "controller_properties": { "controller_state": "attrib_on" },
        "device_connected": [
            { "Earbuds": {
                "device_address": "AA:BB:CC:00:00:01",
                "device_batteryLevelCase": "5%",
                "device_batteryLevelLeft": "100%",
                "device_batteryLevelRight": "84%",
                "device_minorType": "Headphones" } },
            { "Patio": {
                "device_address": "AA:BB:CC:00:00:02",
                "device_batteryLevelMain": "20 %" } },
            { "Den": { "device_address": "AA:BB:CC:00:00:03" } }
        ],
        "device_not_connected": [
            { "Attic": {
                "device_address": "AA:BB:CC:00:00:04",
                "device_batteryLevelMain": "70%" } }
        ]
    } ] }"#;

    fn ids(outputs: &[(&str, &str)]) -> Vec<(String, u8)> {
        let outputs: Vec<_> = outputs
            .iter()
            .map(|(name, uid)| (name.to_string(), uid.to_string()))
            .collect();
        let found = in_list(&serde_json::from_str(LIST).unwrap());
        let found = outputs_of(&found, &outputs).into_iter();
        found.map(|(id, charge)| (id, charge.percent)).collect()
    }

    #[test]
    fn test_finds_outputs_by_their_address() {
        let found = ids(&[
            ("My earbuds", "AA-BB-CC-00-00-01:output"),
            ("My earbuds", "AA-BB-CC-00-00-01:input"),
            ("Patio", "aa-bb-cc-00-00-02:output"),
            ("Den", "AA-BB-CC-00-00-03:output"),
            ("Attic", "AA-BB-CC-00-00-04:output"),
        ]);
        let expected = [("cpal:My earbuds", 84), ("cpal:Patio", 20)];
        assert_eq!(found, expected.map(|(id, p)| (id.to_string(), p)));
    }

    #[test]
    fn test_two_with_one_name_have_none() {
        let found = ids(&[
            ("Speaker", "AA-BB-CC-00-00-01:output"),
            ("Speaker", "AA-BB-CC-00-00-02:output"),
        ]);
        assert_eq!(found, []);
    }

    /// Runs it; the build machines have no Bluetooth speaker.
    #[test]
    fn test_the_list_of_this_mac_can_be_read() {
        let answer = Command::new("/usr/sbin/system_profiler")
            .args(["SPBluetoothDataType", "-json", "-timeout", "10"])
            .output()
            .unwrap();
        let list: Value = serde_json::from_slice(&answer.stdout).unwrap();
        assert!(list["SPBluetoothDataType"].is_array(), "{list}");
    }
}
