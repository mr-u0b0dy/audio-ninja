# Plan: L7 the phone as the calibration microphone

- **Card**: L7 in [v0.2-platform-roadmap.prd.md](../../prds/v0.2-platform-roadmap.prd.md)
- **Branch**: `feat/L7-phone-microphone`

## Steps

1. A phone connects to the daemon and offers its microphone. For a calibration it is one more `Recorder`, chosen by
   `input_device` like any other, so measuring, stopping early in noise, and finding positions (L6) work as before.
2. The recording has to be whole. The phone counts its samples and sends their times; a hole ends the run.
3. What the phone's maker says of the microphone is taken out of the measurement. Without that, the result says what to
   trust.
4. In the Android app: a recorder without automatic levels and noise suppression, for one measurement at a time.
5. **This phone** in Calibrate, with a countdown to put it down. Elsewhere, a line that says that the app can do it.
6. Tests: a simulated phone over a real connection, with another clock, drift and jitter; emulated phones in CI.

## Not in L7

Room noise (N1) with the phone, several seats, finding heights and placing without a tape (L8), a phone that someone
else's device asks to listen.
