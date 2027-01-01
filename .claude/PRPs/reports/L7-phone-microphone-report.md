# Report: L7 the phone as the calibration microphone

- **Plan**: [L7-phone-microphone.plan.md](../plans/completed/L7-phone-microphone.plan.md)
- **Branch**: `feat/L7-phone-microphone`
- **Status**: built, tested in calculated rooms and on emulated phones in CI. G3 is to compare a real phone with a
  measurement microphone in a real room

## What was built

- **`GET /api/v1/calibration/microphone`** (`crates/daemon/src/phone_mic.rs`): a WebSocket that a phone opens, with the
  API's token like everything else. `input_device` of a run is the phone's id.
- **`crates/core/src/microphone.rs`**: what is known about a microphone, and how its frequency response is taken out of a
  measurement.
- **`PhoneMicrophone.kt`**: records with Android's `UNPROCESSED` source, or `VOICE_RECOGNITION` where a phone has none, from
  the phone's own microphone and not a headset's. One recording for each time that someone presses Start.
- **This phone** in Calibrate, in the Android app only, for the seat and for the other places of L6.

## Decisions

- **No clock exchange and no click**, which the card asks for. They would place the recording in the daemon's time, and
  nothing needs that: the analysis takes the start of a recording and the rate of its clock as unknown, and finds both
  from the sweeps, of which the first speaker's is played again at the end. That is more exact than either, because
  samples are counted where they are recorded and the Wi-Fi changes nothing about them.
- **The times are for finding holes.** If the phone loses 10 ms, every speaker after that seems closer by 3.4 m. So the
  median of the last second is compared with that of the second before, and a step of more than 8 ms ends the run.
- **The microphone's curve comes from the phone itself** (`MicrophoneInfo.getFrequencyResponse`), where its maker has
  filled it in. I know of no collection of curves with a licence that lets us ship it. The same value at every frequency
  counts as "doesn't say".
- **Where a phone is weak is the bass, not the treble.** The card warns about the EQ above 10 kHz, but the corrections
  only go up to 500 Hz. Android's rules for makers allow ±10 dB from 100 Hz to
  7 kHz, and ±20 dB below that ([Compatibility Definition, 5.11](https://android.googlesource.com/platform/compatibility/cdd/+/refs/tags/android-9.0.0_r9/5_multimedia/5_11_unprocessed-audio.md)). So the warnings are
  about the EQ and the subwoofer's level.
- **The app has to stay in front.** Recording in the background needs a service with a notification of its own, and a
  phone that listens out of sight is not what anybody expects. The screen stays on instead.
- **A run starts on the phone that listens.** Another device can't switch a phone's microphone on.
- **Ten seconds to put it down.** The countdown is the app's. The daemon then listens to the room for two seconds as always.

## What was tested

Asked for: delay within 0.5 ms and level within 0.5 dB, with an injected clock offset and jitter.

| Simulated phone (`crates/daemon/tests/phone_mic_tests.rs`) | Delay off by | Level off by |
|---|---|---|
| Clock 9 days ahead, 80 ppm fast, times ±3 ms, messages held up by 5 to 115 ms | 0.002 ms | 0.00 dB |
| Clock at 0, 80 ppm slow, times ±6 ms, the same Wi-Fi | 0.004 ms | 0.00 dB |

Also there: a hole of 30 ms, a phone that goes away, one that hears nothing, one that was never there, a run that is
cancelled and started again, a second place of L6, and a microphone that hears treble 6 dB too loud, whose curve takes
that out.

**On emulated phones** with Android 10, 16 and 17 (`e2e-android/microphone.spec.ts`), with the `.apk` that people get, against
a real daemon: not allowed, nothing is recorded; allowed, it records for one calibration, without a gap, and Android's own
list says that nobody records afterwards; out of the front, it stops and the run fails with the reason. An emulator hears
nothing, so what was heard is from the daemon's simulated microphone there.

**In Chromium**: pictures of the choice and of the countdown, and axe finds nothing serious.

None of the three emulators offers the `UNPROCESSED` source or says how its microphone hears, so there only the way around
that has run: `VOICE_RECOGNITION` and the warnings.

Not tested: a real phone, microphone, speaker, room or Wi-Fi. Whether phones really leave the sound alone, how many give a
curve, and how well times and holes behave on real sound hardware.

No new dependencies.
