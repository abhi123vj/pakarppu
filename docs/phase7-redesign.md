# Phase 7: redesigned popup

Tested in the isolated GNOME Shell 50.1 session on Wayland, in light and dark mode and on an 800×600 screen. Not yet
run on the live desktop, nor in an X11 session.

## Structure

| File | Purpose |
|---|---|
| `src/history/content.rs` | Recognises links, paths, code and commands, for display and filters only |
| `src/history/search.rs` | Search ranking and highlighting |
| `src/ui/item.rs` | Groups, and the difference between two lists |
| `src/ui/thumbnails.rs` | Loads the images of rows on or near the screen |
| `src/ui/preview.rs`, `src/ui/editor.rs` | Large picture, text editor |

## Decisions worth knowing

- **The content type is not stored.** It is guessed from the first 300 characters each time, so better rules also
  apply to old entries, and a wrong guess cannot damage anything.
- **Search order:** the whole phrase, then all words, then words with letters left out. Skipped letters only match
  within the first 300 characters. The other two cover the whole text.
- **The newest entry is selected when the popup opens**, not the first pinned one.
- **Deleted entries are hidden for six seconds** and then wiped. Quitting or restarting wipes them at once.
- **Editing replaces an entry** by plain text, because its HTML would no longer match. The popup stays open while
  the editor is open, even without the focus.
- **All recording rules are sent as one message** and are known before the first copy is read. Before, a quick pause
  and resume could be applied in the wrong order.
- **A copy that makes a decoder panic is reported** and does not end the recording.
- **The database is upgraded to version 3** at the first start. Older versions of the application refuse to open it.

## Left out

- Link previews with content from the web: they would send copied addresses to other computers.
- A limit for the total size of the history. Only the number and age of entries are limited.

## Validation

    cargo fmt --check && cargo clippy --all-targets && cargo test
    cargo build --all-targets
    spikes/harness/run.sh popup.py pick     # and the other parts listed in run.sh
