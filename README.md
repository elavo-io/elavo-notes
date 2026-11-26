# Elavo Notes

Notes is the Elavo desktop's notes app: a pile of short documents with a list and an editor in one window. The app is Elavo Notes, the app id is `io.elavo.Notes`, and the name everywhere in the OS (menus, launcher, window title) is just **Notes**.

It is written in Rust with GTK 4, on the same footing as Elavo Files, System Settings, Music and Archive Utility: windows, title bars and window buttons come from the GTK theme, the window buttons sit over the sidebar, and the app follows the system light and dark setting. Dark is the look it is drawn for.

## What works

- **Storage:** one Markdown file per note in `$XDG_DATA_HOME/elavo/notes/` (`ELAVO_NOTES_DIR` overrides it). The files are the only store, so a home backup keeps readable documents. A note's title is its first line, and the file is named after it (`Grocery list.md`, then `Grocery list 2.md`). The file's modification time is the note's date. Saves go to a hidden temporary file that is renamed over the note.
- **Window:** the note list (title, date, first words) in the sidebar with search and a count, the editor on the right with the note's date above it. It opens on the newest note.
- **Editing:** Rich mode (the default) hides the Markdown marks and shows headings, bold, italic, code, quotes, lists and checklists; View → Plain Markdown styles the source but leaves the marks visible. The text on disk stays Markdown. The Format menu covers headings, bold, italic, lists and checklists.
- **Folders and tags:** File → New Folder…, View → Show Folders, and `#tags` in the note body.
- **Autosave:** a moment after you stop typing, and when you switch notes, close the window or quit. Changing the first line renames the file. A new note left empty is removed when you move on.
- **Rename:** File → Rename… (F2), or right-click a note. It changes the first line and the file name.
- **Delete:** File → Delete Note… (Ctrl+Backspace), the trash button, or right-click. It asks first and moves the file to the desktop Trash, where Files can put it back.
- **Search:** every word you type must appear in the title or text, ignoring case. Ctrl+F jumps to the search field.
- **Share:** Send with LocalSend… (through Elavo Files), Email Note…, and Export… to `.md`, `.txt` or `.pdf`.
- **Other changes:** when the window becomes active again, it picks up notes changed by another program.

Notes exports File, Edit, Format and View through GtkApplication's menubar, for Folio's global menu. It has no Notes (app-name) menu, no Quit and no Window menu, because the panel draws those.

## Not built yet

Pinning, attachments and inline images, stylus ink, wrapping strings for translation, and sync between Elavo machines. Notes is local only: it has no account and talks to no server.

## Settings

The editor mode (`rich` or `markdown`) is stored in `~/.config/elavo/notes.toml`.

## Build and test

```
cargo build
cargo test
```

`scripts/install` installs a release build (`DESTDIR` and `PREFIX` are honored), the way the image build does for the other apps.

To try it on sample notes without touching your own: `cargo run -p elavo-notes-core --example seed_sample -- /tmp/scratch/notes`, then `ELAVO_NOTES_DIR=/tmp/scratch/notes elavo-notes`. Flags for screenshots and testing: `--open TITLE`, `--search TEXT`, `--new`, `--rename`, `--delete`, `--folders`, `--rich`, `--markdown`.

The storage tests and the editor styling tests run offline. One more test drives the real window (autosave and rename by title, removing an empty note, rename, search with no results, moving a note to the Trash). It needs a display, so it is ignored by default; run it only on a nested headless compositor, never your real session, with a scratch `XDG_DATA_HOME`:

```
WAYLAND_DISPLAY=<nested socket> XDG_DATA_HOME=/tmp/scratch/data cargo test -p elavo-notes -- --ignored --test-threads=1
```

## Layout

- `crates/elavo-notes-core`: document storage, folders, tags, settings and search. No GTK.
- `crates/elavo-notes`: the GTK app.
- `data/`: the `.desktop` file and icons.

## License

MIT. See [LICENSE.md](LICENSE.md).
