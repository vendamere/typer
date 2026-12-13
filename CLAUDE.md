# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project status

typer is a typewriter-style writing app: text can only be appended at the end, and the only
correction is a permanent strike-through. It is written entirely in Rust, with a Leptos/WASM UI
that ships as a self-hosted web app (Axum) and a macOS desktop app (Tauri 2).

M0 (workspace and tooling) is done: every crate exists as an empty skeleton. Two documents define
the project. Read them before making changes:

- `docs/DESIGN.md`: behaviour, storage format and architecture. This is the source of truth.
- `docs/PLAN.md`: milestones M0–M6. Each one ends with a "Verify" step that must pass.

Work through the milestones in order. If an implementation decision conflicts with DESIGN.md,
update DESIGN.md in the same change rather than letting the two drift apart.

## Environment and commands

The toolchain comes from Nix (`flake.nix`, using rust-overlay stable with clippy and
rust-analyzer), and direnv loads it through `.envrc`. Run commands inside the dev shell
(`nix develop`, or automatically through direnv).

Project commands are recipes in the `justfile`, not devshell commands, so they also work
without Nix. Add new project commands there.

- `just web`: `trunk serve` in `crates/typer-ui`, on http://127.0.0.1:1420
- `just serve`: runs `trunk build`, then `cargo run -p typer-server`, on http://127.0.0.1:3000.
  The server serves `crates/typer-ui/dist`; `TYPER_ADDR` and `TYPER_UI_DIR` override the address
  and the bundle directory.
- `just desktop`: `cargo tauri dev` in `apps/typer-desktop`. Tauri starts `trunk serve` itself
  and loads the UI from port 1420.
- `just check`: `cargo clippy --all-targets --all-features`
- `just fmt`: `cargo fmt --all`
- `just worktree <name>`: creates a git worktree at `../typer-<name>` and copies `.env` and
  `.claude/settings.local.json` into it
- `cargo check --workspace` builds everything natively, including typer-ui.
- `just test` runs `cargo nextest run` and passes arguments through. For one test, use
  `just test -p <crate> <test_name_filter>`.

Two places hold dev shell configuration. `flake.nix` holds the toolchain (including the
`wasm32-unknown-unknown` target) and packages. `devshell.toml` holds project-local env vars; it
sets `CLAUDE_CONFIG_DIR` to `.claude-config/`, which is gitignored, and `RUST_BACKTRACE=1`.

**wasm-bindgen version pin:** the `wasm-bindgen` crate is pinned with `=` in the root
`Cargo.toml` to match `wasm-bindgen-cli_0_2_130` in `flake.nix`. Bump both together, or trunk
fails with a schema-version mismatch.

The desktop app icons in `apps/typer-desktop/icons/` are generated from `icon.svg` by
`cargo tauri icon icon.svg`. Delete the generated `android/`, `ios/` and Windows Store
`Square*`/`StoreLogo` files afterwards.

## Planned architecture (DESIGN.md §5)

```
crates/typer-core     Pure logic: document model, editor state machine, motions, layout/pagination,
                      Markdown read/write. NO I/O; must build for native and wasm32.
crates/typer-store    DocumentStore trait + FsStore (atomic write via temp+rename, content-hash versions)
crates/typer-ui       Leptos CSR app; Backend trait with HttpBackend / TauriBackend (+ in-memory for M2)
crates/typer-server   Axum: serves UI bundle + JSON API (/api/docs, PUT needs If-Match, 409 on conflict)
apps/typer-desktop    Tauri 2; commands call typer-store directly
```

Invariants that span crates:

- **All editing logic belongs in typer-core.** The UI turns DOM events into an `InputEvent` enum
  and renders the layout that core computes. The editor (`Mode::Typing` / `Mode::StrikeCmd`) has
  to stay testable without a UI.
- **The document is never browser-editable.** Do not use `contenteditable`. One hidden `<input>`
  acts as a keystroke sink. Every `beforeinput` is cancelled with `preventDefault` and mapped by
  `inputType`. Spans carry `data-b`/`data-off` attributes so the native selection can be mapped
  to core positions.
- **Markdown round-trips exactly.** The parser/serializer is hand-written; do not swap in a
  Markdown library. Unsupported block and inline constructs pass through as verbatim content,
  byte-for-byte. Property tests (`proptest`) check `parse(serialize(doc)) == doc`.
- **Multi-user seams.** Every store call takes `(UserId, DocId)`. FsStore lays files out under
  `<data>/<user>/`, and the Axum auth extractor returns `UserId("default")` for now.
- **Positions** are `(block index, char offset)`. The `c` motion counts grapheme clusters with
  `unicode-segmentation`.

Some features are permanent non-goals and must not be added, even as conveniences: deleting or
rewriting text, moving the cursor back, undo/redo, paste or drag-and-drop, spell check, and
formatting beyond bold and italic. DESIGN.md §1 has the full list.
