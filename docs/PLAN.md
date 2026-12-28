# typer — Plan

Milestones for building typer as described in [DESIGN.md](DESIGN.md). Each milestone ends with
something runnable and tested.

## M0 — Workspace and tooling

- Create a Cargo workspace with `crates/typer-core`, `crates/typer-store`, `crates/typer-ui`,
  `crates/typer-server` and `apps/typer-desktop`.
- Extend `flake.nix`: add the `wasm32-unknown-unknown` target to the Rust toolchain, plus
  `trunk`, `wasm-bindgen-cli` and `cargo-tauri`.
- Add devshell commands: `serve` (run the server), `web` (`trunk serve`), `desktop`
  (`cargo tauri dev`).

**Verify:** `nix develop` works; `cargo check --workspace` passes; `trunk build` produces an
empty Leptos app.

## M1 — typer-core

- Document model (blocks, runs, verbatim blocks and tokens).
- Editor state machine and `InputEvent` handling: typing, paragraphs, bold/italic toggles.
- Strikes: selection ranges, Backspace, strike commands with all four motions, span merging,
  `count_skips_struck`, confirm threshold.
- Layout and pagination, parameterised by column width and line height.
- The native `.typer` file format (exact for every document).
- Markdown import and export, including passthrough of unsupported constructs.

**Verify:** unit tests for each motion and its edge cases (partial words/sentences, paragraph
boundaries, already-struck text, repeated commands); property tests with `proptest` (every
document round-trips through the native format; Markdown export then import gives back the
document apart from the documented losses; verbatim content passes through byte-for-byte);
`cargo nextest run`.

## M2 — typer-ui (standalone)

- Render pages as read-only HTML with the carriage line, the status line (bold/italic indicators,
  pending strike command, save state, page, word count) and a cursor styled by the current mode.
- Hidden input with `beforeinput` and `compositionend` for text; window `keydown` for every key
  that doesn't type; block paste, drag-and-drop, undo and select-all.
- Selection strike (selection → core range).
- Strike-command mode with status-line display and the preview/confirm step for large strikes.
- Page flipping with ← / →.
- Phosphor theme with the bundled font.
- In-memory backend so the UI runs without a server.
- Try Backspace over whitespace in practice and settle the open question in DESIGN.md §2.
  (Settled: Backspace takes out whitespace at the end of the document, paragraph breaks included.)

**Verify:** `trunk serve` and work through [the manual checklist](M2-CHECKLIST.md) in Chrome and
Safari (typing, formatting, every strike path, paging, blocked shortcuts); `wasm-bindgen-test`
for the DOM ↔ offset mapping (`just test-ui`, part of `just ci`).

## M3 — typer-store and typer-server

- `DocumentStore` trait, `UserId`/`DocId`, `FsStore` with atomic writes and content hashing.
- Axum server: JSON API, static serving of the UI bundle, auth extractor returning the default
  user. Editing leases, so one place writes a document while others view it (DESIGN.md §4).
- Markdown import and export endpoints. (Deferred: M3 covers `.typer` documents first, the
  store and API, then the UI.)
- `HttpBackend` in the UI: autosave (debounce + blur/hide, only when changed), leases (claim,
  renew, take over, release on close), the read-only view (`/v/{id}`, polling), conflict copies,
  offline writing with unsaved text kept in browser storage, and the document list.

**Verify:** API tests using Axum's `oneshot`; DOM tests for the document page (`just test-ui`);
then [the manual checklist](M3-CHECKLIST.md) in Chrome and Safari: write in the browser, open the
document in a second tab and confirm it is view-only and that typing there changes nothing, take
over and confirm the first tab drops to view mode with its unsaved text kept as a conflict copy,
and change the file in another editor and confirm unsaved text becomes a conflict copy.

## M4 — typer-desktop (macOS)

- Tauri 2 app wrapping typer-ui, with Tauri commands backed by `FsStore`.
- `TauriBackend` in the UI.
- The document list over a library folder (`~/Documents/typer`), and a window per document.
- Open a document from a command-line argument, a native file picker or Finder, and edit it in
  place wherever it is.
- Save before closing a window or quitting.
- Import a Markdown file and export a document as Markdown via native file dialogs.
- Bundled font, so the app works offline.

**Verify:** `cargo tauri dev` runs; `cargo tauri build` produces a `.app` that opens and saves a
`.typer` file, and imports and exports Markdown; then [the manual checklist](M4-CHECKLIST.md).

## M5 — Configuration and polish (completes v1)

- `typer.toml` with the options listed in DESIGN.md §5.
- README covering install, usage and the keyboard reference.

**Verify:** each option visibly changes behaviour.

## M6 — Printing (post-v1)

- `@media print` stylesheet and a print-options dialog: single/double spacing, show/hide struck
  text, paper size, line numbers, wide margins.

**Verify:** print preview and PDF output look correct in the browser and in the Tauri app.

## Later

- Linux and Windows builds in CI.
- Terminal (TUI) version.
- IME support.
- Storage connectors.
- Multi-user authentication.
