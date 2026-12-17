# typer

A writing app that works like a typewriter. You can only add text at the end of the document,
and written words can only be corrected by striking them through. typer is for fluid, forward
writing; real editing happens later, in another app or on paper.

- Append-only writing with a fixed carriage line and an 80s phosphor-terminal look.
- Backspace takes out spaces and line breaks at the end; words can only be struck.
- Strike-through with Backspace, a mouse selection, or vi-like commands (`Esc 3w` strikes the
  last three words).
- Bold and italic for text you type next. No other formatting.
- Documents are saved in a simple plain-text format (`.typer`) that keeps exactly what you
  wrote, struck text included. Markdown import and export let you continue in other apps.
- One Rust codebase for a self-hosted web app and a macOS desktop app.

## Status

Early development: the editor and its UI work in the browser (`just web`), but nothing is
saved yet, so a reload loses what you wrote. See [docs/PLAN.md](docs/PLAN.md) for the milestones and [docs/DESIGN.md](docs/DESIGN.md)
for the full design.

## Development

Project commands are [just](https://just.systems) recipes; run `just` to list them.

| Command | Purpose |
|---------|---------|
| `just web` | Serve the UI with live reload at http://127.0.0.1:1420 |
| `just serve` | Build the UI, then run the server at http://127.0.0.1:3000 |
| `just desktop` | Run the macOS desktop app in dev mode |
| `just test` | Run the tests |
| `just test-ui` | Run the UI's DOM tests in headless Chrome |
| `just check` | Run clippy on all targets |
| `just fmt` | Format all crates |
| `just ci` | Run everything CI runs (format check, clippy with warnings as errors, tests, DOM tests, UI build) |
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

`just test-ui` also needs Chrome and a
[chromedriver](https://googlechromelabs.github.io/chrome-for-testing/) of the same major version
on your `PATH`.

The desktop app also needs the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
for your platform.

## Credits

The bundled font is [IBM Plex Mono](https://github.com/IBM/plex) 2.5.0, used under the
[SIL Open Font License 1.1](crates/typer-ui/fonts/LICENSE.txt).
