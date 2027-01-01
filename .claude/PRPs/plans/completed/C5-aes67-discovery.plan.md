# Plan: C5 AES67 discovery

## Summary
RAVENNA equipment and its tools find Audio Ninja's AES67 stream by themselves: the daemon announces it over mDNS and
serves its description (SDP) over RTSP, beside the announcement over SAP that Dante devices read.

## Metadata
- **Complexity**: Small
- **Source PRD**: `.claude/PRPs/prds/v0.2-platform-roadmap.prd.md`, phase C5
- **Branch**: `feat/C5-aes67-discovery`

## Sources
The public "RAVENNA Operating Principles" (draft 1.0) and RTSP 1.0 (RFC 2326). No code of other implementations.

## Core
- `sink/aes67/ravenna.rs`:
  - the mDNS service `_ravenna_session._sub._rtsp._tcp`, with the stream's name as the instance and the address the
    stream is sent from;
  - an RTSP server for `OPTIONS` and `DESCRIBE`, at `/by-name/<name>` and `/by-id/<session id>`. A receiver that stays
    connected gets `ANNOUNCE` with the new SDP when the rate or the grandmaster changes.
- `sink/aes67.rs`: one version counter of the SDP for SAP, RTSP and the API. `a=sync-time:0`, without which a RAVENNA
  receiver may refuse a stream.

## Daemon and CLI
- `--aes67-rtsp-port`, 8554 unless given; 0 turns it off. A port that is taken costs RAVENNA's discovery, with a
  warning, and not the stream. `--no-mdns` stops the announcement only.
- Both announcements are withdrawn however the daemon is told to stop.
- `rtsp_url` in `GET /aes67` and in `audio-ninja aes67`.

## Tests first
A receiver that asks over RTSP, parses the SDP, receives the packets it describes, and hears of a change; what it
refuses; names that mDNS shortens or numbers; the way from the mDNS subtype to the SDP on a real interface.

## Not in scope
RTSP `SETUP` and `PLAY` (RAVENNA receivers join the multicast group by themselves), announcing the daemon as a RAVENNA
device, NMOS, receiving streams.
