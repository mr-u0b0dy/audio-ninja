# DevContainer Setup for Audio Ninja

A DevContainer configuration for VS Code: an environment for working on Audio Ninja, in a container. CI doesn't test it. If a build in it stops because CMake is missing, run `sudo apt install cmake`.

## Quick Start

### Prerequisites
- VS Code with [Dev Containers extension](https://marketplace.visualstudio.com/items?itemName=ms-vscode-remote.remote-containers)
- Docker (typically bundled with Docker Desktop)

### Opening the Project in a Container

1. **Clone the repository:**
   ```bash
   git clone https://github.com/mr-u0b0dy/audio-ninja.git
   cd audio-ninja
   ```

2. **Open in VS Code:**
   ```bash
   code .
   ```

3. **Reopen in Container:**
   - Press `Ctrl+Shift+P` (or `Cmd+Shift+P` on macOS)
   - Select "Dev Containers: Reopen in Container"
   - Wait until it has installed the libraries and built everything once, which takes a while

### What's Included

- **Rust toolchain**, from the image `mcr.microsoft.com/devcontainers/rust:1-trixie`
- **Node.js 22** (builds the app), Git and the GitHub CLI
- **Desktop app dependencies** (GTK 3, WebKit 2, AppIndicator)
- **Audio library** (ALSA)
- **VS Code extensions**:
  - rust-analyzer (with advanced inlay hints)
  - LLDB debugger
  - Even Better TOML
  - Crates.io helper
  - GitLens

## Common Workflows

### Build in Container
```bash
make build
```

### Run Tests
```bash
make test
```

### Run Daemon Service
```bash
make run-daemon
```
The daemon and the app will be on `localhost:8080` from your host machine.

### Run the Desktop App
```bash
make run-gui
```

### Run CLI Tool
```bash
make run-cli CMD=status
```

### Format & Lint
```bash
make fmt
cargo clippy --workspace --fix
```

### Run Benchmarks
```bash
make bench
```

## File Structure

```
.devcontainer/
├── devcontainer.json      # VS Code configuration
├── Dockerfile             # An image to use by itself, without VS Code
└── README.md             # This file
```

## Customization

### Modifying the Container

Edit `.devcontainer/devcontainer.json` and rebuild. It doesn't use the `Dockerfile`.

1. Press `Ctrl+Shift+P` and select "Dev Containers: Rebuild Container"
2. Wait for the rebuild to complete

### Adding Extensions

To add VS Code extensions, edit the `extensions` array in `devcontainer.json`:

```json
"extensions": [
  "rust-lang.rust-analyzer",
  "your.new-extension-id"
]
```

## Port Forwarding

The daemon API port (8080) is automatically forwarded to your host. You can access it at `http://localhost:8080` when the container is running.

## Performance Tips

- **Mount Cargo cache**: The `.devcontainer/devcontainer.json` mounts your host's `~/.cargo` directory to speed up builds and avoid re-downloading dependencies.
- **Use cargo-watch**: Install with `cargo install cargo-watch` and run `cargo watch -x 'test --lib'` for continuous testing during development.

## Troubleshooting

### Container Build Fails
- Ensure Docker is running and has sufficient resources (4GB+ RAM recommended)
- Delete the container image and rebuild: `Dev Containers: Rebuild Container`

### Slow First Build
- The first build compiles all dependencies
- Subsequent builds are much faster due to caching

### Audio/App Issues in Container
- The desktop app requires X11 forwarding or Wayland support (not needed for daemon/CLI/tests)
- For audio development: Focus on CLI/daemon/tests in container; run the desktop app locally if needed

### Extensions Not Loading
- Rebuild the container: `Dev Containers: Rebuild Container`
- Ensure extensions are compatible with Rust development

## Building Container Image Locally

The `Dockerfile` makes an image to use without VS Code. It also has CMake, PulseAudio's headers, and cargo-watch, cargo-expand, cargo-edit and cargo-audit, but no Node.js, which building the app needs:

```bash
docker build -f .devcontainer/Dockerfile -t audio-ninja-dev .
docker run -it --rm -v $(pwd):/workspace audio-ninja-dev bash
```

## Further Reading

- [VS Code Dev Containers Documentation](https://code.visualstudio.com/docs/devcontainers/containers)
- [Dev Containers Specification](https://containers.dev/)
- [Audio Ninja README](../README.md)
- [Development Guide](../CONTRIBUTING.md)
