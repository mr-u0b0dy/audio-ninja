# DevContainer Setup for Audio Ninja

A DevContainer configuration for VS Code: an environment for working on Audio Ninja, in a container. A change to it is tested by `.github/workflows/devcontainer.yml`, which opens it and runs the tests in it.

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

- **Rust toolchain**, with Clippy and rustfmt
- **Node.js 22** (builds the app), Git and the GitHub CLI
- **Desktop app dependencies** (GTK 3, WebKit 2, AppIndicator)
- **Audio libraries** (ALSA, PulseAudio) and CMake, which builds the IAMF decoder
- **VS Code extensions**:
  - rust-analyzer (with advanced inlay hints)
  - LLDB debugger
  - Even Better TOML
  - Dependi (versions of dependencies)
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
├── Dockerfile             # The image: Rust and the libraries
└── README.md             # This file
```

## Customization

### Modifying the Container

Add a library to `.devcontainer/Dockerfile`, and change anything else in `.devcontainer/devcontainer.json`. Then rebuild:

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

You can use the image of the `Dockerfile` without VS Code. It has no Node.js, which building the app needs:

```bash
docker build -f .devcontainer/Dockerfile -t audio-ninja-dev .
docker run -it --rm -v "$(pwd)":/workspace -w /workspace audio-ninja-dev bash
```

## Further Reading

- [VS Code Dev Containers Documentation](https://code.visualstudio.com/docs/devcontainers/containers)
- [Dev Containers Specification](https://containers.dev/)
- [Audio Ninja README](../README.md)
- [Development Guide](../CONTRIBUTING.md)
