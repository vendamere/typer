# typer

A writing app that works like a typewriter. You can only add text at the end of the document,
and the only correction is striking text through. typer is for fluid, forward writing; real
editing happens later, in another app or on paper.

- Append-only writing with a fixed carriage line and an 80s phosphor-terminal look.
- Strike-through with Backspace, a mouse selection, or vi-like commands (`Esc 3w` strikes the
  last three words).
- Bold and italic for text you type next. No other formatting.
- Documents are saved as plain Markdown (`**bold**`, `*italic*`, `~~struck~~`). Any editor can
  open them, and typer can read them back in to continue writing.
- One Rust codebase for a self-hosted web app and a macOS desktop app.

## Status

Early development: the workspace and tooling are in place, but the app does nothing useful
yet. See [docs/PLAN.md](docs/PLAN.md) for the milestones and [docs/DESIGN.md](docs/DESIGN.md)
for the full design.

## Development

The toolchain comes from a Nix flake. With [Nix](https://nixos.org) (flakes enabled) and
[direnv](https://direnv.net) installed:

```sh
direnv allow     # or: nix develop
```

Commands available in the dev shell:

| Command | Purpose |
|---------|---------|
| `web` | Serve the UI with live reload at http://127.0.0.1:1420 |
| `serve` | Run the server at http://127.0.0.1:3000 (run `trunk build` in `crates/typer-ui` first) |
| `desktop` | Run the macOS desktop app in dev mode |
| `check` | Run clippy on all targets |
| `worktree <name>` | Create a git worktree at `../typer-<name>` |
| `cargo nextest run` | Run tests |
