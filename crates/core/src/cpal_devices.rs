// SPDX-License-Identifier: Apache-2.0

//! The sound devices cpal knows: which are listed, what they are called, and
//! how much audio they buffer.

use cpal::traits::{DeviceTrait, HostTrait};
use cpal::{BufferSize, Device, ErrorKind, Host, SupportedStreamConfigRange};

/// What a device is called here, and is found by when the computer starts
/// again: its name, or on Linux ALSA's own (`hdmi:CARD=PCH,DEV=0`), because
/// there cpal's name is a description that several devices share.
pub(crate) fn name(device: &Device) -> Option<String> {
    #[cfg(any(target_vendor = "apple", target_os = "windows"))]
    return Some(device.description().ok()?.name().to_string());
    #[cfg(not(any(target_vendor = "apple", target_os = "windows")))]
    return Some(device.id().ok()?.id().to_string());
}

/// Devices that can play something. `default_output_device` may not be one
/// of them.
///
/// None on Android: there the default one plays wherever the user has sent the
/// phone's sound, and the others have numbers that change.
pub(crate) fn outputs(host: &Host) -> Result<Vec<Device>, cpal::Error> {
    if cfg!(target_os = "android") {
        return Ok(Vec::new());
    }
    let devices = host.output_devices()?.filter(|d| {
        is_listed(d)
            && d.supported_output_configs()
                .is_ok_and(|mut c| c.next().is_some())
    });
    Ok(devices.collect())
}

/// Devices that can record something.
pub(crate) fn inputs(host: &Host) -> Result<Vec<Device>, cpal::Error> {
    let devices = host.input_devices()?.filter(|d| {
        is_listed(d)
            && d.supported_input_configs()
                .is_ok_and(|mut c| c.next().is_some())
    });
    Ok(devices.collect())
}

fn is_listed(device: &Device) -> bool {
    cfg!(any(target_vendor = "apple", target_os = "windows"))
        || name(device).is_some_and(|name| !is_alsa_extra(&name))
}

/// ALSA's `null` device, which plays to nobody, and cpal's second entry for
/// each card, by its number (`hw:CARD=0,DEV=0`): numbers change when cards
/// are plugged in.
fn is_alsa_extra(name: &str) -> bool {
    let by_number = name
        .strip_prefix("plug")
        .unwrap_or(name)
        .strip_prefix("hw:CARD=")
        .is_some_and(|card| card.starts_with(|c: char| c.is_ascii_digit()));
    name == "null" || by_number
}

/// How much audio cpal asks for, or hands over, at a time: `ms`, as far as
/// the device has it. ALSA holds twice that. cpal's own choice there can be
/// a few milliseconds, too short for a busy computer. Other systems choose
/// for themselves.
pub(crate) fn buffer_size(range: &SupportedStreamConfigRange, rate: u32, ms: u32) -> BufferSize {
    if cfg!(any(target_vendor = "apple", target_os = "windows")) {
        return BufferSize::Default;
    }
    match *range.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } if min <= max => {
            BufferSize::Fixed((rate / 1000 * ms).clamp(min, max))
        }
        _ => BufferSize::Default,
    }
}

/// Whether `error` means that something is wrong with the device. A pause
/// that cpal has got over itself, and news about the system, don't.
pub(crate) fn is_fault(error: &cpal::Error) -> bool {
    !matches!(
        error.kind(),
        ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_devices_are_listed_once_by_a_lasting_name() {
        for name in ["null", "hw:CARD=0,DEV=0", "plughw:CARD=1,DEV=3"] {
            assert!(is_alsa_extra(name), "{name}");
        }
        for name in ["default", "hw:CARD=PCH,DEV=0", "hdmi:CARD=PCH,DEV=0"] {
            assert!(!is_alsa_extra(name), "{name}");
        }
    }

    #[cfg(not(any(target_vendor = "apple", target_os = "windows")))]
    #[test]
    fn test_buffer_is_kept_within_what_the_device_has() {
        use cpal::{SampleFormat, SupportedBufferSize};

        let range =
            |size| SupportedStreamConfigRange::new(2, 48_000, 48_000, size, SampleFormat::F32);
        let has = |min, max| range(SupportedBufferSize::Range { min, max });
        assert_eq!(
            buffer_size(&has(1, 9_000), 48_000, 50),
            BufferSize::Fixed(2_400)
        );
        assert_eq!(
            buffer_size(&has(1, 1_024), 48_000, 50),
            BufferSize::Fixed(1_024)
        );
        assert_eq!(
            buffer_size(&has(4_096, 9_000), 48_000, 50),
            BufferSize::Fixed(4_096)
        );
        let unknown = range(SupportedBufferSize::Unknown);
        assert_eq!(buffer_size(&unknown, 48_000, 50), BufferSize::Default);
    }

    #[test]
    fn test_a_dropout_is_not_a_fault() {
        assert!(!is_fault(&ErrorKind::Xrun.into()));
        assert!(is_fault(&ErrorKind::DeviceNotAvailable.into()));
    }
}
