# M3 manual checklist

Run `just serve` and go through this in **Safari** and **Chrome** at http://127.0.0.1:3000.
Documents are stored in `TYPER_DATA_DIR` (default `~/.local/share/typer/default/`); keep a
terminal open there to watch the files. For live reload while working on the UI, run the server
with `cargo run -p typer-server` and `just web` alongside it: http://127.0.0.1:1420 passes `/api`
through to the server.

The DOM tests (`just test-ui`) cover the same flows against an in-memory backend, and a
headless-Chrome run against the real server covered writing, a second tab, taking over and an
outside edit. What's left needs a real browser, a real keyboard or a real network.

## Documents

- [ ] `/` lists documents, most recently changed first. Naming a new one opens it for writing.
- [ ] A name that's taken, or not allowed (`../x`, `.hidden`), says why and opens nothing.
- [ ] A document with spaces or accents in its name opens, saves, and shows its name in the
      status line.
- [ ] `/d/nope` and `/x` say there is no such document or page, with a link back.

## Saving

- [ ] Typing shows `saving…`; about 2 seconds after stopping it reads `saved`, and the file
      holds the text.
- [ ] Opening a hand-edited file and leaving it without typing doesn't rewrite it (check its
      modified time).
- [ ] Switching to another app, or another tab, saves straight away.
- [ ] Closing the tab within 2 seconds of typing asks first. Closing it anyway and opening the
      document again brings the text back ("recovered text that hadn't been saved").

## Two tabs

- [ ] Open the document in a second tab: it reads "being written elsewhere — view only · take
      over", has no cursor, and typing, Enter, Backspace and `Esc w` there change nothing.
      ← and → still page.
- [ ] Writing in the first tab shows up in the second within about 5 seconds, without moving the
      page being looked at.
- [ ] "take over" in the second tab: it writes, and reloading it doesn't take over again.
- [ ] Typing in the first tab afterwards: it drops to view-only, "taken over elsewhere", and the
      notice names a conflict copy that holds what was typed. The copy is in the list.
- [ ] `/v/{id}` views a document without taking anything from the tab writing it.

## Outside edits

- [ ] With nothing unsaved, change the file in another editor: within about 20 seconds the
      writing tab shows the change and carries on from it.
- [ ] With unsaved text, change the file in another editor: the tab drops to view-only,
      "changed elsewhere", shows the other editor's version, and the unsaved text is in a
      conflict copy. "write" carries on from the new version.

## Offline

- [ ] Stop the server while writing: the status line reads `offline — not saved` and typing
      carries on. Start it again: within about 20 seconds it reads `saved` and the file holds
      everything.
- [ ] Turn off the network (or put the laptop to sleep) for more than a minute while nobody
      else writes: on return, the text saves as if nothing happened.
- [ ] Same, but take over and write from another tab or browser meanwhile: on return, the first
      tab's offline text becomes a conflict copy.
