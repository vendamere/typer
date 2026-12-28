# M4 manual checklist

Run `cargo tauri build` in `apps/typer-desktop` and use
`target/release/bundle/macos/typer.app`. To keep test documents out of `~/Documents/typer`, start
it from a terminal: `TYPER_DATA_DIR=/tmp/typer-test …/typer.app/Contents/MacOS/typer-desktop`.

The app uses WebKit, so the keyboard section of [M2-CHECKLIST.md](M2-CHECKLIST.md) is worth going
through here as well as in Safari.

## Documents and windows

- [ ] The app opens on the document list. Naming a new document opens it in its own window, and
      the list shows it when brought forward.
- [ ] Opening a document that is already open brings its window forward.
- [ ] Open a document with `view`, then click its name in the list: its window becomes writable.
- [ ] Delete an open document's file in Finder, and make a new document of the same name from the
      list: its window shows the new, empty document.
- [ ] A document called `notes.txt` opens like any other.
- [ ] Typing shows `saving…`, then `saved`, and the file holds the text.
- [ ] With the network off, the font is still IBM Plex Mono.

## Opening files

- [ ] File → Open… opens a `.typer` file from another folder, and saves to that file.
- [ ] `typer file.typer` in a terminal opens it, both when the app is running and when it isn't.
- [ ] Double-clicking a `.typer` file in Finder opens it, both when the app is running and when it
      isn't (then without the document list). So does dropping one on the Dock icon.
- [ ] Tag a `.typer` file in Finder, open it and type: the tag is still there once it is saved.
- [ ] A missing file, or one that isn't a `.typer` file, says why.

## Closing

- [ ] Type, then press ⌘W at once: the window closes and the file holds everything.
- [ ] The same with ⌘Q, with two documents open.
- [ ] Type, then press ⌘Q twice quickly: it quits without a warning.
- [ ] Make a document's folder read-only (`chmod 555`), type, and press ⌘W: it says why it can't
      save. Keep Open carries on. Close Anyway closes, and opening the document again brings the
      text back.
- [ ] Close a window and open its document again: it can be written straight away.

## Markdown

- [ ] File → Import Markdown… makes a document named after the file and opens it. Headings and
      links are dimmed. Importing it again makes `<name> 2`.
- [ ] Type, then File → Export as Markdown… at once: the exported file includes what was typed.
- [ ] Export is greyed out while the document list is in front.

## Menus

- [ ] Edit has no Undo, Cut, Paste or Select All. ⌘V, ⌘Z and ⌘A do nothing. ⌘C copies.
- [ ] ⌘B and ⌘I still toggle bold and italic.
