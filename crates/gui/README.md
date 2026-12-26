# Audio Ninja Desktop GUI

A modern, intuitive desktop application for professional audio processing with DRC, loudness normalization, and binaural rendering.

## Features

✨ **Professional Audio Processing**
- Dynamic Range Control (DRC) with presets (Speech, Music, Cinema)
- ITU-R BS.1770 loudness normalization
- Headroom protection with lookahead limiting
- HRTF-based binaural rendering for headphones

🎨 **Beautiful, Responsive UI**
- Modern gradient design with smooth animations
- Real-time spatial visualization
- Interactive configuration controls
- Live status display

🚀 **Built with Modern Tech**
- Tauri desktop framework (lightweight, secure)
- Rust backend for performance
- Cross-platform (Windows, macOS, Linux)

## The new UI (`ui/`)

The app is being rebuilt as one React + Vite + TypeScript frontend for the desktop app, the
daemon-served web UI and Android (roadmap track J, design in
`docs-site/src/design/ui-spec.md`). It lives in `ui/` and is built into `ui/dist/`, which the
desktop app embeds. It has the shell (navigation, mini player, themes, daemon picker, pairing),
the first setup, and every screen. The old page in `public/` still runs in a browser
(`docs-site/src/guide/gui-quick-reference.md`) until J9 retires it.

It needs Node.js 22.12 or newer. From the repository root:

| Command | What it does |
|---|---|
| `make ui` | Install the UI's packages (only when `package-lock.json` changed) and build `ui/dist/` |
| `make ui-check` | ESLint, Prettier check, API types check, Vitest tests and the npm licence check |
| `make ui-types` | Regenerate `ui/src/api/schema.d.ts` after changing `crates/daemon/openapi.yaml` |
| `make run-gui-dev` | Start Vite and open the desktop app on it, with live reload |
| `make run-gui` | Build the UI and run the desktop app on the built files |
| `make dev` | The UI build and checks, then the Rust checks |

In `ui/`, `npm run dev` serves the UI alone at `http://localhost:5173`. The daemon refuses web
pages it doesn't know, so for `npm run dev` and `make run-gui-dev` start it with
`--allow-origin http://localhost:5173`. The built desktop app needs nothing.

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
  so they go on when another view opens. `desktop.ts` is the only place that knows about Tauri.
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
- **Plain `cargo build`** without the UI built gets a placeholder page, so the crate still
  compiles; `build.rs` writes it and prints a warning.

## Building

### Prerequisites
- Rust 1.70+
- Node.js 14+ (for frontend tooling, if used)
- On Linux: additional development dependencies

### macOS & Linux
```bash
cd crates/gui
cargo build --release
```

### Windows
```bash
cd crates/gui
cargo build --release
```

The compiled application will be in:
- `target/release/bundle/` (installers)
- `target/release/audio-ninja-gui` (executable)

## Running

Install the Tauri 2 CLI once (needed for `cargo tauri`):

```bash
cargo install tauri-cli --version "^2" --locked
```

On Linux you also need `webkit2gtk-4.1` and `gtk3` (Debian/Ubuntu:
`libwebkit2gtk-4.1-dev libgtk-3-dev`; Arch: `webkit2gtk-4.1 gtk3`).

### Development Mode
```bash
cd crates/gui
cargo tauri dev
```

This starts the Vite dev server for `ui/` first (`beforeDevCommand` in `tauri.conf.json`).
`make run-gui-dev` does the same with the Tauri CLI from npm.

### Production Build
```bash
cd crates/gui
cargo tauri build
```

## Icons

Tauri compiles the files listed under `bundle.icon` in `tauri.conf.json` into the
app, so `crates/gui/icons/` has to be in the repository for the GUI to build. The
icons are generated from `assets/logo.png`.

To change them, run this from the repository root and commit the result (it needs
Node.js):

```bash
make icons SOURCE=path/to/icon.png
```

**`failed to open icon ... No such file or directory`:** older versions git-ignored
the icons, so on a fresh clone the GUI didn't compile and `make dev` failed. Pull
the latest `main` to get them. If you have your own images in `crates/gui/icons/`,
copy them somewhere else first, because git overwrites ignored files without asking.

## Usage

1. **Configure Audio Processing**
   - Select DRC preset (Speech/Music/Cinema)
   - Choose loudness target (TV/Streaming/Film)
   - Adjust headroom and lookahead

2. **Enable Binaural (Optional)**
   - Toggle "Enable Binaural for Headphones"
   - Select headphone profile
   - Adjust azimuth, elevation, distance
   - Watch the spatial visualization update

3. **Apply & Process**
   - Click "Apply Configuration"
   - Click "Process Audio"
   - View results and status

## Configuration

### DRC Presets

**Speech**: 3:1 ratio, -16dB threshold (podcasts, audiobooks)
- Fast attack (5ms), moderate release (80ms)
- Preserves intelligibility

**Music**: 4:1 ratio, -18dB threshold (streaming, mixed)
- Balanced attack (10ms), smooth release (100ms)
- Suitable for most music content

**Cinema**: 2:1 ratio, -14dB threshold (film distribution)
- Slow attack (20ms), slow release (150ms)
- Maintains dynamic range and spaciousness

### Loudness Targets

- **Television**: -23 LUFS (broadcast, streaming video)
- **Streaming Music**: -14 LUFS (Spotify, Apple Music, YouTube)
- **Film Theatrical**: -27 LUFS (cinema distribution)
- **Film Home**: -20 LUFS (Blu-ray, streaming films)

### Binaural Profiles

- **Flat**: Reference/neutral (raw HRTF)
- **ClosedBack**: Most closed-back headphones
- **OpenBack**: Open-back headphones
- **IEM**: In-ear monitors

### Spatial Positioning

**Azimuth** (horizontal angle):
- 0° = Front
- -90° = Left
- 90° = Right
- 180° = Behind

**Elevation** (vertical angle):
- 0° = Ear level
- 45° = Above
- -45° = Below

**Distance**:
- 0.5m = Close (strong near-field effects)
- 1.0m = Normal (typical listening)
- 2.0m = Far (spacious, weak near-field)

## Architecture

```
┌─────────────────────────────────────┐
│        Tauri Desktop App            │
├─────────────────────────────────────┤
│  Frontend (HTML/CSS/JavaScript)     │
├─────────────────────────────────────┤
│    IPC Bridge (Tauri Commands)      │
├─────────────────────────────────────┤
│     Rust Backend (audio-ninja)      │
│  • ReferenceRenderer                │
│  • DRC + Loudness + Binaural        │
└─────────────────────────────────────┘
```

## Commands

**invoke('initialize_renderer', { sampleRate })**
- Initializes the audio renderer at specified sample rate

**invoke('apply_config', { config })**
- Applies DRC, loudness, headroom, and binaural configuration

**invoke('process_audio', { channels, numSamples })**
- Processes test audio through configured pipeline

**invoke('get_status')**
- Returns current renderer status

**invoke('get_available_options')**
- Returns available presets and profiles

## Troubleshooting

**Window won't open**
- Ensure Tauri dependencies are installed
- On Linux, check development library requirements

**Audio not processing**
- Verify "Apply Configuration" was clicked
- Check browser console for errors (F12 in dev mode)
- Try resetting to defaults

**GUI is slow**
- Close unnecessary applications
- Check system resources
- Rebuild in release mode

## Performance

- **CPU**: ~2-5% for real-time processing
- **Memory**: ~50-100MB for GUI + audio library
- **Latency**: <5ms from input to output

## License

Apache License 2.0 - See LICENSE file

## Contributing

Contributions welcome! Please see main repository CONTRIBUTING guidelines.

## Support

- 📖 [Main Documentation](../docs/)
- 💬 [GitHub Issues](https://github.com/yourusername/audio-ninja/issues)
- 🌐 [Project Repository](https://github.com/yourusername/audio-ninja)
