# Audio Ninja Daemon

Background service providing the core audio engine for Audio Ninja.

## Overview

The daemon runs as a system service and exposes a REST API on `http://127.0.0.1:8080/api/v1`.  
The app and the CLI use it for everything. It also serves the app to browsers at `/` when the app was built first (`make ui`).

## API Documentation

- **[API reference](https://mr-u0b0dy.github.io/audio-ninja/api/reference/)**: every endpoint
- **[HTTP API](https://mr-u0b0dy.github.io/audio-ninja/api/)**: how to call it, with examples
- **[Settings](https://mr-u0b0dy.github.io/audio-ninja/reference/configuration/)**: every option, remote access and the setup file
- **[Calibration](https://mr-u0b0dy.github.io/audio-ninja/room/calibration/)**: measuring the room
- **OpenAPI Spec**: See [openapi.yaml](openapi.yaml) for machine-readable API specification
- **CLI Usage**: See [../cli/README.md](../cli/README.md) for command-line interface

## Architecture

```mermaid
flowchart TD
    A[Clients: app, CLI, HTTP]
    B[audio-ninja-daemon]
    C[audio-ninja core library]
    
    A -->|REST API HTTP/JSON| B
    
    B -->|REST API server Axum| B
    B -->|Engine state management| B
    B -->|Background worker threads| B
    
    B --> C
    
    C -->|IAMF decode/render| C
    C -->|Network transport RTP| C
    C -->|Sync engine PTP/NTP| C
    C -->|DSP pipeline| C
    C -->|Calibration engine| C
```

## Building

```bash
# From workspace root
cargo build -p audio-ninja-daemon --release

# Or from this directory
cd crates/daemon
cargo build --release
```

Binary: `../../target/release/audio-ninja-daemon`

## Running

### Development Mode

```bash
cargo run --release -- --verbose
```

### Production Mode

```bash
./audio-ninja-daemon --bind 127.0.0.1 --port 8080
```

### As System Service (Linux)

```bash
# Copy binary (from workspace root)
sudo cp target/release/audio-ninja-daemon /usr/local/bin/

# Create service user
sudo useradd -r -s /bin/false -G audio audio-ninja

# Install systemd service
sudo cp crates/daemon/audio-ninja-daemon.service /etc/systemd/system/
sudo systemctl daemon-reload
sudo systemctl enable audio-ninja-daemon
sudo systemctl start audio-ninja-daemon

# Check status
sudo systemctl status audio-ninja-daemon
sudo journalctl -u audio-ninja-daemon -f
```

The service keeps its setup, the API token and uploaded files in `/var/lib/audio-ninja`, which systemd makes. Show the
token with `sudo audio-ninja token show --file /var/lib/audio-ninja/api-token`. The service can't see `/home`, so keep
music folders somewhere else, such as `/srv/music`.

## Options

`audio-ninja-daemon --help`, or the [settings page](https://mr-u0b0dy.github.io/audio-ninja/reference/configuration/).

## Security

By default, the daemon binds to `127.0.0.1` (localhost only). To allow network access:

```bash
./audio-ninja-daemon --bind 0.0.0.0 --port 8080
```

Other devices then need the API token (`Authorization: Bearer <token>`); the daemon
makes it on first start and keeps it in `api-token` next to the setup file. Show it
with `audio-ninja token show`, change it with `audio-ninja token rotate`. Requests from
this computer don't need it unless you pass `--require-token-for-loopback` (do that
behind a reverse proxy on the same machine). The API is plain HTTP, so use remote access
only on a trusted network. See
[Remote access and the API token](../../docs-site/src/content/docs/reference/configuration.md#remote-access-and-the-api-token).

## Development

### Adding New Endpoints

1. Define the handler in `src/api.rs`, or in the module of its feature
2. Add the route in `src/main.rs`
3. Describe it in `openapi.yaml`, then run `make ui-types`
4. Add a heading for it in `docs-site/src/content/docs/api/reference.md`, then run `npm run api-reference` in
   `docs-site/`

After changing an option, write the settings page again:
`UPDATE_DOCS=1 cargo test -p audio-ninja-daemon settings_page`.

### Testing

```bash
# Start daemon
cargo run -- --verbose

# Test endpoint
curl http://127.0.0.1:8080/api/v1/status

# List the outputs, network speakers included
curl http://127.0.0.1:8080/api/v1/sinks
```

## What comes next

See the [roadmap](https://mr-u0b0dy.github.io/audio-ninja/todo/).

## License

Apache-2.0
