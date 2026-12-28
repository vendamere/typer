# typer — Design

## Philosophy

typer encourages fluid, forward writing by making editing difficult and expensive. It behaves
like a typewriter: you can only add text at the end, and the only correction available is
striking text through (apart from two small finishing touches: backspacing out trailing
whitespace and choosing an accent). Real editing is expected to happen later, in another app or on paper.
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

- Deleting or rewriting text in-app, or moving the cursor back into written text. There are
  exactly two exceptions (§2): Backspace takes out whitespace at the end of the document,
  paragraph breaks included, and choosing from the system's accent menu finishes the key press
  that opened it.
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
- Tab types spaces, 8 by default. They are ordinary spaces: typer doesn't store tab characters
  (an option to type real ones may come later, see §7).
- Holding a key does what the system does with it: on macOS, holding a letter opens the accent
  menu instead of repeating it, so typer doesn't promise that letters repeat.
- Spaces typed at the start of a paragraph are kept (to indent or centre a title, for example).
  See §4 for how both are stored.
- Cmd+B and Cmd+I on macOS (Ctrl+B and Ctrl+I elsewhere) toggle bold and italic for text typed
  *after* the toggle. Existing text can never be reformatted.

### Accent menu

On macOS, holding a letter opens a menu of accents, and choosing one replaces the letter. This
is allowed as the only exception to "no rewriting", because it is one key press finishing:

- only the character just typed,
- only before any other input (typing, any other key press including a dead key, a strike,
  paging, the mouse),
- only with an accented form of the same letter (`e` to `é`, also `a` to `æ`, `s` to `ß` and the
  like), and only once. A choice the menu offers that isn't in typer's table is dropped, never
  added after the letter.

Closing the menu with Esc or Enter leaves the letter as it is and does nothing else. Closing it
with the mouse, or by switching to another app, leaves Esc and Enter as ordinary keys.

### Strike-through

Strikes are permanent within typer. Struck text is kept and saved as `~~text~~`; clean it up in
another editor.

There are three ways to strike text:

1. **Mouse selection.** Select written text with the mouse and press Backspace, Delete or Enter.
   The selection is struck through; the cursor does not move. This works on earlier pages too.
2. **Backspace with no selection.** Strikes the previous unstruck character, skipping
   whitespace, unless the document ends in whitespace, which it takes out first (below).
   Holding Backspace repeats. Like the motions below, it only strikes within the current
   paragraph.
3. **Strike commands.** Press Esc, then an optional count, then a motion.

### Backspace over whitespace

Whitespace can't be struck, and taking it out is a small formatting change that doesn't invite
editing, so it is the only exception to "no deleting". Paragraph breaks count as whitespace,
because Enter can be a reflex for a quick typist.

- With whitespace at the end of the current paragraph, Backspace removes one character of it.
  A Tab is eight spaces, so it comes out a space at a time.
- In an empty paragraph, Backspace takes out the break: the paragraph before becomes the current
  one and typing carries on at its end.
- Only there. Whitespace and breaks with anything after them, struck text included, stay, so
  this can never reach back past something written. Verbatim content stays too: an imported hard
  line break, say, and the empty paragraph after a verbatim block, which is the only place to
  type.
- Holding Backspace takes out the whole run of spaces and breaks and stops: striking the word
  before it needs a new press, because a strike can't be taken back.
- Nothing else removes whitespace: strike commands, `⌥⌫` and selection strikes skip it as before.

### Strike commands

`Esc [count] motion` — the count defaults to 1 (a count of 0 also means 1; counts are capped at
9999). While a command is pending, the status line shows it (for example `STRIKE 3_`). Any key
that isn't a digit or motion, or Esc again, cancels the command; the cancelling key is not typed.
A mouse-selection strike still applies while a command is pending, up until a large strike is
being previewed.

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
- Plain Backspace is different: when it strikes, it always targets the previous *unstruck* character, so holding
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
  any other key cancels). The exceptions are ← and →, which flip pages without cancelling, so
  the whole preview can be looked at. Selection is cleared and switched off during a preview, so
  Enter always means "confirm". The threshold is configurable (`strike.confirm_threshold`). Only
  paragraphs where the strike covers text count; selection strikes never need confirming.
- **A held key finishes one thing.** When a key strikes a selection, or completes, previews or
  cancels a command, its auto-repeats are ignored. (Otherwise holding Backspace after a selection
  strike would carry on striking at the cursor.) Repeats are also ignored once a modifier pressed
  during the hold would change what they do: Option pressed while Backspace takes out spaces
  would otherwise strike a word.

### Keyboard reference

| Key | Action |
|-----|--------|
| Any printable key | Append text |
| Enter | New paragraph (strikes the selection if there is one) |
| Tab | Type 8 spaces (`tab_width`). Holding it doesn't repeat |
| Backspace / Delete | Strike the selection; with no selection, Backspace takes out trailing whitespace and breaks, or else strikes the previous unstruck character |
| `⌘B` on macOS, Ctrl+B elsewhere | Toggle bold for subsequent text |
| `⌘I` on macOS, Ctrl+I elsewhere | Toggle italic for subsequent text |
| Esc | Enter strike-command mode / cancel a pending command |
| `⌥⌫` (Alt+Backspace); also Ctrl+Backspace outside macOS | Same as `Esc w` |
| ← / → | Flip to the previous / next page |

There is deliberately no shortcut for `Esc p`: striking a paragraph should take a deliberate
command, and `⌘⌫` and Ctrl+Backspace are habits from editors where they can be undone. `⌘⌫` does
nothing.

On macOS only Cmd is a shortcut key; Ctrl+letter (the system's Emacs-style editing keys) does
nothing.

Blocked: paste, drag-and-drop, undo/redo, select-all, and any other browser editing shortcuts.
Only the mouse selects text: a selection started any other way (Edit → Select All from the menu
bar, for one) is cancelled, so one key can't strike everything on screen.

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
- Whitespace fills a line up to the margin, and one character more may hang past it: the space
  before the next line's first word. Any whitespace after that starts the next line, and a cursor
  after a hanging space is shown at the start of the next line. So every space typed or taken out
  at the end moves the cursor; if one didn't, the Backspace pressed again because nothing seemed
  to happen would strike for good.
- The line being typed (the carriage line) sits at a fixed height about two-thirds of the way
  down. Text scrolls up past it.
- The live view follows the carriage line. ← and → flip through fixed pages: ← from the live
  view shows the nearest page with text that has scrolled out of sight, and → past the last such
  page returns to the live view. Typing, Esc and strikes at the cursor snap back to the live
  view; a selection strike stays on the page.
- A selection can only cover the text on screen.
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
- **Document info (right), fades while you type** and returns after a pause: the document's
  name, save state (`saved`, `saving…`, `offline — not saved`, `not saved — <reason>`,
  `view only`), page number and word count (struck words and verbatim blocks are not counted).
  With nothing to save to (`?sample`) the save state reads `not saved`.
  While paging, the page reads `p.2/5`.

Above the status line, one row holds notices that stay until the page is reloaded: why a
document is view-only, with a link to take over or write, and where unsaved text went when a
save was refused (§4, "Conflict copies").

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
  and what follows can still be swallowed. The same goes for `<!` and a lowercase letter, which
  only opens a raw HTML block from CommonMark 0.30 on (cmark-gfm, used by GitHub, follows 0.29).
  A `<pre>`, `<script>`, `<style>` or `<textarea>` block ends at any of those four end tags, as
  CommonMark says.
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
- Only a change is saved. Opening a document and leaving it, or switching away from it, never
  rewrites the file (a hand-edited file would otherwise be rewritten in canonical form).
- **External-edit detection.** typer records a version (a content hash) when it loads a file. If
  the file has changed since then (edited in another app, or saved by another typer tab after
  it took over, below), the save is refused. Text that couldn't be saved is never thrown away:
  see "Conflict copies".
- The version is the SHA-256 of the file's bytes. A save names the version it is based on; the
  store compares it with the file on disk and renames the new file into place under one lock,
  so two saves through typer can never both succeed from the same version. Another editor
  writing the file in the instant between that comparison and the rename can still be
  overwritten, since no lock covers programs that don't know about typer.
- A save is rejected if it doesn't parse, so the store never writes a broken file. A file that
  doesn't parse (hand-edited, or not a typer file at all) is still listed and can be fetched;
  whoever opens it reports the error. A save through a symlink writes next to its target and
  keeps the link. A save keeps the file's permissions and, on macOS, its Finder tags and
  comments, access control list and creation date.

### Writing and viewing

One place writes a document at a time; any number view it. Typing is permanent, so a key
pressed by accident in a second tab, while paging through to look something up, must not
change the document, and must not lock out the tab that is really writing.

- **Viewing** (`/v/{id}`) is read-only: no input and no cursor, nothing a key press can change
  (← and → still page). It needs no permission and gets in nobody's way. It picks up new saves
  by polling every 5 seconds, staying on the page being looked at if it still exists.
- **Writing** (`/d/{id}`) needs the document's *lease*. Opening a document claims it; every
  save and a renewal every 20 seconds keep it. While another tab, window or device holds it,
  the document opens view-only, with "being written elsewhere — view only · take over". A tab
  keeps its lease token in `sessionStorage`, so reloading it claims its own lease back.
- **Taking over** is a link, never a key, so a stray key press in a viewing tab can't do it. It
  moves the lease (`/d/{id}?take_over`). The tab that had it finds out at its next save or
  renewal and drops to view mode, keeping any unsaved text as a conflict copy.
- A writing tab with nothing unsaved picks up a version saved elsewhere (another editor, say)
  at its next renewal, and carries on from it.
- **A lease lapses, but isn't released.** After 60 seconds without a save or renewal (a closed
  laptop, a lost connection) anyone may claim it without taking over. Until someone does, its
  holder carries on with the same token, so a laptop that slept while nobody touched the
  document saves what it wrote offline as if nothing happened. A tab gives its lease up when it
  closes. Leases are kept in the server's memory; after a restart the next save claims the lease
  again.
- The lease says who may write; the version says whether anything was written in between. A
  holder coming back online renews its lease, which returns the current version, and then
  saves against the version it last saved: if someone else wrote meanwhile, the save is refused
  as a conflict. Neither check alone is enough: the lease can't see another editor, and the
  version alone would let a stray key press in a second tab lock out the first.
- While offline, writing carries on and the status line reads `offline — not saved`; saving is
  retried at each renewal and when the browser comes back online. The tab keeps unsaved text
  in `localStorage`, with the version it carries on from, so a closed tab or a flat battery
  doesn't lose it. It is written at each autosave pause and when the page is hidden or closed,
  never on every key (which would cost a pass over the document). Opening the document again
  resumes that text if it carries on from the stored version and the tab gets the lease, and
  otherwise saves it as a conflict copy. Closing a tab with changes not yet saved asks first.

### Conflict copies

When a save is refused (the file changed elsewhere, or the lease was taken over), the unsaved
text is saved as a new document, `<name> (conflict <YYYY-MM-DD HH.MM>)` (` 2`, ` 3`, … if that
name is taken), and the current version opens view-only. Both are in the document list, to be
merged in another editor. Nothing typed in typer is ever discarded.

### Where documents live

A document's id is its file name without `.typer`, so files stay recognisable in other
editors: `<data>/<user>/<id>.typer`. An id can't be empty, start with a dot, start or end with
whitespace, or contain `/`, `\`, `:` or a control character, and is at most 200 bytes.
Temporary files are hidden (`.<name>.<pid>-<n>.tmp`) and never listed. The server's data
directory is `TYPER_DATA_DIR`, defaulting to `$XDG_DATA_HOME/typer` (`~/.local/share/typer`).

The desktop app keeps its library directly in `~/Documents/typer`, without a folder per user.
With `TYPER_DATA_DIR` set it uses `<data>/default` instead, the same folder as a server with
that setting. It also opens a `.typer` file from any other folder and edits it in place: each
folder is a store of its own, so a conflict copy is saved beside the original. Links are
followed first, so a file is one document however it is reached. Leases are kept in each
program's memory, so they don't stop the app and a server writing one document at once; the
version check still does, and the later save becomes a conflict copy.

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
- The editor keeps a running word count for the blocks before the current paragraph. A new
  paragraph adds the finished one's count and a strike adjusts it for the paragraphs it changed,
  so only the current paragraph is counted on each key. It always equals a full count (property
  tested).
- Input arrives as an `InputEvent` enum (`Text`, `Enter`, `Backspace`, `Esc`, `ToggleBold`,
  `ToggleItalic`, `StrikeRange`, `ReplaceTyped`, …). This keeps the editor independent of any UI and easy to test.

### Layout

Layout lives in the core crate. It wraps paragraphs into visual lines (each a char range) and
groups lines into pages. The UI only renders the result. Layout takes the column width and line
height as parameters so printing can reuse it later.

Each block wraps independently and edits only change the end of the document (typing, whitespace
and breaks taken out by Backspace, an accent), so after each edit the layout is updated rather
than redone: only the end is wrapped again. This has to happen after every edit, as it can't
catch up on several at once.
Strikes don't affect layout at all. An update always equals a full layout (property tested). So
the cost of a key press grows with the current paragraph, not with the document.

### UI input handling

The document is never editable by the browser, so there is no built-in editing behaviour to
fight.

- The document is rendered as read-only HTML (no `contenteditable`). Each text span is tagged
  with `data-b` (block) and `data-off` (char offset).
- One hidden `<input>` is the keystroke sink for text. Autocorrect, autocapitalisation and
  spellcheck are switched off on it. It sits on top of the cursor, in the same font, because
  the system places the accent menu, emoji picker and input-method windows at the caret of the
  focused input. It ignores the mouse.
- **Text** comes from its `beforeinput` events. Every one is cancelled with `preventDefault`, so
  the input holds only what typer puts in it; `insertText` becomes `InputEvent::Text` and
  everything else but an accent choice is dropped.
- **The accent menu** replaces "the char before the caret", so while a letter can still be
  accented the input holds exactly that letter, lying over it on screen. In an empty input macOS
  would add the accent after the letter instead. A choice arrives selecting that letter: as text
  (`insertText` in Chrome, `insertReplacementText` in WebKit) for a number key or click, or as a
  composition over it for the arrow keys. Chrome passes on the Esc or Enter that closes a menu
  with nothing chosen, so those are ignored while the letter just typed is being held. Any other
  new key press, unless it may belong to an open menu, empties the input and its selection
  first, so text over the letter is always the menu's.
- **Keys that don't type** (Enter, Tab, Backspace, Delete, Esc, the arrows, shortcuts) are handled on
  `keydown`, never through `beforeinput`: WebKit (Safari and the Tauri app) sends no
  `beforeinput` for Enter in an `<input>`, or for Backspace and its variants when the input is
  empty.
- **`keydown` is listened to on the window**, because selecting text with the mouse moves focus
  out of the input, and focusing the input again clears the selection. So a selection keeps
  focus until a key is pressed: a strike key maps `getSelection()` to a core range using the
  data attributes, and a key that types moves focus to the input during `keydown`, in time for
  that key to be typed.
- **Composition** (dead keys, accents, IME) can't be cancelled and the engines commit it in
  different ways, so its text is taken from `compositionend` alone. The input is reset only
  then, because changing it mid-composition aborts it. `keydown`s belonging to a composition
  (`isComposing`, or key code 229) are left alone. Full IME support can be added later.

### Server API (JSON)

| Method | Path | Purpose |
|--------|------|---------|
| `GET` | `/api/docs` | List documents: `[{"id", "modified"}]`, `modified` in Unix milliseconds |
| `POST` | `/api/docs` | Create a document: `{"id", "content"?}` (empty without content); `201`, `409` if it exists, `422` if the content doesn't parse |
| `GET` | `/api/docs/{id}` | Fetch `{"id", "content", "version"}` (content in native format); `304` for a matching `If-None-Match` |
| `PUT` | `/api/docs/{id}` | Save `{"content"}`; requires `If-Match: <version>` and `Typer-Lease: <token>` (`428` without either). `409` with `lease_lost` if another holder has the lease, `conflict` if the version is stale; `422` if it doesn't parse |
| `POST` | `/api/docs/{id}/lease` | Claim or renew the lease: `{"lease"?, "take_over"?}` → `{"lease", "version"}`; `409 leased` if another live holder has it |
| `DELETE` | `/api/docs/{id}/lease` | Give the lease up (`Typer-Lease`); `204` |
| `POST` | `/api/docs/import` | Create a document from uploaded Markdown (not built yet) |
| `GET` | `/api/docs/{id}/export.md` | Download the document as Markdown (not built yet) |

Versions travel as strong `ETag`s. Errors are `{"error": code, "message"}`, and a conflict adds
the current `"version"`. A save renews its lease, and a save with a token on a free or lapsed
lease claims it, so a server restart costs nothing. A viewing tab can poll with `If-None-Match` and gets an empty `304`
until the document changes. Bodies up to 64 MB are accepted. Besides the API, the server
serves the UI bundle, with `index.html` for the UI's routes `/d/{id}` (writing) and `/v/{id}`
(viewing, read-only). Until there are accounts it should only listen on loopback; it warns when
it doesn't.

### Desktop app

- `TauriBackend` calls Tauri commands that mirror the server API, with the same error codes, so
  autosave, leases, viewing and conflict copies are the web app's own code.
- The document list and each open document have a window each. The UI navigates with the same
  links as on the web; the app intercepts them, and one that leads to another document (or to the
  list) opens that window, or brings it forward if it is open. If that window can't write its
  document (it is view-only, or the document was deleted and made again) and it was opened to
  write, it opens the document afresh: the app sends a `typer-write` event, which a page that can
  write handles. The app knows which folder each
  window's documents are in, so the UI still names a document by its id alone. Unsaved text in
  `localStorage` is kept under the folder and the id.
- **Closing a window or quitting saves first.** The app sends the page a `typer-flush` event and
  waits for its `flushed` command. If the text can't be saved, it says why and asks whether to
  close anyway. When quitting, no saved document closes until every other is saved or given up;
  then each is saved once more as it closes, since text can be typed in one window while another
  saves or asks. Quit is typer's own menu item for this reason. Quitting from the Dock, logging out and shutting down
  can't be held up this way (the windowing library doesn't pass the question on), so they can
  lose what was typed in the last couple of seconds before the autosave.
- When a window goes, the app gives up its lease, whether or not its page did.
- The menu bar has Documents, Open, Import Markdown, Export as Markdown and Close. Edit has only
  Copy, so the system's Undo, Paste and Select All aren't there at all. An export saves first,
  then writes the stored document. An import makes a new document in the library, named after
  the file; a byte order mark at the start of the file is dropped.
- A second launch (`typer file.typer` in a terminal) hands its files to the app already running.

### Multi-user seams

Cheap to add now, so accounts can come later without restructuring:

- A `UserId` newtype; every store call takes `(UserId, DocId)`.
- An Axum auth extractor that currently always returns `UserId("default")`.
- FsStore lays files out under `<data>/<user>/` (or, for the desktop app, directly in a folder).
- Future storage connectors (Google Docs, etc.) implement `DocumentStore`.

### Configuration

`typer.toml`:

| Key | Default | Meaning |
|-----|---------|---------|
| `columns` | 72 | Line width |
| `lines_per_page` | 30 | Page height |
| `tab_width` | 8 | Spaces typed by Tab |
| `autosave_ms` | 2000 | Autosave debounce |
| `theme` | `"phosphor"` | Theme name |
| `strike.paragraph_count` | `true` | Allow a count before `p` |
| `strike.count_skips_struck` | `false` | Counts skip already-struck text |
| `strike.confirm_threshold` | 1 paragraph | Larger strikes need Enter to confirm |

## 6. Platforms

- **v1:** self-hosted web (Axum) and macOS desktop (Tauri).
- **Next:** Linux and Windows desktop via Tauri.
- **Later:** a terminal version (ratatui over typer-core) and mobile (Tauri 2).

Opening documents: on desktop, the document list, a command-line argument, a native file picker
or Finder (typer registers the `.typer` file type); on the server,
a minimal terminal-styled document list at `/`, most recently changed first, each with a link
to view it, and a line to name a new document. The desktop app can import a Markdown file as a
new document and export a document as Markdown (on the server this isn't built yet). On the server every page is its own URL (`/`,
`/d/{id}`, `/v/{id}`), and moving between them is a full page load, so each page starts from
what the server has.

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
- An option for Tab to type real tab characters (they would need tab stops in layout, and an
  encoding that survives Markdown at the start of a paragraph).
- Un-strike or a grace window, if real use shows a need.
- IME support, typewriter sounds, word goals and timers, more themes, storage connectors, and
  real authentication.
