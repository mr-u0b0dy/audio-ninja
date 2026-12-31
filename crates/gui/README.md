# Audio Ninja app

One app for the desktop, the browser and Android ([`crates/android/`](../android/)). [The App](../../docs-site/src/content/docs/get-started/the-app.md) says
how to open and use it; its design is in `docs-site/src/content/docs/design/ui-spec.md`.

- **`ui/`**: the UI, a React + Vite + TypeScript project built into `ui/dist/`. All of the app is here.
- **`src/main.rs`**: the desktop window (Tauri 2), which embeds `ui/dist/` and adds the system's file dialog.
- **The daemon** embeds the same `ui/dist/` and serves it to browsers (`crates/daemon/src/ui.rs`).

It talks to the daemon's API, where all audio processing happens.

## The UI

It needs Node.js 22.12 or newer. From the repository root:

| Command | What it does |
|---|---|
| `make ui` | Install the UI's packages (only when `package-lock.json` changed) and build `ui/dist/` |
| `make ui-check` | ESLint, Prettier check, API types check, Vitest tests and the npm licence check |
| `make ui-e2e` | Test the app in a browser, on a daemon that plays to nowhere ([how](../../CONTRIBUTING.md#end-to-end-tests-of-the-app)) |
| `make ui-types` | Regenerate `ui/src/api/schema.d.ts` after changing `crates/daemon/openapi.yaml` |
| `make run-gui-dev` | Start Vite and open the desktop app on it, with live reload |
| `make run-gui` | Build the UI and run the desktop app on the built files |
| `make run-daemon` | Build the UI and run the daemon, which serves it at `http://localhost:8080` |
| `make dev` | The UI build and checks, then the Rust checks |

In `ui/`, `npm run dev` serves the UI alone at `http://localhost:5173`. The daemon refuses web
pages it doesn't know, so for `npm run dev` and `make run-gui-dev` start it with
`--allow-origin http://localhost:5173`. The built app needs nothing.

- **Tokens**: `ui/src/styles/tokens.css` is the only place colours are written. Its values
  match the spec's table, which a test checks. `ui/src/theme/usage.ts` says how each colour
  is used, and the contrast test holds every pair to WCAG AA for that use. For example, the
  LFE colour is only for marks: put its label in `--ink`.
- **Theme**: follows the system unless `<html data-theme="light|dark">` picks one;
  `ThemeProvider` keeps the choice.
- **Font**: Schibsted Grotesk, bundled from `ui/src/assets/fonts/` with its OFL licence.
  Never load fonts from a CDN.
- **The room plan** (`ui/src/room/`): `<LiveRoomPlan />` follows the daemon. `<RoomPlan />` draws
  only what it is given (layout, levels, zones, batteries, the listener's place), so it also works
  without one. `geometry.ts` has the places and converts between the drawing and metres.
  With `onSelect` its speakers are buttons, and with `onMove` they can be dragged.
- **Room and the layout editor** (`ui/src/views/room/`): `ui/src/room/wiring.ts` says what each
  speaker plays on and builds the routes of a change; `layoutDraft.ts` has the changes to a layout
  before it is saved. Both are plain TypeScript. `useRead` reads what the live state doesn't carry.
- **The daemon** (`ui/src/api/`): screens read it through one store and never poll.
  - `useDaemonState((s) => s.transport)` gives a live part of the state. A part is
    `undefined` until the daemon has sent it. `s.connection` says whether the state is
    current, and `s.problems` why the layout, sinks or zones couldn't be read.
  - `useDaemonStore().api.post('/transport/play')` calls the API. Paths, bodies and answers
    are typed from `openapi.yaml`; failures are an `ApiError` with a `kind` and a message
    that can be shown. The result of a change arrives in the state by itself.
  - `useMeters()` turns the levels on while a component shows them.
  - `store.connect({ address, token })` switches daemon or token; `parseAddress` reads what
    someone typed and `saveConnection` keeps it on the device.
  - Tests use `MockDaemon` (`ui/src/test/mockDaemon.ts`), a daemon in memory.
  - The desktop app's security policy (`tauri.conf.json`) lets the app connect to any host, since
    a daemon can be anywhere on the network, and load everything else only from itself.
    `ui/src/test/csp.test.ts` pins it.
- **Sources** (`ui/src/views/sources/`): one file per section. What the live state doesn't carry
  (the library, the inputs) is read with `useRead`. Uploads belong to an `Uploader` outside React,
  so they go on when another view opens. `desktop.ts` is the only place that calls Tauri.
- **Sound and Calibrate**: `ui/src/sound/` and `ui/src/calibration/` have the rules (modes, targets,
  whose turn it is, the EQ curve) in plain TypeScript, `ui/src/views/sound/` and
  `ui/src/views/calibrate/` the screens. A listening mode is only a name for a loudness target and a
  compression preset: nothing stores it. `useProcessing` is how to change any sound setting.
- **The shell** (`ui/src/shell/`): the frame around every screen.
  - Each screen is one file in `ui/src/views/`, wrapped in `<View title="...">`. Build it there,
    with its own folder and CSS file beside it if it grows; the shell needs no change.
  - `useRoute()` gives the open view and what follows it: `#/room/edit` is `room` with `rest`
    `['edit']`. Link with `<a href={href('room', 'edit')}>`.
  - `useLayout()` says `phone`, `tablet` or `desktop`, for what differs in structure. Use CSS media
    queries (600 and 1024 px) for the rest.
  - Settings sections are files in `ui/src/views/settings/`, built from `Section` and `Switch` in
    `parts.tsx`. `#/settings/daemons` opens at the section with the name `daemons`.
- **Health** (`ui/src/views/health/`): `health.ts` makes the rows and the summary, in plain
  TypeScript. A number that wasn't measured is `null` and shows as "—"; keep it that way. The counters
  are in no live event, so `usePolled` reads `GET /sinks/active` every 2 s while the view is open.
- **The first setup** (`ui/src/first-run/`): `App.tsx` decides when it opens, `seen.ts` keeps what this
  device remembers of it, and `choices.ts` fits layouts to outputs and wires them.
- **Shared parts**: `ui/src/player/` (`usePlayer`, `PlayButton`, `SkipButton`, `Progress`, `Seek`,
  `VolumeSlider`, `UpNext`),
  `ui/src/components/` (`View`, `EmptyState`, `ErrorBanner`, `Icon`, and the `.button` classes) and
  `ui/src/daemons/` (`StatusDot`, the picker, the pairing screen).
- **Tests with speakers and outputs**: `MockRoom` (`ui/src/test/room.ts`) makes a `MockDaemon` keep
  layouts, wiring and zones; `mockHealth` (`ui/src/test/health.ts`) adds the counters.
- **Tests at a width**: `setWidth(375)` from `ui/src/test/viewport.ts`.
- **Where the UI runs**: `inBrowser()` (`ui/src/api/connection.ts`) says whether a daemon serves the page.
  `homeDaemon()` is then that daemon, this computer's in the desktop app, and `null` on Android, where someone has
  to choose one first. `phoneApp()` (`ui/src/phone.ts`) is what only the Android app can do, such as saving a file.
- **Plain `cargo build`** without the UI built gets a placeholder page, in the desktop app and in the
  daemon, so both still compile; their `build.rs` print a warning.

## The desktop app

On Linux it needs `webkit2gtk-4.1` and `gtk3` (Debian/Ubuntu: `libwebkit2gtk-4.1-dev libgtk-3-dev`; Arch:
`webkit2gtk-4.1 gtk3`). `make run-gui` runs it, and `make release` puts `audio-ninja-gui` in `target/release/`.

For installers, use the Tauri 2 CLI. It builds the UI first and writes to `target/release/bundle/`:

```bash
cargo install tauri-cli --version "^2" --locked
cd crates/gui
cargo tauri build
```

`cargo tauri dev` there does the same as `make run-gui-dev`.

## Icons

`make icons` writes the Android app's too, into `crates/android/gen/android/app/src/main/res/`.

Tauri compiles the files listed under `bundle.icon` in `tauri.conf.json` into the
app, so `crates/gui/icons/` has to be in the repository for the desktop app to build. The
icons are generated from `assets/logo.png`.

To change them, run this from the repository root and commit the result (it needs
Node.js):

```bash
make icons SOURCE=path/to/icon.png
```

**`failed to open icon ... No such file or directory`:** older versions git-ignored
the icons, so on a fresh clone the desktop app didn't compile and `make dev` failed. Pull
the latest `main` to get them. If you have your own images in `crates/gui/icons/`,
copy them somewhere else first, because git overwrites ignored files without asking.
