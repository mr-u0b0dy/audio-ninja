# Report: L9 tap where you sit

- **Plan**: [L9-tap-your-seat.plan.md](../plans/completed/L9-tap-your-seat.plan.md)
- **Branch**: `feat/L9-tap-your-seat`
- **Status**: the manual half of the card, built and tested with calculated rooms and sound. G3 is to listen to it in a
  real room. The automatic half (UWB) is not built and is now L10

## What was built

- **`crates/core/src/seat.rs`**: `changes` (delay and level of each speaker), `seen_from` (where the speakers stand around
  the seat), `SeatPlan` and `SeatStage`, which play it.
- **`PositionMap::for_seat`** pans the surround and height channels anew.
- **`/api/v1/seats`**, the event topic `seats`, `[seats]` in the setup file (`crates/daemon/src/seats.rs`), and
  `audio-ninja seat`. Files without `[seats]` load at the main seat, so the version of the format stays.
- **Change seat** under the room plan on Now playing (`room/SeatedRoomPlan.tsx`), by tap, mouse or keyboard.

## Decisions

- **Everything is relative to the main seat.** What a speaker gets is only the difference in distance. So a calibration's
  delays, levels and EQ stay as they are, and hold at the other seat as far as the distances are right. Without a
  calibration, the other seat is as good as the main one was, and no better.
- **No speaker is turned up.** The one that lost most sets the level and the others are turned down to it, as the
  calibration does. Nothing can clip, at the price of a few decibels. 12 dB at most, so a seat beside a speaker doesn't
  silence it.
- **Subwoofers are delayed but keep their level.** In a room, bass doesn't fall with 1/r.
- **The listener faces the picture.** Straight ahead is the point in front of the main seat, as far away as the front
  speakers. The front speakers keep their own channels, so voices don't leave the picture.
- **Surrounds are panned before bass management and delayed after it.** Otherwise the bass of a large speaker could end up
  on a small one without a crossover.
- **Only the room's own speakers change.** Headphone listeners and stereo zones are mixed from the sound before this
  step. The test tone and calibration sweeps skip it. Network speakers, phones and Bluetooth that are one speaker of the
  room get it like the others.
- **A change reads the same stored sound at two delays** and fades from one to the other in 50 ms. Nothing is
  stretched, so the pitch stays.
- **A saved seat belongs to its layout**, whose main seat its metres start from. Another layout starts at its main seat.
- **"Change seat", not "I'm sitting here"**: the press comes before the tap, so it can't say "here" yet.
- **The app warns while every speaker is 1 m away.** That is what all presets have, and then a tap on the plan says
  little about the real room.

## What was tested

| Asked for | Result |
|---|---|
| Delay and level against geometry, several seats | Six seats in stereo, 2.1, 5.1 and 7.1.4, with every speaker at another distance: all arrive within 0.001 ms and 0.01 dB of each other, on top of an ideal calibration. One seat by hand: 4.681 ms and −5.12 dB |
| No discontinuity during playback | Sines of 110 and 997 Hz through six changes, two of them while the one before was still fading: the largest step between two samples is at most 1.05 times that of the sines, where surrounds come together on one speaker after counting both. The same through the engine with 1 kHz, where a speaker is also moved meanwhile, without a gap or an underrun |
| Panning | Over the six seats, the surrounds' directions are off by 40 % of what they would be without it in 7.1 and 7.1.4 together, and by 75 % in 5.1, which has only two to share |
| Hysteresis | Not applicable: belongs to L10 |

Also: routes with delays and trims of their own keep them; a stereo zone and the headphone render are equal to the last
sample; nothing old is heard after a seek; the audio thread allocates nothing; seats follow their layout through
saving, copying, switching and deleting, and come back after a restart; an edited setup file loses only what is wrong.
In the app: with a tap and with the keyboard alone, and with the real daemon in Chromium.

Not tested: a real room, speaker or phone, and nobody has listened. Level by distance is exact only for the direct sound.
Far from the speakers, where a room's echoes carry more of it, a close speaker may be turned down too much.

No new dependencies.
