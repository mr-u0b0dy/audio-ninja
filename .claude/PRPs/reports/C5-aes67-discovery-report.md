# Report: C5 AES67 discovery

- **Plan**: [C5-aes67-discovery.plan.md](../plans/completed/C5-aes67-discovery.plan.md)
- **Branch**: `feat/C5-aes67-discovery`
- **Status**: built, and tested with receivers written for the tests and with FFmpeg. Nobody has tried it with RAVENNA or
  Dante equipment, or with their tools

## What was built

- **`sink/aes67/ravenna.rs`**: the mDNS service with the subtype `_ravenna_session`, and the RTSP server that hands out the
  SDP and tells connected receivers of a new one.
- **The SDP** has one version for SAP, RTSP and the API, and says `a=sync-time:0` too, which is RAVENNA's way to say what
  `a=mediaclk:direct=0` says.
- **The daemon**: `--aes67-rtsp-port` (8554, 0 for off), and both announcements withdrawn on every ordinary stop. Before,
  SAP's was withdrawn after Ctrl+C only, by ending the process before the rest had cleaned up.
- **`rtsp_url`** in `GET /api/v1/aes67`, and the address in `audio-ninja aes67`.

## Done when

| Item | Result |
|---|---|
| Tests parse the announced SDP | `test_rtsp_describes_the_stream_and_its_changes`: gets the SDP over RTSP, parses it, receives a packet where and as it says, and gets the new SDP after a change to 96 kHz. `test_mdns_leads_to_the_description`: finds the service by its subtype, asks at the address it gives, and sees it withdrawn. It needs an interface with multicast, so it is `#[ignore]`d in CI and was run by hand on Linux |
| Docs `speakers/aes67.md` updated | Yes, with `protocols.md`, and the lists of options and of the API |

By hand, with the daemon itself: `ffprobe` reads the SDP from `rtsp://…/by-name/Audio%20Ninja` and takes it as 24-bit
PCM with 8 channels at 48 kHz. It then asks for `SETUP`, which the daemon refuses: see below.

## Decisions

- **Port 8554, not 554.** RTSP's own needs special rights on Linux. The announcement carries the port.
- **No `SETUP` or `PLAY`.** The operating principles ask for `DESCRIBE` only; the stream is multicast and runs by itself.
  Players such as VLC that open an RTSP address expect more, and take the SDP as a file instead.
- **Listens on the stream's own address only**, and only while there is an AES67 stream.
- **The name in the address** may be the one mDNS made of it: without dots, shortened, or numbered when two computers
  use the same one.

## Limits

- The announcement is at the address the daemon started with. After a change of address, restart it, as for the stream.
- One stream. The daemon itself is not announced as a RAVENNA device, so a tool lists the stream and not a device.
