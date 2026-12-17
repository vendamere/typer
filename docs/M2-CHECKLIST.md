# M2 manual checklist

Run `just web`, then go through this in **Safari** and **Chrome** at http://127.0.0.1:1420.
Safari matters most, as the desktop app uses the same engine. Nothing is saved: a reload starts
again.

## Needs a real keyboard, mouse or OS feature

These can't be automated, so start here.

- [X] Dead keys: Option+E then E types one `é`. Option+E then Esc, or then Space, behaves sanely.
- [ ] Dead key straight after selecting text with the mouse: note whether the accent composes.
- [ ] Press and hold `e`, then choose an accent with a number, with a click, and with the arrows
      then Enter: each gives one `é`-style letter in place of the `e`.
- [ ] Press and hold `e`, then Esc (also after moving with the arrows): one plain `e`, no strike.
- [ ] Press and hold `e`, click on the page to close the menu, then Enter: a new paragraph. Esc
      then starts a strike command.
- [ ] Type `e`, then a dead key (Option+E) and Esc, then choose `é` any way: it is added after
      the `e`, never in its place.
- [X] Double-tap Space after a word: two spaces, not a full stop.
- [X] Text replacement, smart quotes and autocorrect change nothing.
- [ ] The emoji picker types one emoji.
- [ ] Dictation: note what happens.
- [X] Holding Backspace repeats smoothly. Holding a letter does what macOS does: the accent menu.
- [ ] The accent menu and emoji picker open next to the text being typed, in Safari and Chrome.
- [ ] In the accent menu, the arrows, number keys and Esc don't flip pages, type digits or start
      a strike command.
- [X] Cmd+V, Edit → Paste and dropping text from another app all type nothing.
- [ ] Edit → Undo and Edit → Select All from the menu bar change nothing in the document, both
      with the focus in the input and after drag-selecting a word: Select All selects nothing,
      so Backspace then strikes no more than it would have, and a letter typed is added.
- [X] Switching to another app and back leaves typing working.

## Typing and formatting

- [X] The carriage line stays put and text scrolls up past it.
- [X] Enter starts a paragraph; empty paragraphs and leading spaces are kept.
- [X] Cmd+B and Cmd+I show `[B]` and `[I]`, change the cursor and style only new text.
- [X] The document info fades while typing and returns after a pause, with the right word count.

## Every strike path

- [X] Backspace strikes one character, skipping spaces, and stops at the start of the paragraph.
- [ ] Backspace takes out spaces and tabs at the end of the paragraph. Held, it stops before the
      word; pressed again, it strikes. Pressing Option during the hold strikes nothing.
- [ ] At the margin: type to column 72, then spaces. Each space typed or taken out moves the
      cursor (the first to the start of the next line).
- [ ] Backspace straight after an accidental Enter puts the cursor back at the end of the
      paragraph before. Held over blank paragraphs, it stops before the word.
- [X] Option+Backspace strikes a word. Cmd+Backspace does nothing.
- [X] `Esc` then each of `c`, `w`, `s`, `p`, with and without a count.
- [X] Esc, or any other key, cancels a pending command and isn't typed.
- [X] Select with the mouse, then each of Backspace, Delete and Enter. Holding the key strikes
      nothing more.
- [X] Double-click and triple-click selections strike what was highlighted.
- [ ] `Esc 3p` previews. The arrows page through it, the mouse can't select, Enter strikes and
      Esc cancels.

## Paging (open with `?sample`)

- [X] ← reaches the first page, → returns to the live view and typing snaps back.
- [X] A selection strike on an earlier page stays on that page.
- [X] Verbatim blocks are dimmed and can't be struck; a link is struck whole.

## Blocked shortcuts

- [X] Cmd+A, Cmd+Z, Shift+Cmd+Z, Cmd+X and Cmd+S do nothing.
- [X] Cmd+Left doesn't leave the page. Tab doesn't move focus.
- [ ] Tab types 8 spaces, and holding it types no more. Shift+Tab does nothing.
- [X] Ctrl+H and Ctrl+K do nothing.

## To decide after writing with it for a while

- [X] **Backspace over whitespace** (DESIGN.md §2): decided after testing. Backspace takes out
      whitespace at the end of the document, paragraph breaks included.
- [X] **Spaces at the margin:** decided. One space may hang past the margin; any more wrap onto
      the next line, and the cursor follows (DESIGN.md §3).
- [X] **Paragraph spacing:** decided. Kept as it is: an empty paragraph leaves three blank lines.
