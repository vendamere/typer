# Project commands. Run `just` to list them.
#
# With Nix, `nix develop` (or direnv) provides every tool used here. Without Nix, install:
# a Rust toolchain with the wasm32-unknown-unknown target, trunk, wasm-bindgen-cli (same
# version as the `wasm-bindgen` pin in Cargo.toml), tauri-cli and cargo-nextest. `just test-ui`
# also needs Chrome and a chromedriver of the same major version.

[private]
default:
    @just --list

# Serve the UI with live reload at http://127.0.0.1:1420
[working-directory: 'crates/typer-ui']
web *args:
    trunk serve {{ args }}

# Build the UI bundle into crates/typer-ui/dist
[working-directory: 'crates/typer-ui']
build-ui *args:
    trunk build {{ args }}

# Build the UI, then run the server at http://127.0.0.1:3000
serve *args: build-ui
    cargo run -p typer-server -- {{ args }}

# Run the desktop app in dev mode (Tauri starts `trunk serve` itself)
[working-directory: 'apps/typer-desktop']
desktop *args:
    cargo tauri dev {{ args }}

# Run the tests; arguments are passed to nextest (e.g. `just test -p typer-core motion`)
test *args:
    cargo nextest run {{ args }}

# Run the typer-ui DOM tests in headless Chrome (`just test-ui selection` filters by name)
test-ui *args:
    CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
        cargo test -p typer-ui --target wasm32-unknown-unknown --test dom --test document -- {{ args }}

# Lint with clippy across all targets and features
check:
    cargo clippy --all-targets --all-features

# Format all crates
fmt:
    cargo fmt --all

# Create a git worktree at ../typer-<name>, copying local env/agent settings into it
worktree name:
    #!/usr/bin/env bash
    set -euo pipefail
    dest="../typer-{{ name }}"
    git worktree add "$dest"
    mkdir -p "$dest/.claude"
    if [ -f .claude/settings.local.json ]; then cp .claude/settings.local.json "$dest/.claude/"; fi
    if [ -f .env ]; then cp .env "$dest/.env"; fi
    if command -v direnv >/dev/null; then direnv allow "$dest"; fi

# Run everything CI runs: formatting, lints (warnings are errors), tests and the UI build
ci:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo clippy -p typer-ui --target wasm32-unknown-unknown --all-targets -- -D warnings
    cargo nextest run --workspace
    just test-ui
    just build-ui
