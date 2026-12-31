.PHONY: help build test clean clippy fmt bench doc run-daemon run-gui run-cli install dev release check icons ui ui-check ui-dev ui-e2e ui-types licences

# Default target
help:
	@echo "Audio Ninja Development Makefile"
	@echo ""
	@echo "Common tasks:"
	@echo "  make dev          - Quick development check (fmt + clippy + test)"
	@echo "  make build        - Build all workspace packages"
	@echo "  make test         - Run all tests"
	@echo "  make bench        - Build benchmarks (use 'make bench-run' to execute)"
	@echo "  make check        - Full CI-like check (fmt + clippy + test + doc)"
	@echo "  make ui           - Build the app (crates/gui/ui, needs Node 22.12)"
	@echo "  make ui-check     - Lint, format check, API types check, tests and licence check for the UI"
	@echo "  make ui-e2e       - Test the app in a browser, on a daemon that plays to nowhere"
	@echo "  make ui-types     - Regenerate the UI's API types after changing openapi.yaml"
	@echo "  make licences     - Check the licences of all dependencies and write the list for packages"
	@echo ""
	@echo "Code quality:"
	@echo "  make fmt          - Format code with rustfmt"
	@echo "  make clippy       - Run clippy lints"
	@echo "  make clippy-fix   - Auto-fix clippy warnings"
	@echo "  make doc          - Build documentation"
	@echo "  make coverage     - Generate code coverage report (HTML)"
	@echo "  make coverage-open - Generate and open coverage report"
	@echo ""
	@echo "Running:"
	@echo "  make run-daemon   - Build the app and run the daemon, which serves it on port 8080"
	@echo "  make run-gui      - Run the desktop app"
	@echo "  make run-gui-dev  - Run the desktop app with the Vite dev server (live reload)"
	@echo "  make run-cli CMD='status' - Run CLI command"
	@echo ""
	@echo "Release:"
	@echo "  make release      - Build optimized release binaries"
	@echo "  make install      - Install binaries to ~/.cargo/bin"
	@echo ""
	@echo "Design:"
	@echo "  make icons [SOURCE=assets/logo.png]  - Generate application icons"
	@echo ""
	@echo "Maintenance:"
	@echo "  make clean        - Clean build artifacts"
	@echo "  make clean-all    - Deep clean including cargo cache"

# Development workflow
dev: ui ui-check fmt clippy test
	@echo "✅ Development checks passed!"

# Build targets
build:
	cargo build --workspace

release: ui
	cargo build --workspace --release --features audio-ninja-gui/custom-protocol
	@echo "📦 Release binaries in target/release/"
	@ls -lh target/release/audio-ninja-daemon target/release/audio-ninja 2>/dev/null || true

# Test targets
test:
	cargo test --workspace

test-verbose:
	cargo test --workspace -- --nocapture

test-e2e:
	cargo test -p audio-ninja-cli --test e2e_daemon_cli

# Code quality
fmt:
	cargo fmt --all

fmt-check:
	cargo fmt --all -- --check

clippy:
	cargo clippy --workspace --all-targets

clippy-fix:
	cargo clippy --workspace --all-targets --fix --allow-dirty --allow-staged

# Benchmarks
bench:
	cargo bench -p audio-ninja --bench main_benchmarks --no-run

bench-run:
	cargo bench -p audio-ninja --bench main_benchmarks

# App UI (crates/gui/ui): React + Vite + TypeScript
UI_DIR := crates/gui/ui

# Reinstall only when package-lock.json changes.
$(UI_DIR)/node_modules/.package-lock.json: $(UI_DIR)/package-lock.json
	cd $(UI_DIR) && npm ci --no-audit --no-fund

.PHONY: ui-deps
ui-deps: $(UI_DIR)/node_modules/.package-lock.json

ui: ui-deps
	cd $(UI_DIR) && npm run build

ui-check: ui-deps
	cd $(UI_DIR) && npm run lint && npm run format:check && npm run api:check && npm test && npm run licenses

# The daemon is built after the app, because it has the app in it.
ui-e2e: ui
	cargo build -p audio-ninja-daemon
	cd $(UI_DIR) && npx playwright install --only-shell chromium && npm run e2e

# After any change to crates/daemon/openapi.yaml; CI fails on stale types.
ui-types: ui-deps
	cd $(UI_DIR) && npm run api:types

# Needs cargo-deny and cargo-about (CONTRIBUTING.md, "Licences").
licences: ui-deps
	cargo deny check licenses bans sources
	cd $(UI_DIR) && npm run licenses
	scripts/third-party-licenses.sh

ui-dev: ui-deps
	cd $(UI_DIR) && npm run dev

# Documentation
doc:
	cargo doc --workspace --no-deps --open

doc-check:
	RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

# Coverage
coverage:
	@echo "Generating code coverage report..."
	@command -v cargo-llvm-cov >/dev/null 2>&1 || { echo "Installing cargo-llvm-cov..."; cargo install cargo-llvm-cov; }
	cargo llvm-cov --workspace --all-features --html
	@echo "Coverage report generated in target/llvm-cov/html/index.html"

coverage-lcov:
	@command -v cargo-llvm-cov >/dev/null 2>&1 || { echo "Installing cargo-llvm-cov..."; cargo install cargo-llvm-cov; }
	cargo llvm-cov --workspace --all-features --lcov --output-path lcov.info
	@echo "Coverage report generated: lcov.info"

coverage-open:
	@command -v cargo-llvm-cov >/dev/null 2>&1 || { echo "Installing cargo-llvm-cov..."; cargo install cargo-llvm-cov; }
	cargo llvm-cov --workspace --all-features --open

# Running services. The daemon serves the app that `make ui` built.
run-daemon: ui
	cargo run -p audio-ninja-daemon --release

run-daemon-dev:
	cargo run -p audio-ninja-daemon

run-gui: ui
	cargo run -p audio-ninja-gui --release --features custom-protocol

# Starts Vite (tauri.conf.json beforeDevCommand) and opens the app on it.
run-gui-dev: ui-deps
	cd crates/gui && npx -y @tauri-apps/cli@2 dev

run-cli:
	cargo run -p audio-ninja-cli --release -- $(CMD)

# Installation
install: ui
	cargo install --path crates/daemon --force
	cargo install --path crates/cli --force
	@echo "✅ Installed to ~/.cargo/bin/"

# Full check (CI-like)
check: fmt-check clippy test doc-check ui-check
	@echo "✅ All checks passed!"

# Maintenance
clean:
	cargo clean
	rm -f Cargo.lock

clean-all: clean
	rm -rf ~/.cargo/registry/cache
	rm -rf ~/.cargo/git/db

# Size analysis
size:
	@echo "Binary sizes:"
	@du -h target/release/audio-ninja-daemon target/release/audio-ninja 2>/dev/null || echo "Run 'make release' first"
	@echo ""
	@echo "Target directory:"
	@du -sh target 2>/dev/null || echo "No build artifacts"

# Git helpers
tag:
	@read -p "Enter version (e.g., 0.1.0): " VERSION; \
	scripts/check-version.sh "v$$VERSION" || exit 1; \
	echo "Creating tag v$$VERSION..."; \
	git tag -a "v$$VERSION" -m "Release v$$VERSION"; \
	echo "Push with: git push origin v$$VERSION"

# Examples
examples:
	@echo "Running binaural rendering example..."
	cargo run --example binaural_rendering
	@echo ""
	@echo "Running loudness processing example..."
	cargo run --example loudness_processing

# Icon generation (default source: assets/logo.png)
SOURCE ?= assets/logo.png
icons:
	@echo "Generating icons from $(SOURCE)..."
	@tmp=$$(mktemp -d) && \
		npx -y @tauri-apps/cli@2 icon "$(SOURCE)" -o "$$tmp" && \
		cp "$$tmp"/32x32.png "$$tmp"/128x128.png "$$tmp"/128x128@2x.png \
		   "$$tmp"/icon.png "$$tmp"/icon.icns "$$tmp"/icon.ico crates/gui/icons/ && \
		for d in mdpi hdpi xhdpi xxhdpi xxxhdpi; do \
			cp "$$tmp"/android/mipmap-$$d/ic_launcher_foreground.png \
			   crates/android/gen/android/app/src/main/res/mipmap-$$d/ || exit 1; \
		done && \
		rm -rf "$$tmp"

# Quick commands
.PHONY: d daemon g gui c cli
d daemon: run-daemon
g gui: run-gui
c cli: run-cli
