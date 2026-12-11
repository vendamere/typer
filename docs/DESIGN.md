# typer — Design

## Philosophy

typer encourages fluid, forward writing by making editing difficult and expensive. It behaves
like a typewriter: you can only add text at the end, and the only correction available is
striking text through. Real editing is expected to happen later, in another app or on paper.
Text written in typer should be intentional and thoughtful.

## 1. Goals and non-goals

### Goals

- Fluid forward writing with no in-app editing beyond strike-through.
- A minimal display with an 80s terminal look.
- Documents stored as plain, simplified Markdown that other editors can open, and that typer can
  read back in to continue writing.
- A self-hosted web app and a desktop app built from one codebase.

### Permanent non-goals

These follow from the philosophy and are not planned at any point:

- Deleting or rewriting text in-app, or moving the cursor back into written text.
- Undo/redo of typing.
- Spell check, autocorrect, grammar or style suggestions.
- Formatting beyond bold and italic (no authoring of headings, lists, links, etc.).
- Paste or drag-and-drop of text into the document. Text should be intentional; if you need
  to paste, do it in another editor.
- Real-time collaborative editing of one document by several people.

### Non-goals for v1 only

Planned or possible later:

- Multiple user accounts and authentication (the seams are built in now — see §5).
- IME support (input method editors for composed input: Chinese/Japanese/Korean, dead-key
  accents). v1 must not preclude it.
- Linux and Windows desktop builds, mobile, a terminal (TUI) version.
- Storage connectors (Google Docs, etc.).
- Themes and fonts beyond the default phosphor theme.
- Un-strike or a grace window after striking (only if real use shows a need).
- Printing (see §7).

## 2. Writing model

### Typing

- The cursor is always at the end of the document. Typing appends.
- Enter starts a new paragraph.
- Cmd/Ctrl+B and Cmd/Ctrl+I toggle bold and italic for text typed *after* the toggle. Existing
  text can never be reformatted.

### Strike-through

Strikes are permanent within typer. Struck text is kept and saved as `~~text~~`; clean it up in
another editor.

There are three ways to strike text:

1. **Mouse selection.** Select written text with the mouse and press Backspace, Delete or Enter.
   The selection is struck through; the cursor does not move. This works on earlier pages too.
2. **Backspace with no selection.** Strikes the previous unstruck character. Holding Backspace
   repeats.
3. **Strike commands.** Press Esc, then an optional count, then a motion.

### Strike commands

`Esc [count] motion` — the count defaults to 1. While a command is pending, the status line
shows it (for example `STRIKE 3_`). Any key that isn't a digit or motion, or Esc again, cancels
the command.

| Motion | Strikes | Notes |
|--------|---------|-------|
| `c` | characters | Counted in grapheme clusters. |
| `w` | words | Whitespace-delimited; punctuation belongs to the word. A partly typed word counts as 1. |
| `s` | sentences | Back to the previous `.`, `!` or `?` followed by whitespace, or to the paragraph start. A partly typed sentence counts as 1. |
| `p` | paragraphs | The current paragraph, or the previous one if the current one is empty. Whether a count is allowed is configurable. |

Rules:

- Counts measure back from the cursor over **all** text, including already-struck text. So a
  repeated `Esc w` strikes the same word again (a no-op) rather than the word before it. The
  config option `strike.count_skips_struck` (default `false`) switches to counting only unstruck
  text.
- Plain Backspace is different: it always targets the previous *unstruck* character, so holding
  it keeps moving backwards.
- Whitespace between struck words is struck too, so adjacent strikes merge into one span
  (`~~a b c~~`, not `~~a~~ ~~b~~ ~~c~~`).
- Only `p` crosses paragraph breaks. Other motions stop at the start of the current paragraph,
  which also keeps the Markdown valid.
- **Large-strike safety.** The range isn't known until the motion key is pressed, so a preview
  can't be shown in advance. Strikes up to one paragraph apply immediately. A strike spanning
  more than one paragraph is shown as a highlighted preview and needs Enter to confirm (Esc
  cancels). The threshold is configurable (`strike.confirm_threshold`).

### Keyboard reference

| Key | Action |
|-----|--------|
| Any printable key | Append text |
| Enter | New paragraph (strikes the selection if there is one) |
| Backspace / Delete | Strike the selection; with no selection, Backspace strikes the previous unstruck character |
| Cmd/Ctrl+B | Toggle bold for subsequent text |
| Cmd/Ctrl+I | Toggle italic for subsequent text |
| Esc | Enter strike-command mode / cancel a pending command |
| `⌥⌫` (Alt+Backspace) | Same as `Esc w` |
| `⌘⌫` (Cmd+Backspace) | Same as `Esc p` |
| ← / → | Flip to the previous / next page |

Blocked: paste, drag-and-drop, undo/redo, select-all, and any other browser editing shortcuts.

## 3. Display

```
┌────────────────────────────────────────────────────────────────────────┐
│                                                                        │
│  The rain had stopped by the time she reached the station, but the     │
│  platform was still slick and ~~shining~~ gleaming under the lamps.    │
│                                                                        │
│  She checked the board twice. The last train had gone.                 │
│                                                                        │
│  There was nothing to do but walk **home**█                            │  ← carriage line
│                                                                        │
│                                                                        │
│  [B]                                     saved · p.3 · 1,204 words     │  ← status line
└────────────────────────────────────────────────────────────────────────┘
```

- A monospace grid, 72 columns wide with about 30 lines per page (both configurable).
- The line being typed (the carriage line) sits at a fixed height about two-thirds of the way
  down. Text scrolls up past it.
- ← and → flip whole pages backward and forward. Typing snaps the view back to the current page.
- Pages are a view concept only; they are not stored in the file.
- Themes are defined with CSS custom properties. The default theme is "phosphor": green on
  black, with optional glow and scanlines. The monospace font is bundled so the desktop app works
  offline. Additional themes are swappable CSS files.
- In the mock-up, bold is switched on: `**home**` stands for text rendered bold on screen (no
  asterisks are shown), and `[B]` is the bold indicator.

### Status line

The status line sits at the bottom of the screen and cannot be selected. It has two parts:

- **Mode indicators (left), always visible while active:**
  - `[B]` while bold is on, `[I]` while italic is on (`[B][I]` for both).
  - `STRIKE 3_` while a strike command is pending, replaced by `ENTER to strike · ESC to cancel`
    while a large strike is waiting for confirmation.
- **Document info (right), fades while you type** and returns after a pause: save state
  (`saved`, `saving…`, `changed elsewhere — reload`), page number and word count. A save
  conflict stays visible until it is resolved.

The cursor also reflects the current style: it is drawn bold and/or slanted while bold or italic
is on, so the mode is visible where you are typing, not only in the status line.

## 4. Storage format

### Markdown subset

- Paragraphs separated by blank lines.
- `**bold**`, `*italic*`, `~~strike~~` (GitHub-flavoured strikethrough).
- Backslash escapes for literal `*`, `_`, `~` and `\`.

A small hand-written parser and serializer live in the core crate (rather than a full Markdown
library) so that files round-trip exactly.

### Passthrough for unsupported Markdown

Files may have been edited elsewhere and contain Markdown typer doesn't support. That content is
preserved, never rewritten:

- **Block constructs** (headings, lists, block quotes, code blocks, tables) load as read-only
  verbatim blocks, shown dimmed, and are saved back byte-for-byte.
- **Inline constructs** (links, code spans, inline HTML) inside a paragraph become opaque
  verbatim tokens and are saved back unchanged.

### Saving

- Autosave only: about 2 seconds after typing stops, and whenever the window loses focus or is
  hidden.
- Each save writes the whole file atomically (write to a temporary file, then rename).
- **External-edit detection.** typer records a version (a content hash) when it loads a file. If
  the file has changed since then — for example because it was edited in another app, or is open
  in another typer window — the save is refused, autosave stops, and typer shows
  "changed elsewhere — reload".

## 5. Architecture

Everything is Rust. The UI is a Leptos client-side app compiled to WebAssembly.

```
crates/typer-core     Pure logic: document model, editor state machine, motions,
                      layout/pagination, Markdown read/write. No I/O; builds native and wasm.
crates/typer-store    DocumentStore trait + FsStore (native filesystem).
crates/typer-ui       Leptos app. Backend trait with HttpBackend and TauriBackend.
crates/typer-server   Axum server: serves the typer-ui bundle and a JSON API.
apps/typer-desktop    Tauri 2 app (macOS in v1); its commands call typer-store directly.
```

### Core model

- `Document { blocks: Vec<Block> }`
- `Block::Paragraph(Vec<Run>)` or `Block::Verbatim(String)`
- `Run { text, bold, italic, struck }`, plus an inline verbatim token variant.
- Positions are `(block index, char offset)`. The `c` motion counts grapheme clusters using
  `unicode-segmentation`.

### Editor state machine

- `Mode::Typing` or `Mode::StrikeCmd { count, preview }`.
- Input arrives as an `InputEvent` enum (`Text`, `Enter`, `Backspace`, `Esc`, `ToggleBold`,
  `ToggleItalic`, `StrikeRange`, …). This keeps the editor independent of any UI and easy to test.

### Layout

Layout lives in the core crate. It wraps paragraphs into visual lines (each a char range) and
groups lines into pages. The UI only renders the result. Layout takes the column width and line
height as parameters so printing can reuse it later.

### UI input handling

The document is never editable by the browser, so there is no built-in editing behaviour to
fight.

- The document is rendered as read-only HTML (no `contenteditable`). Each text span is tagged
  with `data-b` (block) and `data-off` (char offset).
- One hidden `<input>` holds keyboard focus and acts only as a keystroke sink. Autocorrect,
  autocapitalisation and spellcheck are switched off on it, and it is cleared after every event.
- Its `beforeinput` events are handled by `inputType` (`insertText`, `insertParagraph`,
  `deleteContentBackward`, `insertFromPaste`, …). Every one is cancelled with `preventDefault`
  and mapped to an `InputEvent`; anything not on the list is dropped.
- `keydown` handles Esc, the arrow keys and the formatting shortcuts, and blocks browser editing
  shortcuts.
- Selection is native browser selection on read-only text. When a strike key is pressed,
  `getSelection()` is mapped to a core range using the data attributes.
- Composition (IME) events are finalised safely, so full IME support can be added later.

### Server API (JSON)

| Method | Path | Purpose |
|--------|------|---------|
| `GET` | `/api/docs` | List documents |
| `POST` | `/api/docs` | Create a document |
| `GET` | `/api/docs/{id}` | Fetch Markdown plus its version |
| `PUT` | `/api/docs/{id}` | Save; requires `If-Match: <version>`, returns `409` on conflict |

### Multi-user seams

Cheap to add now, so accounts can come later without restructuring:

- A `UserId` newtype; every store call takes `(UserId, DocId)`.
- An Axum auth extractor that currently always returns `UserId("default")`.
- FsStore lays files out under `<data>/<user>/`.
- Future storage connectors (Google Docs, etc.) implement `DocumentStore`.

### Configuration

`typer.toml`:

| Key | Default | Meaning |
|-----|---------|---------|
| `columns` | 72 | Line width |
| `lines_per_page` | 30 | Page height |
| `autosave_ms` | 2000 | Autosave debounce |
| `theme` | `"phosphor"` | Theme name |
| `strike.paragraph_count` | `true` | Allow a count before `p` |
| `strike.count_skips_struck` | `false` | Counts skip already-struck text |
| `strike.confirm_threshold` | 1 paragraph | Larger strikes need Enter to confirm |

## 6. Platforms

- **v1:** self-hosted web (Axum) and macOS desktop (Tauri).
- **Next:** Linux and Windows desktop via Tauri.
- **Later:** a terminal version (ratatui over typer-core) and mobile (Tauri 2).

Opening documents: on desktop, a command-line argument or a native file picker; on the server,
a minimal terminal-styled document list.

## 7. Future options

Documented here, not built in v1.

- **Printing for paper-and-pencil review** (the first post-v1 feature). Printing goes through the
  browser/webview with a dedicated `@media print` stylesheet, so it works in both the web and
  desktop apps. Options: single or double line spacing, show or hide struck text, paper size,
  optional line numbers, and wide margins for notes. Printouts are always dark ink on white
  paper, whatever the screen theme. Print pagination is separate from screen pages.
- **Backspace as the strike-command leader** (`⌫3w`), with a configurable time window before
  digits typed after Backspace are treated as ordinary text.
- Flipping the default of `strike.count_skips_struck`.
- Un-strike or a grace window, if real use shows a need.
- IME support, typewriter sounds, word goals and timers, more themes, storage connectors, and
  real authentication.
