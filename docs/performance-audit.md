# Performance, memory and reliability audit

24 December 2026. Pakarppu 0.1.0 with the uncommitted companion work, compared with Copyous 2.1.2.
No application code was changed. The benchmark and raw results are in [bench/](../bench/README.md).

Every number is **measured** unless it is marked *estimate* or *not proven*.

**Update, 26 December 2026:** R4, R5 and P12 are fixed for 0.2.3. Image files are written completely or not at all, and
decoding is limited to 160 MB. Larger pictures are kept without a preview.

**Update, same day:** R1, R2, R3, R8 and R9 are fixed. The findings below describe the state before that. Opening now
includes SQLite's `quick_check`, which took about 1 ms for a normal history and 0.8 s for one of 1 GB, both read from
disk for the first time. `spikes/harness/run.sh recovery.py` tests the fixes.

P1 and P2 are done too. The list starts with 40 rows and grows on the way down, and memory is returned after closing.
Medians on the real graphics card, 3 runs for 200 entries and 1 for 1,000:

| | 200, before | 200, after | 1,000, before | 1,000, after |
|---|---:|---:|---:|---:|
| Memory, hidden | 54 MB | 33 MB | 56 MB | 35 MB |
| First opening | 263 ms | 212 ms | 275 ms | 222 ms |
| Later openings | 115 ms | 64 ms | 131 ms | 62 ms |
| CPU per search key | 51 ms | 36 ms | 132 ms | 34 ms |

With 100 images, hidden memory after 8 openings was 45 MB (3 runs), against 81 MB before (1 run).
`spikes/harness/run.sh popup.py long` and `longselect` test lists of 500 entries.

**P3 is revised: keep Vulkan, but do not load the NVIDIA driver when another card is present.** The figures for Cairo
in section 3 are from a scale of 100 %. At 2560 × 1600, 167 % and 165 Hz it is not smooth enough. Current code with 200
entries, medians of 3 runs, one at a time:

| | Vulkan (today) | Cairo | Vulkan without NVIDIA |
|---|---:|---:|---:|
| Memory, hidden | 37 MB | 20 MB | 27 MB |
| First opening | 215 ms | 101 ms | 150 ms |
| Later openings | 49 ms | 96 ms | 52 ms |
| Late frames, slow scrolling | 0.6 % | 12.8 % | 0.8 % |
| Late frames, fast scrolling | 0.7 % | 6.6 % | 0.0 % |

A frame counts as late after 9.1 ms; 6.1 ms is on time. With Cairo, enlarging a picture also had several frames of 26–70 ms.
At 100 %, both reopened equally fast (45 and 48 ms). The NVIDIA card was awake in all runs.

This is done in `src/graphics.rs`: the NVIDIA driver is left out if the primary card is from Intel or AMD and has a
Vulkan driver, unless the user has chosen a driver, card or renderer with an environment variable. In 3 runs, hidden
memory was 27 MB instead of 37 MB and the first opening took 152 ms instead of 212 ms. No NVIDIA library was loaded and
no NVIDIA device was open, against 7 libraries and 12 open devices before.

## Summary

- **Pakarppu does not leak.** Over 1,800 copies and 60 openings its memory stayed flat. In the same test Copyous grew
  by about 78 MB per 300 copies, inside GNOME Shell.
- **Copyous is still better in two places:** it reopens faster with short histories (17 ms against 65 ms at 50
  entries, 45 ms against 109 ms at 200), and at 50 entries it uses less memory after the first opening.
- **The cost is in the window, not the storage.** Reading 200 entries takes about 1 ms. Building about 200 GTK rows, of
  which seven are visible, takes most of the rest.
- **A prototype shows the available gain.** With 200 entries, hidden memory fell from 54 to 14 MB and reopening from
  109 to 50 ms.
- **Reliability needs work first.** A damaged database, or one image file that cannot be deleted, stops the
  application from starting, and the user sees no message.

Do first: recover from a damaged database (R1), make image cleanup harmless (R2), restart the clipboard thread (R3), fill
the list in steps (P1) and return memory after closing (P2).

## 1. Architecture

| Part | How it works | Assessment |
|---|---|---|
| Clipboard | One thread waits for XFixes events through Xwayland | Good: no polling, 3 s transfer limit, reconnects after 1–30 s |
| History | One thread stores copies; panics are caught | Good, but its queue has no limit |
| Storage | SQLite, images as files | Fast. Deleted text is overwritten on purpose |
| Window | GTK `ListView`, up to 1,000 entries | Main cost of opening and searching |
| Desktop | Tray (`ksni`), portals (`ashpd`), GNOME extension | Tray and portals bring two versions of `zbus` |

No lock is taken while another is held, so no deadlock was found. Waiting for the clipboard thread ends after 5 s
([x11.rs:50](../src/clipboard/x11.rs#L50)). The extension only places the window and presses the paste keys, so an
application crash cannot stop GNOME Shell.

**Dependencies.** 16 direct, 218 in total. `ksni` uses zbus 5 and `ashpd` uses zbus 6. GTK already contains a D-Bus
client (`gio`), so both could be replaced without adding a dependency.

**Checks on the current code:** 60 unit and integration tests, Clippy and formatting pass. So do the sandbox tests run
for this audit: `engine.py`, `clipboard.py`, `popup.py` look, pick, delete, select and damaged, `companion.py` paste and
fallback. The other sandbox tests were not run.

## 2. Comparison with Copyous

Medians of 3 runs in a private GNOME Shell 50.1 with software rendering. Copyous runs inside GNOME Shell, so its memory
is the growth of the shell. For Pakarppu it is the application's own memory; the shell grew by a further 1–3 MB.
"Memory" means anonymous memory, which excludes files shared with other programs.

| | Copyous, 50 | Pakarppu, 50 | Copyous, 500 | Pakarppu, 500 | Pakarppu, 1,000 |
|---|---:|---:|---:|---:|---:|
| Memory before first opening | 22 MB | **9 MB** | 97 MB | **9 MB** | 9 MB |
| Memory after 8 openings, hidden | **24 MB** | 42 MB | 185 MB | **55 MB** | 58 MB |
| Memory after 100 more copies | 41 MB | 42 MB | 209 MB | **60 MB** | 64 MB |
| First opening | **62 ms** | 222 ms ¹ | **319 ms** | 2,923 ms ¹ | 255 ms ¹ |
| Later openings | **17 ms** | 65 ms | 115 ms | **105 ms** | 113 ms |
| Desktop frozen per opening | 13 ms | **2 ms** | 106 ms | **2 ms** | 2 ms |
| CPU for a later search key | **10 ms** | 23 ms | **34 ms** | 104 ms | 113 ms |
| Enter to pasted text | 290 ms | **34 ms** | 321 ms | **49 ms** | 48 ms |
| CPU for 100 copies, whole desktop ² | 545 ms | **292 ms** | 816 ms | **247 ms** | 296 ms |
| Start | 94 ms | about 100 ms ³ | 500 ms | about 100 ms ³ | about 100 ms ³ |
| Desktop frozen at start | 50 ms | not measured | 442 ms | not measured | not measured |

¹ Either about 0.25 s or about 3 s: 3 s in one of three runs at 50 and 1,000 entries, and in two of three at 500. This did
not happen on the real graphics card. See P5.
² Of this, 47 ms is GNOME Shell with neither program.
³ Upper limit, measured in steps of 50 ms. Start used 84–94 ms of CPU.

The largest resident size (RSS) of Pakarppu was 179 MB at 50 entries and 201 MB at 1,000. Most of it is GTK and graphics
driver files, partly shared with other programs. Counting a share of those files (PSS), it used 55 MB hidden at 50
entries and 70 MB at 500.

**Idle CPU.** Pakarppu used 0.5 ms of CPU in 10 s before the first opening and about 2 ms after it, waking two to three
times a second (P4). Copyous's idle use could not be
separated from GNOME Shell's own 60–190 ms.

**Images.** 100 images (2 runs), hidden after 8 openings: Copyous 67 MB, Pakarppu 83 MB. Opening again took 25 ms and 68 ms.

**Large copies.** After a 10 MB text and a 4K picture (2 runs), GNOME Shell had grown by about 135 MB with Copyous.
Pakarppu grew from 9 to 54 MB, and the shell by about 13 MB, against 10 MB with neither program.

**Endurance.** 1,800 copies and 60 openings, history limited to 200, two runs each:

| Copies | 0 | 300 | 600 | 900 | 1,200 | 1,500 | 1,800 |
|---|---:|---:|---:|---:|---:|---:|---:|
| GNOME Shell with Copyous, run 1 (MB) | 144 | 222 | 299 | 376 | 460 | 535 | 615 |
| GNOME Shell with Copyous, run 2 (MB) | 140 | 221 | 299 | 375 | 457 | 532 | 612 |
| Pakarppu, both runs (MB) ⁴ | 9 | 53 | 53 | 53 | 53 | 53 | 53 |

⁴ The first value is before the first opening. GNOME Shell itself stayed at 98–100 MB.

The likely cause in Copyous is that `removeItem` in `clipboardScrollContainer.ts` removes a row without destroying it.
This comes from reading its code and is *not proven*.

**Why Copyous opens faster.** Its rows always exist inside GNOME Shell. The price is memory that grows with the
history and work that blocks the desktop. Pakarppu should keep its separate process and build fewer rows.

**Fairness.** Copyous ran with its JSON storage, as it does here without the optional Gda package, and without its
optional code highlighting. With Gda, storage results may differ. Its default history is 50 entries and its maximum 500.

## 2b. Comparison with CopyQ

Added on 26 December 2026: Pakarppu 0.2.2 (`61de608`) and CopyQ 13.0.0 from Ubuntu 26.04. Medians of 3 runs, three at a
time, on the real graphics card. Do not compare these figures with section 2, which used an older build and software
rendering. Memory is anonymous memory, for CopyQ the sum of its two or three processes.

| | CopyQ, 200 | Pakarppu, 200 | CopyQ, 1,000 | Pakarppu, 1,000 |
|---|---:|---:|---:|---:|
| Memory before first opening | 23 MB | **10 MB** | 23 MB | **10 MB** |
| Memory after 8 openings, hidden | 24 MB | 24 MB | 24 MB | 25 MB |
| Memory after 100 more copies | 37 MB | **25 MB** | 38 MB | **26 MB** |
| First opening | **68 ms** | 161 ms | **66 ms** | 185 ms |
| Later openings | **54 ms** | 63 ms | **53 ms** | 63 ms |
| CPU of the program for a later opening | **5 ms** | 34 ms | **4 ms** | 36 ms |
| CPU of the program for a later search key | **5 ms** | 30 ms | **8 ms** | 37 ms |
| Enter to pasted text | 114 ms | **34 ms** | 112 ms | **35 ms** |
| CPU of the program for 100 copies | 2,672 ms | **86 ms** | 2,644 ms | **128 ms** |

| | CopyQ | Pakarppu |
|---|---:|---:|
| 100 images: memory hidden after 8 openings | **24 MB** | 31 MB |
| 100 images: first and later openings | **81** and **55 ms** | 166 and 62 ms |
| Copy of a 10 MB text: CPU, highest memory | 579 ms, 265 MB | **31 ms, 38 MB** |
| Copy of a 4K picture: CPU, highest memory | 7,014 ms, 243 MB | **102 ms, 76 MB** |
| Memory after both large copies | 183 MB | **53 MB** |

- **Pakarppu is much cheaper when something is copied**, above all something large, and pastes sooner.
- **CopyQ opens faster and uses less CPU for opening and searching.** About 19 ms of each opening is the `copyq` command
  that a GNOME shortcut has to start.
- **Memory is a draw** once the window has been opened, except after many or large copies.

**Fairness.** CopyQ ran through Xwayland. As a native Wayland program it recorded none of 5 copies made in another
window, because GNOME gives programs in the background no access to the clipboard. Its default settings were kept, except
for the history size, no question on exit, and hiding instead of minimizing its window, as there is no tray in the
sandbox. GNOME's permission to paste was granted before measuring. Pakarppu used its extension, which needs none.
Search differs: Pakarppu also finds words with letters left out. All 100 copies were recorded by both programs in every
run. The memory of Xwayland is not included.

**Newer CopyQ versions were not tested.** 13.0.0 is what Ubuntu 26.04 has. Since 14.0.0, CopyQ brings a GNOME Shell
extension that watches the clipboard, so it may no longer need Xwayland, and these results may not apply. The current
version is 17.0.0.

## 3. Memory and CPU findings

### Measured effect of each change

Real graphics card, 200 entries, medians of 3 runs, hidden after 6 openings.

| Variant | Memory | RSS | First opening | Later openings | CPU per search key |
|---|---:|---:|---:|---:|---:|
| Copyous, for reference ⁵ | 71 MB | – | 162 ms | 45 ms | – |
| **Pakarppu today** | **54 MB** | **191 MB** | **280 ms** | **109 ms** | **46 ms** |
| Return memory after closing | 36 MB | 172 MB | 264 ms | 101 ms | 54 ms |
| 40 rows instead of 200 | 41 MB | 177 MB | 218 ms | 61 ms | 29 ms |
| Vulkan without the NVIDIA driver | 43 MB | 149 MB | 232 ms | 111 ms | 47 ms |
| OpenGL renderer | 131 MB | 263 MB | 542 ms | 101 ms | 50 ms |
| Cairo renderer | 28 MB | 78 MB | 115 ms | 100 ms | 46 ms |
| All changes, Vulkan | 32 MB | 164 MB | 225 ms | 50 ms | 27 ms |
| **All changes, Cairo** | **14 MB** | **60 MB** | **71 ms** | **50 ms** | **26 ms** |

⁵ Growth of the shell against a shell of about 100 MB.

"All changes" combines 40 rows, returning memory, link-time optimisation, and no tray or portal code. It is a
measuring prototype: it shows only 40 entries and has no tray icon. With 100 images (1 run each) today's build held
81 MB, returning memory gave 50 MB, and all changes with Cairo 17 MB.

### P1. Every opening and search builds up to 200 rows

- **Where:** `refresh`, [popup.rs:715](../src/ui/popup.rs#L715), and `MAX_SHOWN`, [popup.rs:33](../src/ui/popup.rs#L33).
- **Problem:** GTK creates about 200 row widgets as soon as the list has that many entries. That took 42–56 ms in most
  openings, plus layout. The query took about 1 ms.
- **Fix:** Keep the full result in Rust and give GTK 40 entries. Add more when the list is scrolled near its end or a key
  moves there. Select-all, End and restoring the selection must work on the full result.
- **Gain:** Openings 109 → 61 ms, search CPU 46 → 29 ms, memory 54 → 41 MB.

### P2. Memory is not returned after closing

- **Where:** `hide`, [popup.rs:373](../src/ui/popup.rs#L373).
- **Problem:** Rows and thumbnails are freed, but the C allocator keeps the memory.
- **Fix:** Call glibc's `malloc_trim(0)` about 300 ms after hiding, unless the window was opened again. This is one
  small `unsafe` call and needs no dependency.
- **Gain:** 54 → 36 MB, and 81 → 50 MB with images. The call took 0.2–2.7 ms and did not slow the next opening.

### P3. GTK loads every graphics driver for a small list

- **Problem:** With Vulkan, GTK loads the Intel, NVIDIA, Nouveau and software drivers, and LLVM.
- **Fix:** Use Cairo by default by setting `GSK_RENDERER=cairo` before GTK starts and any thread exists, unless the user
  has set the variable. Do not use OpenGL; it needed 131 MB.
- **Gain:** 54 → 28 MB, RSS 191 → 78 MB, first opening 280 → 115 ms.
- **Before deciding:** Cairo draws on the processor. Scrolling and fractional or 200 % scaling were not tested, and could
  cost more. If Cairo is not good enough there, skipping the NVIDIA driver saves 11 MB.

### P4. The tray wakes the processor twice a second

- **Where:** [tray.rs](../src/tray.rs), through `ksni`, zbus 5 and `blocking` 1.7.0.
- **Problem:** An idle helper thread wakes every 500 ms for as long as the application runs. CPU use is tiny, but it
  is the only regular wake-up. Without the tray there were 0–1 in 10 s.
- **Fix:** Offer the tray item and its menu through `gio`. Later, call the portals the same way and remove `ashpd`.
- **Gain:** Threads 13 → 9. With link-time optimisation, removing both cuts the program from 9.7 to 5.5 MB.

### P5. Some first openings take about 3 seconds

- **Seen:** In 4 of 9 runs with software rendering, and in none of the 3 runs on the real graphics card. Three were in the
  first group of runs and used 2.2–2.4 s of CPU. The fourth used only 224 ms, so it was mostly waiting.
- **Cause:** *Not proven.* The suspect is a sleeping NVIDIA card being woken, but the card never slept during a 7-minute
  watch, so this could not be tested. With the card awake, starting Vulkan took 74 ms with its driver and 16 ms without
  (1 run each).
- **Next step:** Repeat with the card asleep. Cairo avoids this path, so P3 may solve it.

### Smaller findings

| ID | Problem and place | Effect | Fix |
|---|---|---|---|
| P6 | No link-time optimisation, [Cargo.toml:31](../Cargo.toml#L31) | Program 12.5 MB; 9.7 MB with it | `lto = "fat"`, `codegen-units = 1`. Keep unwinding: the history thread catches panics |
| P7 | Each copy uses two synced transactions once the history is full, [engine.rs:188](../src/engine.rs#L188) | 10 → 18 ms per copy, in the background | Insert and prune in one transaction |
| P8 | Each pruned entry lists the whole image folder, [repository.rs:383](../src/history/repository.rs#L383) | Grows with the number of images | Delete only the files of removed entries; full cleanup at start |
| P9 | Search converts whole long texts to lower case, [search.rs:92](../src/history/search.rs#L92) | 0.2–7 ms normally; 68–72 ms per key with 200 texts of 1 MB | Wait briefly between keys and drop outdated searches. An index is not justified |
| P10 | The preview copies the whole text, [models.rs:130](../src/history/models.rs#L130) | 32 MB peak for a 16 MB text | Build it from the borrowed text |
| P11 | One X11 round trip per offered format, [x11.rs:502](../src/clipboard/x11.rs#L502) | Not measured | Send all requests, then read the replies |
| P12 | `to_rgba8` copies the thumbnail, [images.rs:38](../src/history/images.rs#L38) | Small | `into_rgba8` |
| P13 | Opening waits for the list, then for the extension, [popup.rs:349](../src/ui/popup.rs#L349) | Usually 1–2.5 ms, at times about 40 ms | Run both at once |

**No change needed:** listing (under 1.5 ms for 1,000 entries, also with large texts), opening the database (under
1.5 ms), startup, clipboard watching, and the hourly cleanup timer. A different database or async runtime would not help.

## 4. Fault tolerance

| ID | Severity | What happens | Evidence |
|---|---|---|---|
| R1 | High | A damaged database stops every start. The error is only logged, so the shortcut seems dead | Tested |
| R2 | High | One leftover image that cannot be deleted stops every start | Tested |
| R3 | High | A panic in the clipboard thread ends recording until restart, without a message | From code |
| R4 | Medium | An image cut short by a crash is never repaired, even when copied again | Tested |
| R5 | Medium | A 2.4 MB picture of 13,000 × 13,000 pixels takes 495 MB to decode | Tested |
| R6 | Medium | The queue of copies and the total history size have no limit | From code |
| R7 | Medium | After a crash nothing is recorded until the next login or opening | From code |
| R8 | Low | While Xwayland is unavailable, copies are missed without a sign | From code |
| R9 | Low | A copy that was saved is reported as failed if the cleanup after it fails | From code |

**R1, [app.rs:62](../src/app.rs#L62) and [app.rs:91](../src/app.rs#L91).** If SQLite reports "not a database" or
"malformed", rename the database to `history.db.damaged-<time>`, start an empty one and tell the user. Leave the images in
place, or move them too: the normal cleanup would delete them because the new database does not know them. For other
errors, such as a full disk or missing permission, change nothing and show an error window.

**R2, [repository.rs:93](../src/history/repository.rs#L93) and [images.rs:144](../src/history/images.rs#L144).** Log
files that cannot be deleted and continue. Cleanup must never decide whether the application starts or a copy counts as
saved. This also fixes most of R9.

**R3, [x11.rs:216](../src/clipboard/x11.rs#L216).** Catch panics around each session, as the history thread already does,
and reconnect with the existing delay. Tell the user if recording stays down, which also covers R8.

**R4, [images.rs:110](../src/history/images.rs#L110) and [images.rs:151](../src/history/images.rs#L151).** Write to a
temporary file, sync it, then rename it. When the same image is copied again, compare the file size too.

**R5, [images.rs:71](../src/history/images.rs#L71).** The image library allows 512 MB by default. Set a limit of
about 160 MB, which allows about 40 megapixels in 8-bit colour. Larger pictures would no longer be recorded as they are
today, so consider keeping the original with a plain icon.

**R6, [app.rs:87](../src/app.rs#L87).** One text may have 16 MB and one image 64 MB, and there may be 1,000 entries.
Limit the queue by bytes, not count, so that no small copy is lost. Add a total size limit that removes the oldest
unpinned entries. Its default is a product decision.

**R7.** The shortcut starts a new process, so opening recovers it. A systemd user service with `Restart=on-failure`
would recover it at once, but must replace the current start at login without running both.

**Already sound:** each history change is one transaction; copies that change while being read are discarded; Xwayland
restarts are survived (tested); a panic while decoding does not stop the history thread; sensitive copies are skipped;
only one instance runs.

## 5. Priorities

Effort: S is a local change, M touches several functions, L replaces a component.

| Order | Change | Impact | Effort | Risk |
|---:|---|---|:-:|---|
| 1 | R1 Recover from a damaged database | High | M | Must never delete the old data |
| 2 | R2, R9 Make cleanup harmless | High | S | Low |
| 3 | R3, R8 Restart the clipboard thread, show when it is down | High | S | Low |
| 4 | P1 Fill the list in steps | High | M | Keyboard, selection and scrolling |
| 5 | P2 Return memory after closing | High | S | Low |
| 6 | R4 Safe image files | Medium | S | Low |
| 7 | P3 Skip the NVIDIA driver when another card is present | Medium | S | Computers with only an NVIDIA card |
| 8 | R5 Lower the picture limit | Medium | S | Very large pictures |
| 9 | P6 Link-time optimisation | Low | S | Slower release builds |
| 10 | P7, P8 One transaction, targeted deletion | Medium | M | Data code; needs tests |
| 11 | P4 Tray through `gio` | Medium | L | Menu and icon behaviour |
| 12 | R6 Queue and total size limits | Medium | M | Product decision |
| 13 | P9–P13 Small improvements | Low | S | Low |
| 14 | R7 Restart after a crash | Medium | M | Start at login |
| 15 | Portals through `gio`, remove `ashpd` | Low | L | Permission dialogs |

## 6. Roadmap

Make each change separately, run the tests and repeat the benchmark.

1. **Reliability: 1, 2, 3, 6, 8.** Done when each fault in `bench/engine/src/bin/faults.rs` lets the application start
   and record, damaged data is kept, and a forced panic in the clipboard thread is recovered.
2. **Memory and speed: 4, 5, 7, 9.** Done at 200 entries when hidden memory is at most 36 MB, later openings take at most 65 ms, and all popup tests pass.
3. **Background work: 10, 11, 12, 13.** Done when there is no regular wake-up while idle and a copy takes one synced
   transaction.
4. **Long-term: 14, 15.** Only if still worthwhile after the first three.

The targets are *estimates* based on the prototype, with some room.

## 7. Method and limits

Intel Core Ultra 9 275HX, 22 GB of memory, Intel and NVIDIA RTX 5070 graphics, GNOME Shell 50.1, GTK 4.22.4,
libadwaita 1.9.1. Each run had its own GNOME Shell, home folder and D-Bus. Input went through GNOME's remote desktop
interface. Up to three runs shared the machine.

- Opening is the time from the request to the first painted frame, without the shortcut key itself.
- Memory comes from `smaps_rollup` and CPU from each thread's `schedstat`, which misses threads that have ended.
- GNOME Shell's garbage collector was run before most readings, which favours Copyous.
- The endurance test compresses use into minutes. It was not run for days.
- Not tested: AMD graphics, scaling, several screens, a full disk, real sleep and wake, and power use.
- Opening with a conflicting shortcut may cost more than measured, because the sandbox had none.
