# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project status

typer is a typewriter-style writing app: text can only be appended at the end, and the only
correction is a permanent strike-through (with two narrow exceptions, below). It is written entirely in Rust, with a Leptos/WASM UI
that ships as a self-hosted web app (Axum) and a macOS desktop app (Tauri 2).

M0 (workspace and tooling) and M1 (typer-core) are done. M2 (typer-ui) is implemented and is
waiting on the rest of its manual checklist (`docs/M2-CHECKLIST.md`). M3 (typer-store,
typer-server and the UI's `HttpBackend`, for `.typer` documents) is implemented and is waiting
on its manual checklist (`docs/M3-CHECKLIST.md`); its Markdown endpoints are deferred. M4 (the
desktop app) is implemented and is waiting on its manual checklist (`docs/M4-CHECKLIST.md`).
Two documents define the project. Read them before making changes:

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

- `just web`: `trunk serve` in `crates/typer-ui`, on http://127.0.0.1:1420. It passes `/api`
  through to a server on port 3000 (`cargo run -p typer-server`). Add `?sample` to the URL for a
  long document with verbatim content and no server.
- `just test-ui`: typer-ui's DOM tests (`crates/typer-ui/tests/dom.rs` for the writing screen,
  `document.rs` for autosave, leases and viewing against `MemoryBackend`) in headless Chrome. The
  flake provides Chrome and chromedriver as a matching pair; `just test` doesn't run these.
- `just serve`: runs `trunk build`, then `cargo run -p typer-server`, on http://127.0.0.1:3000.
  The server serves `crates/typer-ui/dist`; `TYPER_ADDR` and `TYPER_UI_DIR` override the address
  and the bundle directory, and `TYPER_DATA_DIR` where documents are stored (default
  `$XDG_DATA_HOME/typer`, i.e. `~/.local/share/typer`).
- `just desktop`: `cargo tauri dev` in `apps/typer-desktop`. Tauri starts `trunk serve` itself
  and loads the UI from port 1420. Set `TYPER_DATA_DIR` to keep test documents out of
  `~/Documents/typer`. `cargo tauri build` there makes `target/release/bundle/macos/typer.app`.
- `just check`: `cargo clippy --all-targets --all-features`
- `just fmt`: `cargo fmt --all`
- `just ci`: everything CI runs: `cargo fmt --check`, clippy with `-D warnings` (native, plus
  wasm for typer-ui), nextest, `just test-ui` and `trunk build`. GitHub Actions
  (`.github/workflows/ci.yml`) runs it on macOS via `nix develop --command just ci`; macOS
  because the flake only provides Tauri's system dependencies there. Run it before pushing.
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
                      native `.typer` format, Markdown import/export. NO I/O; must build for wasm32.
crates/typer-store    DocumentStore trait + FsStore (`.typer` files, atomic write via temp+rename, content-hash versions) + in-memory editing Leases
crates/typer-ui       Leptos CSR app; Backend trait with HttpBackend / TauriBackend (+ in-memory for M2)
crates/typer-server   Axum: serves UI bundle + JSON API (/api/docs, PUT needs If-Match + Typer-Lease, 409 on conflict)
apps/typer-desktop    Tauri 2; commands call typer-store directly. `folders.rs` has the document
                      logic without Tauri; `windows.rs` maps UI links to windows and saves on close
```

Invariants that span crates:

- **All editing logic belongs in typer-core.** The UI turns DOM events into an `InputEvent` enum
  and renders the layout that core computes. The editor (`Mode::Typing` / `Mode::StrikeCmd`) has
  to stay testable without a UI.
- **The document is never browser-editable.** Do not use `contenteditable`. One hidden `<input>`
  is the sink for text only: every `beforeinput` is cancelled and only `insertText` (plus the
  accent menu's replacement, below) is used, and
  composed text comes from `compositionend`. Spans carry `data-b`/`data-off` attributes so the
  native selection can be mapped to core positions. Keep the input on top of the cursor
  (`Session::caret`): the system opens the accent menu and input-method windows at its caret.
- **Keys that don't type are handled on window `keydown`.** Don't move them to `beforeinput`:
  WebKit doesn't send it for Enter, or for Backspace in an empty input, and the input doesn't
  have focus while text is selected. Don't clear or refocus the input mid-composition either.
  Test input changes in Safari as well as Chrome; the DOM tests use synthetic events and can't
  catch these engine differences.
- **Trailing whitespace is the only deletion.** Backspace removes one whitespace char from the
  end of the current paragraph (`Paragraph::pop_whitespace`) or, if that paragraph is empty, the
  break before it (`Editor::remove_break`): never verbatim content, the paragraph after a
  verbatim block, or whitespace with anything after it. Nothing else removes anything. Don't
  widen it.
- **The accent menu is the only rewrite.** `InputEvent::ReplaceTyped` may turn the letter just
  typed into an accented form of itself, once, before any other input (DESIGN.md §2). Don't
  widen it. It needs the hidden input to hold exactly that letter (`Writer`'s `sync_sink`): in
  an empty input the macOS menu appends the accent instead of replacing.
- **No shortcut strikes a paragraph.** `Esc p` is the only way; don't add an alias.
- **A key press must not cost a pass over the document.** `Editor::word_count` and
  `Layout::update` both rely on edits only changing the end of the document (appending, or the
  two exceptions), or restyling it. Text and the block count can both shrink: never take an
  unchanged length to mean unchanged text, and call `Layout::update` after every single edit
  (it can't catch up on a batch). Anything new that
  changes a block before the current paragraph must adjust the running count, and anything that
  replaces the document (opening, reloading) needs a new `Editor` and a full `layout()`. In the
  UI, read each visible block once, not once per row.
- **The native format is the source of truth.** Documents are stored as `.typer` files
  (`format.rs`, DESIGN.md §4), which must round-trip every document exactly; property tests
  check `format::parse(&format::serialize(&doc)) == Ok(doc)`. Markdown is only import/export
  (`markdown/`) and may lose things, as listed in DESIGN.md §4. Its importer and exporter are
  hand-written so unsupported constructs pass through byte-for-byte; do not swap in a Markdown
  library. Run the full `typer-core` suite after changing `format.rs`, `markdown/` or `model.rs`.
- **Canonical paragraphs.** `Paragraph` (in `model.rs`) normalizes its runs on every change:
  whitespace never has a style of its own. The Markdown exporter relies on this to place markers
  next to non-whitespace. `markdown/inline.rs` renders several marker encodings, and
  `markdown/block.rs` keeps the first that imports back exactly.
- **Never emit Markdown that hasn't been read back.** `markdown/block.rs::write_paragraph` is the
  only writer of paragraphs: it verifies through the block importer and otherwise steps down
  `FALLBACKS`, none of which may change text or strikes. Import uses the same function, which is
  what makes `import(export(import(src))) == import(src)`. Commit any `*.proptest-regressions`
  seeds that a failing run saves.
- **Multi-user seams.** Every store call takes `(UserId, DocId)`. FsStore lays files out under
  `<data>/<user>/`, and the Axum auth extractor returns `UserId("default")` for now. The desktop
  app uses `FsStore::folder`, one store per folder with files directly in it.
- **Closing a desktop window goes through `windows::close`**, which has the page save first
  (`typer-flush` → `flushed`), and quitting through `windows::quit`. Don't add a path that destroys a document's window, or exits,
  without it, and don't use Tauri's predefined Quit item, which can't wait.
- **Positions** are `(block index, char offset)`. The `c` motion counts grapheme clusters with
  `unicode-segmentation`.

Some features are permanent non-goals and must not be added, even as conveniences: deleting or
rewriting text, moving the cursor back, undo/redo, paste or drag-and-drop, spell check, and
formatting beyond bold and italic. DESIGN.md §1 has the full list. The only exceptions to "no
deleting or rewriting" are trailing whitespace and the accent menu, above.
