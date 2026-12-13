# typer

A writing app that works like a typewriter. You can only add text at the end of the document,
and the only correction is striking text through. typer is for fluid, forward writing; real
editing happens later, in another app or on paper.

- Append-only writing with a fixed carriage line and an 80s phosphor-terminal look.
- Strike-through with Backspace, a mouse selection, or vi-like commands (`Esc 3w` strikes the
  last three words).
- Bold and italic for text you type next. No other formatting.
- Documents are saved in a simple plain-text format (`.typer`) that keeps exactly what you
  wrote, struck text included. Markdown import and export let you continue in other apps.
- One Rust codebase for a self-hosted web app and a macOS desktop app.

## Status

Early development: the workspace and tooling are in place, but the app does nothing useful
yet. See [docs/PLAN.md](docs/PLAN.md) for the milestones and [docs/DESIGN.md](docs/DESIGN.md)
for the full design.

## Development

Project commands are [just](https://just.systems) recipes; run `just` to list them.

| Command | Purpose |
|---------|---------|
| `just web` | Serve the UI with live reload at http://127.0.0.1:1420 |
| `just serve` | Build the UI, then run the server at http://127.0.0.1:3000 |
| `just desktop` | Run the macOS desktop app in dev mode |
| `just test` | Run the tests |
| `just check` | Run clippy on all targets |
| `just fmt` | Format all crates |
| `just ci` | Run everything CI runs (format check, clippy with warnings as errors, tests, UI build) |
| `just worktree <name>` | Create a git worktree at `../typer-<name>` |

### With Nix

A Nix flake provides the whole toolchain, including `just`. With [Nix](https://nixos.org)
(flakes enabled) and [direnv](https://direnv.net) installed:

```sh
direnv allow     # or: nix develop
```

### Without Nix

Install [just](https://just.systems) and a Rust toolchain via [rustup](https://rustup.rs), then:

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked trunk tauri-cli cargo-nextest
cargo install --locked wasm-bindgen-cli --version 0.2.130   # must match the pin in Cargo.toml
```

The desktop app also needs the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
for your platform.
