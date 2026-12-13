# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project status

typer is a typewriter-style writing app: text can only be appended at the end, and the only
correction is a permanent strike-through. It is written entirely in Rust, with a Leptos/WASM UI
that ships as a self-hosted web app (Axum) and a macOS desktop app (Tauri 2).

**No code exists yet.** The repo has only the Nix dev shell and the two documents that define the
project. Read them before making changes:

- `docs/DESIGN.md`: behaviour, storage format and architecture. This is the source of truth.
- `docs/PLAN.md`: milestones M0–M6. Each one ends with a "Verify" step that must pass.

Work through the milestones in order. If an implementation decision conflicts with DESIGN.md,
update DESIGN.md in the same change rather than letting the two drift apart.

## Environment and commands

The toolchain comes from Nix (`flake.nix`, using rust-overlay stable with clippy and
rust-analyzer), and direnv loads it through `.envrc`. Run commands inside the dev shell
(`nix develop`, or automatically through direnv).

- `check`: `cargo clippy --all-targets --all-features`
- `dev`: `cargo watch -x run`
- `worktree <name>`: creates a git worktree at `../typer-<name>` and copies `.env` and
  `.claude/settings.local.json` into it
- Tests use nextest: `cargo nextest run`, or one test with `cargo nextest run -p <crate> <test_name_filter>`

Two places hold dev shell configuration. `flake.nix` holds the toolchain, packages and the
devshell commands. `devshell.toml` holds project-local env vars; it sets `CLAUDE_CONFIG_DIR` to
`.claude-config/`, which is gitignored, and `RUST_BACKTRACE=1`. M0 still has to add the
`wasm32-unknown-unknown` target, `trunk`, `wasm-bindgen-cli`, `cargo-tauri` and the
`serve`/`web`/`desktop` commands to the flake.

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
