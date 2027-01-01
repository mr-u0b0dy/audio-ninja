---
title: Sound
---

What happens to the music between the file and your speakers, and what you can change. In the app, all of it is in the
**Sound** view.

:::caution[Status: tested in simulation only]
The processing was checked by calculation and with test signals. Nobody has judged it by ear on real speakers yet.
:::

![The Sound view: the listening modes Music, Movie, Night, Clear dialogue and Custom, below them the steps Mix, Loudness, Spread, Output and Room correction, and the switch for room noise.](../../../../../crates/gui/ui/e2e/screenshots/sound-desktop.png)

| You want | Page |
|---|---|
| The same loudness from song to song | [Play everything equally loud](loudness.md) |
| To hear quiet parts at night, or speech under loud effects | [Make quiet parts louder](drc.md) |
| To follow a film while a fan runs | [Stay audible over room noise](room-noise.md) |
| Less noise from a microphone or line in | [Clean up a noisy input](clean-live-input.md) |
| Headphones | [Listen on headphones](headphones.md) |
| Stereo from every speaker | [Stereo in a surround room](../room/any-mix.md#stereo-in-a-surround-room) |
| More or less bass from the subwoofers | [Set up the bass](../room/bass-management.md) |
| The sound centred where you sit | [Centre the sound on your seat](../room/follow-the-listener.md) |
| To correct what the room does | [Calibrate your room](../room/calibration.md) |

**Reset to defaults** in the Sound view puts everything there back, but leaves the volume. On the command line,
`audio-ninja processing show` lists the settings, and `audio-ninja processing off` turns loudness, compression and the
headphone mix off.

## How it works

- [What happens to the sound, in order](processing-order.md)
- [How sound is placed](rendering.md): between speakers and on headphones
- [How the headphone sound is made](headphone-model.md)
- [Use the library](library.md): the same methods in your own program

## Planned

| What | Roadmap task |
|---|---|
| [Cancel hum at your seat](anti-noise.md) | N4 |
| Headphone sound from measured ears (SOFA files) | I1 |
