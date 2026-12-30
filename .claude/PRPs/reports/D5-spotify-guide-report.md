# Report: D5 Spotify through Spotify's own player

- **Plan**: [D5-spotify-guide.plan.md](../plans/completed/D5-spotify-guide.plan.md)
- **Branch**: `docs/D5-spotify-guide`
- **Status**: documentation only. Audio Ninja's half was tried with virtual outputs and a stand-in program. Soloist was
  never downloaded or run, and no Spotify account was used.

## Tried on Linux

PipeWire 1.0.5, WirePlumber 0.4.17, the daemon playing to the ALSA default, volume at -20 dB. A 440 Hz tone at -12 dB from
`pw-play --target …`.

| Tried | At the speakers' output |
|---|---|
| Tone to an output "Spotify" made by the guide's file, Audio Ninja playing its monitor | -32 dB: once, through Audio Ninja only |
| The player starts before Audio Ninja listens | Silent, then -32 dB when Audio Ninja starts |
| Pause or stop in Audio Ninja (tried with D1's output) | Silent, and back with play |
| Another file loaded and played | Only the file. The player stays on "Spotify" |
| The daemon stopped | Silent. The player stays on "Spotify" |
| "Spotify" turned down to 50 % | 18 dB quieter |
| The default output after a restart of PipeWire | Still the speakers |
| Another program at the same time (tried with D1's output) | Plays to the speakers directly, as before |

After a restart of the daemon the input has to be chosen again.

## Why not D1's "Audio Ninja" output

It works while it is there. When Audio Ninja loads something else the output goes, and WirePlumber moves the player to the
speakers: the tone jumped from -32 to -12 dB. It stayed there when the output came back, until the player was restarted.
A player started before the output exists ends up on the speakers too. An output that is always there has neither problem.

## Found, and fixed in a second change

- [Play the computer's sound](../../../docs-site/src/content/docs/listen/computer-sound.md) said that programs "go back to
  the one they had" when the output goes. It now warns that they can be much louder there, and that they don't return.
- The app's Sources view said "Spotify Connect: Spotify isn't in this build". The row is "Spotify" now and names the
  guide, in words: the app has no links to websites, and the desktop window has nothing to open one with.

## Needs a human

A Premium account, a key from Spotify and Soloist: whether `--audio-device spotify` finds the output, whether the Spotify
app lists "Audio Ninja", and how it sounds.

## Licensing

No new dependency, and nothing of Spotify's is included.
