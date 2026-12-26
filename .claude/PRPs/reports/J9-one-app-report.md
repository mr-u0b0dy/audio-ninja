# Report: J9 One app: the daemon serves the UI to browsers

- **Plan**: [J9-one-app.plan.md](../plans/completed/J9-one-app.plan.md)
- **Branch**: `feat/J9-one-app`
- **Status**: built; tested with the mock daemon and, on Linux, with the real daemon (null output)

## Done when

| Item | Result |
|---|---|
| `http://<daemon>:8080/` shows the app after pairing | Yes, on the built page and a real daemon at its network address, run in jsdom: refused without the code, live with it. Not opened in a browser of its own |
| One app, and nothing speaks of another | Yes, but for history: released changelog entries, completed plans and reports |

## Decisions

- **No embedding crate**: `build.rs` writes a list of `include_bytes!`. `rust-embed` fails to compile
  without the folder, and CI's Rust jobs don't build the UI.
- **The app's files need no token**: the app has to load before it can ask for one. They hold nothing
  about the daemon.
- **Own page only at local addresses**: programs on the daemon's computer need no token, so a public
  site whose DNS name points at 127.0.0.1 would otherwise control it. `.local`, `.lan`, `.internal`,
  `.home.arpa`, names without a dot and IP addresses can't belong to such a site. Other names need
  `--allow-origin`.
- **A page controls the daemon it came from**: others refuse it, as they refuse any page they don't know.
  The pairing screen then says which address to open.

## Not carried over from the page that was removed

- **Stop**: the UI spec has Play, Previous and Next. Pause stays, and the seek bar goes back to the start.
- **Keys** 1 to 5, Esc and Ctrl+O. Space was carried over.
- **Network traffic**: `GET /stats/network` is an estimate from the number of speakers (see J8).
- **File, live or mixed**: `POST /transport/mode` stores a word that nothing in the engine reads.

## Not tried

macOS, Windows, a phone, a real browser, a reverse proxy, real speakers.

## Licences of new dependencies

None added. `reqwest`, `serde`, `serde_json` and `uuid` left the desktop crate.
