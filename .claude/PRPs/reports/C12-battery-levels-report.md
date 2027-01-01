# Report: C12 speaker battery levels

- **Plan**: [C12-battery-levels.plan.md](../plans/completed/C12-battery-levels.plan.md)
- **Branch**: `feat/C12-battery-levels`
- **Status**: built, and tested with stand-ins and on emulated phones. Nobody has read the battery of a real Bluetooth
  speaker or phone yet: that is G2, once per system

## What was built

- **`crates/core/src/battery/`**: `Charge`, `Battery` (with the time it was read), `all()` by sink id, and a reader per
  system behind `refresh()`.
- **`battery` in the speaker's `hello`** (`speaker_proto.rs`), sent by `Speaker::set_battery`. The Android app sends the
  phone's own (`PhoneSpeaker.kt`), at once when it changes.
- **The daemon** (`batteries.rs`): `battery` per sink in `GET /sinks`, `batteries` by sink id in `GET /sinks/active` and in
  the `sinks` event. It asks the system every 30 seconds while a client follows the events, else every 5 minutes.
- **The app** (`src/battery/`): glyph and percent in Room (table, list, zones, headphones) and Health, the badge on the
  plan, the warning at 5 %, and a polite word to screen readers at 20 %. `audio-ninja sinks list` has it too.

## Where a charge comes from

| System | Source | How the speaker is found |
|---|---|---|
| Linux | `org.bluez.Battery1`, over D-Bus | By address: in the name of BlueALSA's devices; for `default`, `pipewire` and `pulse`, that of the sound server's output which our own streams play on, or its default output |
| Windows | The property that its settings show, `{104ea319-6ee2-4701-bd47-8ddbf425bbe5} 2` | By container: the audio endpoint and the Bluetooth nodes say the same one |
| macOS | `system_profiler SPBluetoothDataType -json` | By address, which is in Core Audio's id of the output |
| Android phone | `ACTION_BATTERY_CHANGED` | It is the speaker |

Each system names its source nowhere as a public promise except BlueZ and Android. macOS has no public function at all;
the program it ships prints what it knows, which is mostly Apple's and Beats' own devices.

## Done when

| Item | Result |
|---|---|
| Per-OS readers tested with mocks, a D-Bus fixture for BlueZ | `battery/linux.rs` asks a BlueZ stand-in over a real D-Bus connection; by hand also through `dbus-daemon`. `windows.rs` and `macos.rs` read lists in the systems' form, and ask the real system on CI's machines, which have no Bluetooth |
| The protocol field round-trips | `test_a_hello_says_how_full_the_battery_is`; through the daemon to the event in `battery_tests.rs` |
| UI states covered in track J tests | `src/battery/battery.test.tsx`: none, known, low, critical, charging, in every view. `e2e/battery.spec.ts` in Chromium |
| G2 records a real reading per system | Open |

CI runs all of these on every change: the Rust tests on Linux, Windows and macOS, the app in Chromium, and the phone's
part (`e2e-android/speaker.spec.ts`) on emulated phones with Android 10, 16 and 17, whose battery the test sets to 64 %
on the charger and then to 18 % off it. The browser test found two places where the charge had become part of a button's
label without being in its spoken name; both are fixed.

## Decisions

- **No new protocol version.** An old daemon ignores the field, and a charge that makes no sense costs the charge, not the
  speaker.
- **Never by name alone.** Two outputs with one name show none where the system gives only a name (Windows, macOS).
  The same if our streams are on several outputs of the sound server.
- **Earbuds count as the emptier one.** The case is left out.
- **Low is 20 % and not on the charger.** Where charging isn't reported, it isn't assumed.
- **The warning at 5 % comes once per discharge** and device that shows the app. It is armed again above 20 % or on the
  charger.
- **An event only when a charge changes**, and the app doesn't look for outputs again at every percent.
- **A phone that plays on a Bluetooth speaker** reports its own battery. Android gives apps no public way to the other's.

## For later phases

- **C7 (LE Audio)**: BlueZ, Windows and macOS report LE devices in the same places, so their outputs get a battery as soon
  as they are outputs. A pair of earbuds is two devices with an address each there: `battery::lowest` is for those.
- **C10 (ESP32)**: a board with a battery sends `battery` in its hello.
- **`audio-ninja-speaker`** on a laptop or a Pi with a battery doesn't send one.

## Not tested

A real battery on any system. How often and in which steps speakers report. A speaker that reports only over the
hands-free profile. WirePlumber, PipeWire and PulseAudio themselves: their stand-in is the one of D1.

## Licences

`zbus` 6 (MIT) on Linux, without its macros for services, and what it brings: `zbus_macros`, `zbus_utils`, `zcheapstr`,
`zocket`, `zruntime`, `ordered-stream`, `endi`, `async-trait`, all MIT or Apache-2.0.
