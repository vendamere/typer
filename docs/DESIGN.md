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
- Documents stored in a simple, exact plain-text format, with Markdown import and export for
  working on them in other apps.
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
- Enter starts a new paragraph. Empty paragraphs are allowed, to break up sections or leave
  space for notes when editing later.
- Spaces typed at the start of a paragraph are kept (to indent or centre a title, for example).
  See §4 for how both are stored.
- Cmd/Ctrl+B and Cmd/Ctrl+I toggle bold and italic for text typed *after* the toggle. Existing
  text can never be reformatted.

### Strike-through

Strikes are permanent within typer. Struck text is kept and saved as `~~text~~`; clean it up in
another editor.

There are three ways to strike text:

1. **Mouse selection.** Select written text with the mouse and press Backspace, Delete or Enter.
   The selection is struck through; the cursor does not move. This works on earlier pages too.
2. **Backspace with no selection.** Strikes the previous unstruck character, skipping
   whitespace. Holding Backspace repeats. Like the motions below, it stops at the start of the
   current paragraph.
3. **Strike commands.** Press Esc, then an optional count, then a motion.

**Open question: Backspace over whitespace.** Whitespace can't be struck, so Backspace skips it
and a mistyped extra space (an accidental double tap) can't be corrected. Letting Backspace
remove trailing whitespace may be an acceptable exception to "no deleting". Revisit once the UI
(M2) can be tried in practice.

### Strike commands

`Esc [count] motion` — the count defaults to 1 (a count of 0 also means 1; counts are capped at
9999). While a command is pending, the status line shows it (for example `STRIKE 3_`). Any key
that isn't a digit or motion, or Esc again, cancels the command; the cancelling key is not typed.
A mouse-selection strike still applies while a command is pending.

| Motion | Strikes | Notes |
|--------|---------|-------|
| `c` | characters | Counted in grapheme clusters, after skipping trailing whitespace. |
| `w` | words | Whitespace-delimited; punctuation belongs to the word. A partly typed word counts as 1. |
| `s` | sentences | Back to the previous `.`, `!` or `?` followed by whitespace, or to the paragraph start. A partly typed sentence counts as 1. |
| `p` | paragraphs | The current paragraph, or the previous one if the current one is empty. Verbatim blocks are skipped and not counted. Whether a count is allowed is configurable; when it isn't, a count is ignored. |

Rules:

- Counts measure back from the cursor over **all** text, including already-struck text. So a
  repeated `Esc w` strikes the same word again (a no-op) rather than the word before it. The
  config option `strike.count_skips_struck` (default `false`) switches to counting only unstruck
  text.
- Plain Backspace is different: it always targets the previous *unstruck* character, so holding
  it keeps moving backwards.
- Whitespace between struck words is struck too, so adjacent strikes merge into one span
  (`~~a b c~~`, not `~~a~~ ~~b~~ ~~c~~`). Whitespace at the edges of a strike is never struck.
  The same rule applies to bold and italic: whitespace has no style of its own and takes the
  styles shared by the text on both sides.
- Only `p` crosses paragraph breaks. Other motions stop at the start of the current paragraph,
  which keeps each strike inside one paragraph.
- Strikes cover whole grapheme clusters and whole verbatim tokens, and never touch verbatim
  blocks.
- **Large-strike safety.** The range isn't known until the motion key is pressed, so a preview
  can't be shown in advance. Strikes up to one paragraph apply immediately. A strike spanning
  more than one paragraph is shown as a highlighted preview and needs Enter to confirm (Esc or
  any other key cancels). The threshold is configurable (`strike.confirm_threshold`). Only
  paragraphs where the strike covers text count; selection strikes never need confirming.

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

- A monospace grid, 72 columns wide with about 30 lines per page (both configurable). Text
  wraps at whitespace; wide (East Asian) characters take two columns. Line breaks inside a
  paragraph written in another editor are kept as line breaks.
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
  (`saved`, `saving…`, `changed elsewhere — reload`), page number and word count (struck words
  and verbatim blocks are not counted). A save conflict stays visible until it is resolved.

The cursor also reflects the current style: it is drawn bold and/or slanted while bold or italic
is on, so the mode is visible where you are typing, not only in the status line.

## 4. Storage format

typer stores documents in its own plain-text format (`.typer`), which is exact for everything
typer can express. Other formats are for exchange: Markdown is imported and exported, with the
losses listed below. Further formats can be added later at whatever fidelity they allow.

### Native format (`.typer`)

```
typer 1
    Chapter 1

The rain had stopped by the time she *reached* the station.
The platform was ~shining~ gleaming under the _lamps_.
See `[the docs](https://example.com)` for more.
>|# A heading imported from Markdown
>|- and a list
```

- The first line is a header with the format version, `typer 1`.
- Lines end with `\n`; when reading, `\r\n` does too. Any other carriage return stays in its
  line, read as a space in text and as a line break in Markdown source (a token or verbatim
  block), so a document never holds one. A file whose lines end with a carriage return alone
  (classic Mac OS) is refused rather than read as one line.
- Every following line is one block. Spaces are stored exactly as typed, and an empty line is an
  empty paragraph.
- In a paragraph, `*`, `_` and `~` *toggle* bold, italic and strike-through. Because they are
  toggles rather than pairs, any combination can be written, including styles that cross
  (`*a _b* c_`). All styles end at the end of the line.
- `\` escapes a literal `\`, `*`, `_`, `~` or `` ` ``, and a `>` at the start of a paragraph.
- `` `...` `` is an inline verbatim token (see below). Inside it, `` \` ``, `\\` and `\n` (a line
  break) are escaped.
- Lines starting with `>|` are a read-only verbatim block, holding the rest of the line as
  Markdown source. Consecutive `>|` lines form one block.

The format is plain text, so it can be read, diffed and (carefully) edited in any text editor.
Hand-edited files are read leniently: unclosed toggles end at the end of the line, and a
backslash before any other character is literal.

### Verbatim content

Content typer can't author is kept, shown dimmed and read-only, and exported unchanged (apart from
closing a block left open, see below):

- **Verbatim blocks**: Markdown block constructs (headings, lists, block quotes, code blocks,
  tables, HTML blocks).
- **Verbatim tokens**: Markdown inline constructs inside a paragraph (links, images, footnotes,
  code spans, autolinks, inline HTML, entities, hard line breaks), and stray characters that
  Markdown gives a meaning to but that don't form a construct, such as an unmatched `*` or the
  underscores in `snake_case`.

Verbatim content can only come from an import. Tokens are struck whole; blocks can't be struck.

### Markdown import and export

A small hand-written importer and exporter live in the core crate (rather than a full Markdown
library) so that verbatim content passes through byte-for-byte.

- Supported syntax: `**bold**`, `*italic*`, `~~strike~~` (GitHub-flavoured), and backslash
  escapes. `__bold__` and `_italic_` are imported too.
- Export writes one canonical form: `*`/`**` for emphasis, adjacent spans merged (`*a* *b*`
  becomes `*a b*`), one blank line between blocks, `\n` line endings and a final newline. Text is
  escaped where Markdown would misread it: always for `\`, `*`, `_`, `~`, `` ` ``, `[` and `]`;
  for `<`, `&`, `!` and `(` only where they would start a tag, entity, image or link, and `:`
  where it would end a link definition's label; and for block markers (`#`, `>`, `-`, `+`, `1.`,
  …) at the start of a line.
- Markdown can't store leading spaces or empty paragraphs. Export writes leading spaces as
  no-break spaces (U+00A0) and an empty paragraph as a line holding one no-break space; import
  turns both back. A paragraph of a single space (or only of hard breaks) is therefore written,
  and imported, as an empty one.
- When bold and italic cross inside a word (italic on, bold on, italic off, with no whitespace),
  Markdown emphasis can't express it; that paragraph is exported with bold and italic made
  uniform per word. Text and strikes are always exported exactly (apart from whitespace).
- A stray marker that can't be written back unescaped without changing the meaning (next to an
  emphasis marker, or where soft line breaks join into what looks like a block) is ordinary text
  on import, and is exported escaped. It reads the same. Export first tries changing only the
  strays that collide, one at a time (up to four), before changing all of them.
- Import only produces what export can write, so the losses above are applied when importing:
  emphasis that crosses inside a word in a way export can't write is shown uniform per word
  straight away. Importing, exporting and importing again never changes anything.
- Editing an import (striking part of it, typing after it) can put tokens where Markdown can't
  hold them. Export then keeps text and strikes above all: it may turn a hard break into a space
  or, as a last resort, escape constructs such as links to text (with emphasis made uniform per
  word, which can always be written). Export only writes paragraphs it has read back. (A paragraph that no fallback could write would be written unchecked rather than lose
  its text. None is known, and debug builds panic on one, so the property tests would find it.)
- An imported code fence or raw HTML block (a comment, `<pre>`, …) that is never closed would
  swallow whatever came after it. When something follows one, export adds the line that closes
  it: the only change export makes to a verbatim block. Import doesn't track containers, so this
  is only done where the opener is certainly open: it starts a chunk (after a blank line, or at
  the start of the block) and is indented by less than 2 columns, so it can't be inside a list
  item or HTML block. Elsewhere (a fence inside a list item, say) the block is left as it is,
  and what follows can still be swallowed. The same goes where renderers disagree about what is
  open: cmark-gfm (GitHub, CommonMark 0.29) doesn't read `<textarea` or `<!` and a lowercase
  letter as opening a raw HTML block, or end a `<pre>`, `<script>` or `<style>` block at
  `</textarea>` (any of the other three end tags ends any of them, as CommonMark says).
- The editor adds an empty paragraph to type into after a final verbatim block. After a block
  left open, certainly or not, it isn't exported: it would be swallowed, growing the block on
  every save. So such an untouched import is exported byte-for-byte. After any other verbatim
  block it is: `# Title` exports with an empty paragraph after it.
- Import reads `\r\n` and a lone `\r` as line endings, and a file holding only an empty
  paragraph as a new document.
- Import turns soft line breaks into spaces (typer wraps text itself) and drops a line break
  made with two trailing spaces; one made with a trailing backslash is kept as a token.
  Consecutive verbatim chunks are merged into one verbatim block.
- Emphasis is matched with CommonMark's delimiter algorithm, but flanking only looks at
  whitespace (not punctuation). Other renderers may show markers literally in rare cases next to
  punctuation (for example `**"a"**b`).

Exporting a document and importing it again gives back the same document, apart from these
losses.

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
                      layout/pagination, the native file format, Markdown import/export.
                      No I/O; builds native and wasm.
crates/typer-store    DocumentStore trait + FsStore (`.typer` files on the native filesystem).
crates/typer-ui       Leptos app. Backend trait with HttpBackend and TauriBackend.
crates/typer-server   Axum server: serves the typer-ui bundle and a JSON API.
apps/typer-desktop    Tauri 2 app (macOS in v1); its commands call typer-store directly.
```

### Core model

- `Document { blocks: Vec<Block> }`
- `Block::Paragraph(Paragraph)` or `Block::Verbatim(String)`. A `Paragraph` holds `Vec<Run>`
  and keeps it in canonical form (merged runs, whitespace styled only by its neighbours), so
  equal-looking paragraphs compare equal.
- `Run { kind, text, style }`, where `kind` is `Text` or `Verbatim` (an inline verbatim token)
  and `style` is `{ bold, italic, struck }`.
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
| `GET` | `/api/docs/{id}` | Fetch the document (native format) plus its version |
| `PUT` | `/api/docs/{id}` | Save; requires `If-Match: <version>`, returns `409` on conflict |
| `POST` | `/api/docs/import` | Create a document from uploaded Markdown |
| `GET` | `/api/docs/{id}/export.md` | Download the document as Markdown |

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
a minimal terminal-styled document list. Both can import a Markdown file as a new document and
export a document as Markdown.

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
