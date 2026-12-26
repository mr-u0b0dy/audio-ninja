# Report: I2 Now-playing metadata and artwork

- **Plan**: [I2-now-playing.plan.md](../plans/completed/I2-now-playing.plan.md)
- **Branch**: `feat/I2-now-playing`
- **Status**: built and tested in simulation / loopback only

## What gives what

| Source | Title, artist, album | Cover |
|---|---|---|
| Files | ID3, Vorbis comments, MP4, RIFF tags | FLAC, MP3, MP4/M4A, Ogg. Not WAV, not IAMF |
| Internet radio | ICY title, split at the first " - "; Ogg and FLAC tags at each connection | none |
| DLNA | DIDL-Lite, else the tags in the audio | `albumArtURI`, else the picture in the audio |
| AirPlay 1 | DMAP | pictures the sender sends |
| Sendspin | `metadata@v1` | `artwork@v1`, 512 x 512 JPEG |
| Snapcast | none: the stream protocol has no field for them | none |
| Live inputs | none | none |

## Decisions
- **By content, not by name**: the type a file, server or sender gives a picture is ignored. SVG and GIF are
  refused. 8 MiB and 5000 px a side bound what a browser has to decode.
- **Fetching** happens only for DLNA. A sender can name its own device, the host of the audio it already
  had the daemon fetch, or a public address. The rest of the local network, this computer, link-local and
  VPN (100.64.0.0/10) addresses are refused after the name is resolved, and redirects are not followed.
- **`StreamUrl` of radio stations is ignored**: it is rarely a picture, and it would be another address to
  fetch.
- **Pictures beside a file (`cover.jpg`) are not read**: the card says tags, and a picture in a download
  folder may belong to something else.
- **The cover needs the token**, so the app fetches it and shows a `blob:` address. `blob:` was added to
  `img-src` in the app's two content policies, and to nothing else.
- **AirPlay**: a new title takes away a cover that came with another RTP time.
- No new dependency.

## Not done
- **MQTT**: E1 was not on `main`. It can call `now_playing::now_playing(&state, &snapshot)`, or take the
  `now_playing` topic. The second value it returns is the picture.
- Real AirPlay senders, DLNA apps, Music Assistant and radio stations with covers were not tried.
- An Ogg station that starts a new logical stream for each song makes the stream reader connect again, as
  before; the tags are read again then.
