# Pakarppu: Linux cross-desktop compatibility audit

Audited: version 0.2.2, commit `61de608`, on 2026-12-26. No application code was changed.

**How to read the evidence**

| Label | Meaning |
|---|---|
| **Tested** | Run for this audit on Ubuntu 26.04.1 with GNOME Shell 50.1, in the project's isolated sandbox. See [appendix A](#appendix-a-tests-run-for-this-audit) |
| **Source** | Read in the source of a named upstream release. Not run |
| **Assumption** | Reasoned or general knowledge. Must be checked before relying on it |
| **Recommendation** | Advice, not a finding |

KWin, Sway, Hyprland, XFCE and Cinnamon are not installed on the audit machine, and installing packages was out of
scope. **Nothing in this report about those desktops was run on them.** Repository references are `path:line`; upstream
references are numbered, such as [K1], and listed in [section 12](#12-references).

## 1. Executive summary

1. **The core is already portable.** History, search, storage, format selection and most of the interface contain no
   desktop code, and the clipboard already sits behind a trait (`src/clipboard/mod.rs:66-77`). No rewrite is needed.
2. **The clipboard backend works on GNOME because of how GNOME behaves.** It is an X11 client that relies on Mutter
   mirroring the clipboard to Xwayland regardless of focus. KWin, Sway and Hyprland let X11 clients read a Wayland copy
   only while an X11 window has the focus (Source: [K1], [W1], [H1]). There, Pakarppu would miss copies made in Wayland
   applications.
3. **That failure would be silent.** The backend reports itself connected as soon as it reaches an X server
   (`src/clipboard/x11.rs:339-352`), so the "Copies are not recorded" banner (`src/integration.rs:443-448`) would not
   appear. This is the most important thing to fix first.
4. **One new backend covers KDE, Sway and Hyprland.** All three offer `ext-data-control-v1` to ordinary programs. Mutter
   does not, so GNOME keeps the current backend.
5. **The X11 backend works without GNOME.** On a plain X server with no window manager, it captured and restored a
   3 MB text, HTML and images, and also captured short text, multiline text and a file list (Tested).
6. **XFCE and Cinnamon lack both portals that Pakarppu uses** for its shortcut and automatic paste. They need X11 key grabs
   and XTEST, both available through `x11rb`, which is already a dependency.
7. **GNOME itself needs work soon.** The companion extension is limited to GNOME 50 and calls a function that GNOME 51
   removed. The application falls back to the portal without it.

**Recommended order:** honest failure reporting, GNOME 51, the data-control backend with KDE Plasma, then X11 desktops,
then Sway and Hyprland.

## 2. Current architecture analysis

### 2.1 Structure

One background process with three parts:

```text
clipboard thread ──Capture──▶ history thread ──Change──▶ GTK main thread (popup, preferences)
 x11.rs                        engine.rs, SQLite                │
      ▲                                                         ├─▶ shortcut: GlobalShortcuts portal
      └────────── set_contents (restore) ◀──────────────────────┤
                                                                └─▶ paste: GNOME extension, else RemoteDesktop portal
```

The parts are joined in `src/app.rs:108-151`. `X11Backend` is chosen there unconditionally (`src/app.rs:115-121`).

### 2.2 What each part does

| Area | What the code does | Evidence |
|---|---|---|
| Monitoring | A hidden X11 window subscribes to XFixes owner changes for `CLIPBOARD`. It does not poll | `src/clipboard/x11.rs:339-364`, `:385-404` |
| Primary selection | Not used. Only `CLIPBOARD` is watched | `src/clipboard/x11.rs:346-350` |
| Reading | Reads `TARGETS`, picks formats, then reads each one, including chunked (INCR) transfers. 3 s without an answer ends a read | `src/clipboard/x11.rs:524-631`, `:48` |
| Writing | Takes ownership and serves requests, in chunks above 256 KB. Pakarppu must keep running to serve them | `src/clipboard/x11.rs:433-464`, `:690-810`; `src/clipboard/mod.rs:67-69` |
| Text and rich text | UTF-8 text under one canonical name, plus HTML and RTF | `src/clipboard/formats.rs:6-26` |
| Images | One of PNG, WebP, JPEG, GIF, TIFF, BMP, and only if no text is offered | `src/clipboard/formats.rs:29-36`, `:85-91` |
| Files | `text/uri-list` and `x-special/gnome-copied-files`. KDE's `application/x-kde-cutselection` is not captured | `src/clipboard/formats.rs:20-26`; `src/history/models.rs:95-103` |
| Limits | 16 MB for text, 64 MB for images | `src/clipboard/mod.rs:23-30` |
| Secrets | Skipped unread if `x-kde-passwordManagerHint` is offered, or if the X11 owner is a known password manager | `src/clipboard/formats.rs:10`, `:82-84`; `src/clipboard/x11.rs:58-67`, `:491-497` |
| Source program | From the X11 owner's process ID and `/proc`. Unknown for Wayland programs | `src/clipboard/x11.rs:474-489`, `:857-871` |
| Persistence | SQLite with migrations and `secure_delete`, readable only by the user. Images are separate files | `src/history/database.rs:16-91` |
| Shortcut | GlobalShortcuts portal, asking for `LOGO+v` | `src/shortcut/mod.rs:21-73` |
| Conflicts | Reads and changes GNOME settings | `src/shortcut/conflicts.rs:13-111` |
| Manual toggle | `pakarppu --toggle` reaches the running process | `src/app.rs:39-46`, `:81-86` |
| Popup | An ordinary GTK window that hides when it loses the focus. It does not position itself | `src/ui/popup.rs:228-239`, `:510-518` |
| Automatic paste | Tries the extension, then the RemoteDesktop portal with key codes | `src/integration.rs:633-657`; `src/paste.rs:62-128` |
| Portal identity | Registers its application ID, which needs an installed desktop file | `src/portal.rs:36-46` |
| Autostart | Writes a file to the standard autostart directory | `src/autostart.rs:23-36` |
| Tray | StatusNotifierItem over D-Bus | `src/tray.rs:27-30` |
| Desktop detection | None. A search of `src/` found no use of `XDG_CURRENT_DESKTOP` or `XDG_SESSION_TYPE` | |

### 2.3 Dependency map

| Component | Depends on | Class |
|---|---|---|
| `src/history/*` (about 2,260 lines), `src/engine.rs` | SQLite, image decoders | Independent |
| `src/clipboard/mod.rs`, `src/clipboard/formats.rs` | Nothing | Independent, reusable by any backend |
| `src/config.rs`, `src/migration.rs`, `src/memory.rs` | Standard directories, D-Bus | Independent |
| `src/ui/*` | GTK 4, libadwaita | Independent, but looks like a GNOME application |
| `src/autostart.rs`, `src/tray.rs` | freedesktop conventions | Needs support from the desktop |
| `src/graphics.rs` | `/sys/class/drm`, usual Vulkan paths | Independent. Does nothing if the paths are missing (`src/graphics.rs:49-52`) |
| `src/clipboard/x11.rs` | An X server. On Wayland, a compositor that mirrors without a focus check | **Specific** |
| `src/shortcut/mod.rs` | A GlobalShortcuts portal. Label parsing assumes GNOME's text | **Partly specific** |
| `src/shortcut/conflicts.rs` | GNOME settings | **GNOME only** |
| `src/paste.rs` | A RemoteDesktop portal, so GNOME or KDE on Wayland | **Partly specific** |
| `src/companion.rs`, `extension/` | GNOME Shell 50 | **GNOME only** |

## 3. Existing desktop-specific dependencies

| # | Finding | Effect elsewhere | Evidence |
|---|---|---|---|
| D1 | Clipboard access assumes Mutter's unconditional mirror | Misses Wayland copies on KWin, Sway and Hyprland | `src/clipboard/x11.rs:3-6` |
| D2 | "Connected" means "reached an X server" | No warning when D1 happens | `src/clipboard/x11.rs:352`; `src/integration.rs:443-448` |
| D3 | The shortcut label is found by looking for `<` or a special key | On KDE, "Meta+V" gives an empty label. After a successful setup the user reads "No keys chosen yet", and Preferences shows "Not set up" | `src/shortcut/mod.rs:87-99`; `src/integration.rs:567-571`, `:313-316`; `src/ui/preferences.rs:66` |
| D4 | Conflict checks know only GNOME schemas | No conflict is found on other desktops. A missing schema is handled safely | `src/shortcut/conflicts.rs:13-23`, `:47-49` |
| D5 | The setup banner does not check that the portal exists | XFCE and Cinnamon users are offered a setup that fails | `src/integration.rs:461-465` |
| D6 | Messages name GNOME | "GNOME reported a problem", "open GNOME Settings" are wrong elsewhere | `src/integration.rs:513-517`, `:601-605`, `:663-666` |
| D7 | Only `gnome-shell` is filtered as a pretend source program | Another compositor could be recorded as the source of a copy | `src/clipboard/x11.rs:486-488` |
| D8 | The extension declares GNOME 50 and calls `Clutter.get_default_backend()` | GNOME 51 removed that function ([G3]). Pasting through the extension would fail there even if the version were added | `extension/pakarppu@abhi123vj.github.io/metadata.json:6`; `extension/pakarppu@abhi123vj.github.io/extension.js:103-104` |
| D9 | The Debian package recommends GNOME packages | apt installs recommended packages by default, so Mint and Kubuntu users would get GNOME's portal and Ubuntu's Shell extensions | `scripts/build-deb.sh:43` |
| D10 | Autostart stores the path of the running program | Inside an AppImage, that is a temporary mount path (Assumption) | `src/autostart.rs:30-36` |

**On D3:** KDE's portal returns the key as native text ([K4]), and GTK's parser rejects "Meta+V" (Tested). The combination
of the two was not run on KDE.

**On D8:** the application checks for the extension and falls back to the portal (`src/integration.rs:633-649`), so GNOME 51
users lose the extension's features, not the application.

## 4. Wayland and X11 compatibility analysis

### 4.1 Who can read the clipboard in the background

| Compositor (release read) | `ext-data-control-v1` | `zwlr_data_control_manager_v1` | X11 client may read a Wayland copy | X11 client may set the clipboard |
|---|---|---|---|---|
| Mutter 50.1 | No (Tested, Source) | No (Tested, Source) | Yes, always (Tested) | Yes (Tested) |
| Mutter 51.2 | No (Source) | No (Source) | Yes. No focus check in the code (Source) | Yes (Source) |
| KWin 6.8.4 | Yes [K2] | Not found | Only while an X11 window is active [K1] | Yes. No focus check found in that path [K1] |
| Sway 1.12 with wlroots 0.20.3 | Yes, v1 [S1] | Yes [S1] | Only while an X11 window has focus [W1] | Only while an X11 window has focus [W2] |
| Hyprland 0.57.2 | Yes, v1 [H2] | Yes, v2 [H2] | Only while an X11 window has focus [H1] | Only while an X11 window has focus [H1] |
| Muffin 6.8.9 (Cinnamon) | Not found | Not found | Yes. No focus check in the code [C1] | Yes (Source) |

What this means:

- **The two mechanisms complement each other.** Every compositor here that blocks the X11 route offers data control, and
  both that lack data control leave the X11 route open. The backend can therefore be chosen by *checking what is offered*,
  without comparing desktop names.
- **On KWin, capture through X11 would be patchy, not absent.** Copies from X11 programs arrive. A Wayland copy becomes
  visible only when an X11 window is activated ([K1], lines 77-93).
- **GNOME's lack of data control looks lasting.** I found no Mutter change adding it, but also no formal refusal.

### 4.2 Protocols

- **`ext-data-control-v1`** is version 1, in the staging area of wayland-protocols 1.50 ([P1]). It succeeds the wlroots
  protocol with nearly the same design. *Recommendation:* prefer it and keep `zwlr` as a fallback for older compositors.
- **Primary selection:** `ext-data-control-v1` covers it, as does version 2 of the `zwlr` protocol. *Recommendation:* do
  not record it. Every text selection would become a history entry.
- **Source program:** data control does not say who copied. "Ignored programs" and the password manager list
  (`src/clipboard/x11.rs:58-67`) cannot work through it. The `x-kde-passwordManagerHint` check still can, because it only
  needs format names.
- **Own copies:** the X11 backend recognises its own ownership (`src/clipboard/x11.rs:387-391`). A data-control backend is
  told about its own selection as if it were new, so it needs a private marker format to recognise it.

### 4.3 Persistence after the source closes

| Environment | Clipboard after the source program exits |
|---|---|
| Mutter 50.1 | Mutter keeps one format, text up to 4 MB or images up to 200 MB [G1] |
| Plain X server | Empty. Pakarppu's history still has the item (Tested) |
| Any, after Pakarppu exits while owning the clipboard | Empty on plain X (Tested). On GNOME, Mutter keeps one format |
| Hyprland | Empty. Its wiki recommends a separate tool [H4] |
| KDE Plasma | Klipper runs by default and may keep it. Not verified |

*Recommendation:* offer the newest entry again when the clipboard becomes empty, as an option. The history already holds all
the data, so this fits every backend.

### 4.4 Desktop portals

| Portal backend (release read) | GlobalShortcuts | RemoteDesktop | Clipboard |
|---|---|---|---|
| GNOME 50.0 | Yes (Tested) | Yes, v2 (Tested) | Present |
| KDE 6.8.4 [K3] | Yes, v2 | Yes, with restore tokens. **Not in X11 sessions** | Yes, v1 |
| Hyprland 1.5.0 [H3] | Yes, but **the user must bind the key in Hyprland's configuration** | No | No |
| wlroots 0.9.0, for Sway [S2] | No | No | No |
| XApp, for Cinnamon and XFCE [C2] | No | No | No |

- **The Clipboard portal is no replacement for monitoring.** It has no session of its own and must be attached to a
  RemoteDesktop or InputCapture session ([P2]). GNOME shows a remote-control indicator while such a session is open
  (`docs/phase1-feasibility.md`, section 4).
- **GlobalShortcuts returns no useful label on Hyprland.** The key description is always empty ([H3]), so D3 applies there too.
- **Registering the application ID** needs xdg-desktop-portal 1.19.4 or newer ([P3]).

### 4.5 X11 sessions

- **GNOME 50 removed its X11 session** ([G2]). GNOME on X11 exists only in releases up to 49.
- **Plasma 6.8 removed its X11 session** ([K5]). The last `kwin-x11` tag is 6.7.6.
- **XFCE** still uses X11. Its own Wayland compositor, xfwl4, is in a preview of 4.22 and described as experimental ([X1], [X2]).
- **Cinnamon 6.8** supports both. Linux Mint 27 calls its Wayland session fully supported ([C3]).
- **GTK** deprecated its X11 backend during 4.17 but still ships it ([T1]). The popup depends on it on X11 desktops. The
  clipboard backend does not, because it uses `x11rb` directly.

*Recommendation:* support X11 for XFCE and Cinnamon. Do not spend effort on X11 sessions of GNOME or KDE.

## 5. Desktop-specific integration requirements

### 5.1 GNOME

- **Clipboard:** keep the current backend. It passed all 32 engine checks on 50.1 (Tested).
- **Shortcut:** the portal works, with a consent dialog. A conflict is silent, so `conflicts.rs` is worth keeping, for GNOME only.
- **Popup position and paste without permission** need the extension. Wayland gives applications neither.
- **GNOME 51:** use `global.stage.context.get_backend()` ([G3]) and add `"51"` only after testing.
- **Every GNOME release** needs a check of the extension. This cost is permanent and is a reason to keep it small and optional.

### 5.2 KDE Plasma

- **Clipboard:** KWin gives `ext-data-control-v1` to every program that is not sandboxed ([K2]). No KWin script or plugin is needed.
- **Shortcut:** the portal is built on KGlobalAccel and stores keys there ([K4]). Calling KGlobalAccel directly gains nothing.
- **Super+V is taken:** Klipper assigns Meta+V to its own popup by default ([K6]). KDE's dialog reports the conflict itself.
- **Focus:** I found no activation token in KDE's `Activated` path ([K4]). Pakarppu accepts a missing token
  (`src/ui/popup.rs:286-288`), but whether KWin then gives the popup the focus is not verified.
- **Paste:** the RemoteDesktop portal should fit the current code, including restore tokens. Not verified.
- **Using Klipper's history instead:** Klipper has a D-Bus interface for reading its history as text and clearing it. It would
  not provide pins, images with thumbnails, or Pakarppu's search. *Recommendation:* do not build on it. Explain on first start
  that two histories are being kept, and how to turn Klipper's off.

### 5.3 XFCE and Cinnamon

- **Clipboard:** the current backend should work in X11 sessions. It passed on a plain X server, but not yet next to either
  desktop's own clipboard tool.
- **Shortcut:** no portal. With `XDG_CURRENT_DESKTOP=XFCE`, Pakarppu logged "No such interface
  org.freedesktop.portal.GlobalShortcuts" and kept running (Tested). Options:
  1. An X11 key grab (`XGrabKey`) in Pakarppu. It works on both, needs no permission, and reports a conflict as an error.
  2. A custom shortcut in the desktop's settings that runs `pakarppu --toggle`. It works today without code changes. XFCE
     documents such shortcuts ([X3]), and Cinnamon has a setting for them ([C4]).
- **Paste:** XTEST. `x11rb` 0.14 has an `xtest` feature that is not enabled (`Cargo.toml:26`).
- **Popup:** on X11 a program may place its own window, so opening at the mouse needs no extension.
- **Cinnamon on Wayland:** Muffin's mirror should work with the current backend, but Muffin hides the virtual keyboard from
  ordinary programs ([C5]) and there is no RemoteDesktop portal. **No route for automatic paste was found there.**

### 5.4 Sway and Hyprland

- **Clipboard:** data control, as on KDE.
- **Shortcut:** a line in the user's configuration that runs `pakarppu --toggle` works for both and needs no portal. Hyprland's
  portal also needs such a line, so it brings little. Hyprland 0.57.2 also implements the experimental `xx-hotkey` protocol
  ([H2]), which is too early to depend on.
- **Paste:** both offer `zwp_virtual_keyboard_v1` ([S1], [H2]), a protocol for typing keys. Feasible, but not verified.
- **Popup:** Sway floats a window by itself only if its minimum and maximum size match, or if it has a parent ([S3]). The popup
  deliberately has no fixed size (`src/ui/popup.rs:233-236`), so it would be tiled. A documented window rule fixes this. Layer
  shell would also allow placement, but adds the C library `gtk4-layer-shell`.
- **Autostart:** neither starts files from the autostart directory by itself (Assumption). Document a start command.

## 6. Proposed architecture

### 6.1 Is a backend architecture necessary?

**For the clipboard: yes, and it exists.** Two mechanisms are required because no single one covers all targets (section 4.1).
The trait at `src/clipboard/mod.rs:66-77` already fits both, and the engine is tested against a fake one
(`src/engine.rs:236-250`).

**For shortcut and paste: a small choice, not a framework.** Each has two or three known variants that ship in the same
program. `Integration::paste` already tries one and then another (`src/integration.rs:633-657`). An enum describes that more
simply than a trait.

**For the popup: no abstraction yet.** GTK already covers Wayland and X11. Only placement differs.

**Existing libraries do not remove the need:**

| Library | What it covers | What is missing |
|---|---|---|
| `ashpd` | Portals | Sway, XFCE and Cinnamon have no matching portal |
| GTK's clipboard | Reading and writing with focus | Background access on Wayland |
| `arboard` | Simple reading and writing | Change events and arbitrary formats, as noted in `docs/phase1-feasibility.md` |
| `wl-clipboard-rs` 0.9.5 | Both data-control protocols, a cancellable watcher, several formats per copy | X11. A good candidate for the new backend |

### 6.2 Structure

```text
              unchanged: history, engine, search, settings, popup
                                    │
        ┌───────────────┬───────────┴───────┬────────────────────┐
   ClipboardBackend   Shortcut            Paster              Placement
        │               │                   │                    │
   x11.rs (exists)   Portal (exists)     Extension (exists)   Extension (exists)
   data_control.rs   X11 grab            Portal (exists)      X11 move
                     Manual: --toggle    XTEST                None: desktop decides
                                         Virtual keyboard
                                         Manual: user pastes
```

### 6.3 Illustrative interfaces

These show the intended shape. They are not implementation code.

```rust
// Existing trait. One change: say *why* recording does not work.
pub trait ClipboardBackend: Send + Sync {
    fn set_contents(&self, formats: Vec<Format>) -> Result<(), ClipboardError>;
    fn set_rules(&self, rules: Rules) -> Result<(), ClipboardError>;
    fn status(&self) -> ClipboardStatus;          // replaces is_connected()
    fn knows_source_program(&self) -> bool;       // hides "Ignored programs" where it cannot work
}

pub enum ClipboardStatus { Recording, Interrupted, Unsupported }

pub enum Shortcut { Portal(PortalShortcut), X11Grab(GrabbedKey), Manual }

pub enum Paster { Extension(Companion), Portal, XTest, VirtualKeyboard, Manual }

// Determined once at start, and again if the portal restarts.
pub struct Capabilities {
    pub clipboard: ClipboardChoice,   // DataControl, X11, or Unsupported
    pub shortcut_portal: bool,
    pub remote_desktop_portal: bool,
    pub extension: bool,
}
```

### 6.4 Capability detection

Check for features, not names. The clipboard rule follows from section 4.1:

1. A Wayland session that offers `ext_data_control_manager_v1`, or else the `zwlr` one: use data control.
2. A Wayland session without either: use the X11 backend. This is correct for Mutter and Muffin. An unknown compositor may
   restrict X11, so tell the user to check that copies are recorded.
3. No Wayland session, but an X server: use the X11 backend.
4. Neither: report `Unsupported`.

For portals, read the `version` property of each interface. Use `XDG_CURRENT_DESKTOP` only to choose wording, such as the
name of the settings application.

## 7. Feature compatibility matrix

### 7.1 Version 0.2.2 as it is

"Not verified" means the code may work but was not run there.

| Platform | Clipboard monitoring | Clipboard restore | Global shortcut | Automatic paste | Popup |
|---|---|---|---|---|---|
| GNOME 50 + Wayland | Fully supported | Fully supported | Supported with limitations | Supported with limitations | Supported with limitations |
| GNOME ≤ 49 + X11 | Not verified | Not verified | Not verified | Not verified | Not verified |
| KDE + Wayland | Unsupported | Not verified | Not verified | Not verified | Not verified |
| KDE ≤ 6.7 + X11 | Not verified | Not verified | Not verified | Unsupported | Not verified |
| XFCE + X11 | Not verified | Not verified | Requires desktop integration | Unsupported | Not verified |
| Cinnamon + X11 | Not verified | Not verified | Requires desktop integration | Unsupported | Not verified |
| Sway | Unsupported | Unsupported | Requires desktop integration | Unsupported | Not verified |
| Hyprland | Unsupported | Unsupported | Requires desktop integration | Unsupported | Not verified |

**Reasons**

- **GNOME + Wayland.** All tested on 50.1. *Shortcut:* needs consent, and conflicts are silent without Pakarppu's own check.
  *Paste:* needs the extension or the "Remote Desktop" permission, and terminals need other keys without the extension.
  *Popup:* GNOME decides the position without the extension. On GNOME 51, the core should work (the mirror has no focus check),
  but the extension will not (D8).
- **GNOME + X11.** The backend passed on a plain X server, but no such session was run. Removed in GNOME 50.
- **KDE + Wayland.** *Monitoring:* copies from Wayland programs are missed (section 4.1), without a warning. *Restore:* KWin's
  code accepts an X11 owner without a focus check. *Shortcut:* the portal exists, but the label is wrong (D3) and Klipper holds
  Meta+V. *Paste:* the portal exists. *Popup:* focus without a token is the open question.
- **KDE + X11.** *Paste:* KDE's portal states that remote desktop is unavailable in X11 sessions ([K3]).
- **XFCE and Cinnamon.** *Monitoring and restore:* passed on a plain X server, not on these desktops. *Shortcut:* the user must
  add one that runs `pakarppu --toggle`. *Paste:* no portal. *Popup:* it appeared and `--toggle` worked on a plain X server, but
  focus was not tested, because that server had no window manager.
- **Sway and Hyprland.** *Monitoring and restore:* denied unless an X11 window has focus. *Shortcut:* a configuration line.
  *Paste:* no RemoteDesktop portal. *Popup:* expected to be tiled on Sway.

### 7.2 Achievable with the proposed changes

These are design targets, not confirmed capabilities.

| Platform | Clipboard monitoring | Clipboard restore | Global shortcut | Automatic paste | Popup |
|---|---|---|---|---|---|
| GNOME + Wayland | Fully supported | Fully supported | Supported with limitations | Supported with limitations | Supported with limitations |
| KDE + Wayland | Supported with limitations¹ | Fully supported | Fully supported | Supported with limitations² | Supported with limitations³ |
| XFCE + X11 | Fully supported | Fully supported | Fully supported | Fully supported | Fully supported |
| Cinnamon + X11 | Fully supported | Fully supported | Fully supported | Fully supported | Fully supported |
| Cinnamon + Wayland | Fully supported | Fully supported | Requires desktop integration | Unsupported | Supported with limitations³ |
| Sway | Supported with limitations¹ | Fully supported | Requires desktop integration | Supported with limitations² | Requires desktop integration |
| Hyprland | Supported with limitations¹ | Fully supported | Requires desktop integration | Supported with limitations² | Requires desktop integration |

¹ The source program is unknown, so programs cannot be ignored by name.
² A focused terminal cannot be recognised, so the paste keys stay a manual setting.
³ The desktop decides the position.

## 8. Distribution packaging strategy

### 8.1 Requirements

- **libadwaita 1.7 or newer.** The build enables `v1_7` (`Cargo.toml:11`), and the popup uses `adw::ToggleGroup`
  (`src/ui/popup.rs:186-195`).
- **GTK 4.12 or newer** by the symbols used, according to the built 0.2.2 package. The build itself enables `v4_16` (`Cargo.toml:15`).
- **glibc 2.39 or newer** in the package built on Ubuntu 26.04. This comes from the build machine, not the code.
- **Rust 1.92** to build (`Cargo.toml:5`), which the `gtk4` 0.11 crate also requires.
- **SQLite** is built in (`Cargo.toml:18`).

| Distribution | GTK | libadwaita | Runs? | Rust in the distribution |
|---|---|---|---|---|
| Ubuntu 26.04 | 4.22 | 1.9 | Yes (Tested) | Not checked |
| Ubuntu 25.10 | 4.20 | 1.8 | Libraries are new enough | Not checked |
| Ubuntu 24.04 | 4.14 | 1.5 | **No**, libadwaita is too old | 1.75, too old |
| Linux Mint 27 | As Ubuntu 26.04 | As Ubuntu 26.04 | Libraries are new enough | Not checked |
| Linux Mint 22.x | As Ubuntu 24.04 | As Ubuntu 24.04 | **No** | Too old |
| Debian 13 | 4.18 | 1.7.6 | Libraries are new enough | 1.85, **too old to build** |
| Debian testing | 4.24 | 1.10 | Libraries are new enough | 1.99 |
| Fedora 44 | 4.22 | 1.9 | Libraries are new enough | 1.100 |
| Arch Linux | Not checked | 1.10 | Libraries are new enough | Not checked |
| openSUSE Tumbleweed | 4.24 | 1.10 | Libraries are new enough | Not checked |
| openSUSE Leap 16 | Not verified | Not verified | Not verified | Not verified |

Versions were read from the distributions' package services on 2026-12-26. The Mint rows follow from its stated package base.

*Recommendation:* do not lower the libadwaita requirement to reach Ubuntu 24.04. Offer Flatpak there, or nothing.

### 8.2 Formats

| Format | Assessment | Work needed |
|---|---|---|
| Debian `.deb` | Exists, with an apt repository for amd64 only (`scripts/publish-apt.sh:20`) | Fix D9: recommend `xdg-desktop-portal-gnome \| xdg-desktop-portal-backend`, and only suggest the Shell extensions package. Build on Debian 13 if it is to be supported |
| Fedora `.rpm` | Straightforward | Spec file. Put the extension in its own package, such as `gnome-shell-extension-pakarppu`. Use COPR for updates |
| openSUSE `.rpm` | Same spec with small differences | Build in the Open Build Service, which can also build Fedora and Debian packages |
| Arch PKGBUILD | Easiest | Publish in the AUR. `scripts/build-deb.sh:19-26` lists the files to install |
| AppImage | **Poor fit** | Portals need an installed desktop file, D10 breaks autostart, and the extension cannot be included |
| Flatpak | **Good on GNOME and X11, blocked elsewhere** | See below |

The extension is only two files and has no effect outside GNOME. No format needs special permissions or an installation script.

### 8.3 Flatpak in detail

| Function | In the sandbox | Basis |
|---|---|---|
| Clipboard on GNOME and X11 desktops | Should work with `--socket=x11`. CopyQ is on Flathub with this permission ([F2]) | Source, not tested |
| Clipboard on KDE, Sway, Hyprland | **Blocked.** All three hide data control from sandboxed programs ([K2], [S1], [H2]). Flatpak has marked its programs as sandboxed since 1.15.91 ([F1]) | Source |
| Shortcut and paste portals | Work where the desktop has them. This is what portals are for | Source |
| Password managers and ignored programs by name | **Would stop working**, because process IDs from outside do not match the sandbox's `/proc` (`src/clipboard/x11.rs:857-871`). This weakens privacy and must be shown to the user | Assumption |
| Conflict check | Would read the sandbox's settings, not the desktop's (`src/shortcut/conflicts.rs:50-52`) | Assumption |
| Start at login | Must use the Background portal instead of writing a file (`src/autostart.rs:13-16`) | Assumption |
| Tray | Needs `--talk-name=org.kde.StatusNotifierWatcher`, as CopyQ does | Source |
| GNOME extension | Flathub does not accept Shell extensions ([F3]). It would have to be published on extensions.gnome.org | Source |

*Recommendation:* Flatpak is a reasonable **later** addition for GNOME, not the way to reach other desktops. Native packages come first.

## 9. Testing strategy

### 9.1 Environments

| Level | Environment | Covers | Automatic? |
|---|---|---|---|
| 1 | `cargo test` | Formats, storage, engine with a fake clipboard. 73 tests pass today | Yes |
| 2 | Plain X server, as built for this audit | X11 clipboard, popup toggle. Later key grabs and XTEST | Yes |
| 3 | Headless GNOME Shell (`spikes/harness`) | Everything on GNOME, including real consent dialogs | Yes |
| 4 | Headless Sway | Data control and virtual keyboard | Should be possible, not tried |
| 5 | Virtual KWin | Data control, portals | Partly. Consent dialogs need new tooling |
| 6 | Hyprland | Data control | Uncertain without a graphics card |
| 7 | Virtual machines with real sessions | Login, focus, monitors, appearance | By hand |

The repository has no `.github` directory, so none of this runs automatically yet. The harness sends its keys through Mutter's
own interface (`spikes/harness/common.py`), so levels 4 to 6 need another way to press keys.

### 9.2 Test cases

| Test | X server | GNOME | Sway | KDE | By hand | Pass condition |
|---|---|---|---|---|---|---|
| Text | ✔ today | ✔ today | Auto | Auto | | One entry with identical content |
| Multiline text | ✔ today | Auto | Auto | Auto | | Line breaks kept |
| Large text | ✔ today, 3 MB | ✔ today, 3 and 20 MB | Auto | Auto | | 3 MB identical, 20 MB skipped |
| Images | ✔ today | ✔ today | Auto | Auto | | Identical after restoring |
| Files | ✔ today, capture | Auto | Auto | Auto | Dolphin, Nemo, Thunar | Pasting copies the files. Also test cut and paste |
| HTML | ✔ today | ✔ today | Auto | Auto | LibreOffice, browsers | Formatting kept. Shift+Enter gives plain text |
| Terminal | | ✔ today, extension | | | Each desktop's terminal | Pastes with Ctrl+Shift+V |
| Several monitors | | Auto | | | Mixed scales | Popup on the monitor in use, fully visible |
| Restore | ✔ today | ✔ today | Auto | Auto | | All formats offered |
| Application restart | | ✔ today | Auto | Auto | | History and shortcut return without a dialog |
| Session restart | | | | | All | Autostart, shortcut and paste permission still work |
| Shortcut conflicts | Auto | ✔ today | | | KDE with Klipper | The user is told what holds the keys |
| Popup position | Auto | Auto (`companion.py place`) | | | All | Inside the work area |
| Automatic paste | Auto | ✔ today | Auto | Partly | All | Arrives once, in the right window |
| Source exits | ✔ today | Auto | Auto | Auto | | Item stays in the history |
| Password hint | ✔ today | ✔ today | Auto | Auto | KeePassXC | Never stored |
| **Wayland copy with no X11 window focused** | | ✔ today | **Auto** | **Auto** | | Recorded, or a clear warning is shown |

"✔ today" passed during this audit. "Auto" can be automated but was not run. The last row guards against the main finding of
this audit and should exist before any new desktop is announced.

## 10. Prioritized implementation roadmap

Sizes are relative: S is a small change, L is the largest item here.

| Step | Work | Size | Finished when |
|---|---|---|---|
| **0. Honest failure** | Detect data control at start. If it is offered but there is no backend for it yet, show that copies are not recorded. Replace GNOME-only messages. Show the shortcut offer only if the portal exists | S | KDE, Sway and Hyprland users see a warning instead of an empty history |
| **1. GNOME 51** | Fix D8, test on 51, extend `metadata.json` | S | `companion.py` passes on 50 and 51 |
| **2. Data-control backend** | New `ClipboardBackend` with both protocols, own-copy marker, size limits and timeouts equal to the X11 one | L | The engine test cases pass on Sway or KWin |
| **3. KDE Plasma** | Show the portal's label as given if it cannot be parsed. Test focus and paste. Explain Klipper. Fix D9 | M | Matrix row checked by hand on Plasma 6.8 |
| **4. X11 desktops** | Key grab, XTEST, window placement | M | Checked on XFCE 4.20 and Cinnamon 6.8 |
| **5. Sway and Hyprland** | Virtual keyboard paste. Document the shortcut, window rule and start command | M | Checked on both |
| **6. Packages** | AUR and COPR after step 3, openSUSE after that, Flatpak for GNOME last | M | Installed and updated once on each |

Step 0 should ship on its own. Steps 3 and 4 are independent of each other. Automated tests (levels 1 to 3) can run in
continuous integration from step 0.

**Decision needed before step 2:** use `wl-clipboard-rs`, or write the backend on `wayland-client` directly.
*Recommendation:* start with `wl-clipboard-rs`. It supports both protocols and has a cancellable watcher. First check that
its watcher can apply Pakarppu's timeouts and stop a read when a newer copy arrives, as the X11 backend does
(`src/clipboard/x11.rs:654-678`). If not, write it directly.

## 11. Risks and unresolved questions

### Risks

| Risk | Likelihood | Response |
|---|---|---|
| GNOME restricts the X11 mirror, as others have | Low now, serious if it happens | Clipboard access through the extension is the only known alternative. Watch each Mutter release for a focus check |
| Each GNOME release breaks the extension | High, as 51 shows | Keep it optional, and test pre-releases |
| GTK removes its X11 backend in a later major version | Certain in time, not soon | Affects only the popup on X11 desktops |
| Two clipboard managers running together | High on KDE | Tell the user. Test that they do not trigger each other endlessly |
| Fewer privacy controls without a known source program | Certain with data control | Say so in Preferences instead of showing a setting that does nothing |
| More desktops than one maintainer can test | High | Call a desktop supported only once its row in section 9.2 is checked |

### Unresolved questions

1. Does KWin give the popup the focus when the shortcut comes without an activation token?
2. Does KDE's RemoteDesktop portal return a usable restore token to Pakarppu, without asking each time?
3. Does the popup work well as a tiled or floating window on Sway and Hyprland?
4. Do the clipboard tools of XFCE and Cinnamon take ownership after each copy and create duplicate events?
5. Does the current backend work in Cinnamon's Wayland session, as Muffin's code suggests?
6. Do applications accept keys from a virtual keyboard with a non-US layout? The current lookup was tested only with a US
   layout (`docs/phase4-integration.md`).
7. Which GTK and libadwaita versions does openSUSE Leap 16 provide?
8. Is X11 still the default session in Linux Mint 27? Press reports suggest so. The official pages read here do not say.

## 12. References

Upstream sources were read on 2026-12-26 at the given release.

**GNOME**
- [G1] Mutter 50.1, [`meta-clipboard-manager.c`](https://gitlab.gnome.org/GNOME/mutter/-/blob/50.1/src/core/meta-clipboard-manager.c), lines 26-42; [`meta-x11-selection.c`](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/src/x11/meta-x11-selection.c), read at 50.1 and 51.2
- [G2] Mutter 51.2, [`NEWS`](https://gitlab.gnome.org/GNOME/mutter/-/blob/51.2/NEWS), "Drop the X11 backend" under 50.alpha
- [G3] [Port extensions to GNOME Shell 51](https://gjs.guide/extensions/upgrading/gnome-shell-51.html). The function is also absent from Mutter 51.2's headers

**KDE**
- [K1] KWin 6.8.4, [`xwayland/clipboard.cpp`](https://invent.kde.org/plasma/kwin/-/blob/v6.8.4/src/xwayland/clipboard.cpp), lines 59-113; [`xwayland/selection.cpp`](https://invent.kde.org/plasma/kwin/-/blob/v6.8.4/src/xwayland/selection.cpp), line 179
- [K2] KWin 6.8.4, [`wayland_server.cpp`](https://invent.kde.org/plasma/kwin/-/blob/v6.8.4/src/wayland_server.cpp), lines 132-165 and 371
- [K3] xdg-desktop-portal-kde 6.8.4, [`kde.portal`](https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/blob/v6.8.4/data/kde.portal) and [`remotedesktop.cpp`](https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/blob/v6.8.4/src/remotedesktop.cpp), lines 123-126 and 232-291
- [K4] xdg-desktop-portal-kde 6.8.4, [`globalshortcuts.cpp`](https://invent.kde.org/plasma/xdg-desktop-portal-kde/-/blob/v6.8.4/src/globalshortcuts.cpp), lines 189-222 and `shortcutDescriptions()`
- [K5] [Going all-in on a Wayland future](https://blogs.kde.org/2025/11/26/going-all-in-on-a-wayland-future/), KDE blog
- [K6] plasma-workspace 6.8.4, [`klipper.cpp`](https://invent.kde.org/plasma/plasma-workspace/-/blob/v6.8.4/klipper/klipper.cpp), line 137

**Sway and wlroots**
- [S1] Sway 1.12, [`server.c`](https://github.com/swaywm/sway/blob/1.12/sway/server.c), lines 98-150 and 521-526
- [S2] xdg-desktop-portal-wlr 0.9.0, [`wlr.portal`](https://github.com/emersion/xdg-desktop-portal-wlr/blob/v0.9.0/wlr.portal)
- [S3] Sway 1.12, [`xdg_shell.c`](https://github.com/swaywm/sway/blob/1.12/sway/desktop/xdg_shell.c), lines 228-235
- [W1] wlroots 0.20.3, [`outgoing.c`](https://gitlab.freedesktop.org/wlroots/wlroots/-/blob/0.20.3/xwayland/selection/outgoing.c), lines 421-433
- [W2] wlroots 0.20.3, [`incoming.c`](https://gitlab.freedesktop.org/wlroots/wlroots/-/blob/0.20.3/xwayland/selection/incoming.c), lines 468-474

**Hyprland**
- [H1] Hyprland 0.57.2, [`XWM.cpp`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/xwayland/XWM.cpp), lines 680-684 and 758-762
- [H2] Hyprland 0.57.2, [`ProtocolManager.cpp`](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/managers/ProtocolManager.cpp), lines 194-220 and 351-407
- [H3] xdg-desktop-portal-hyprland 1.5.0, [`hyprland.portal`](https://github.com/hyprwm/xdg-desktop-portal-hyprland/blob/v1.5.0/hyprland.portal) and [`GlobalShortcuts.cpp`](https://github.com/hyprwm/xdg-desktop-portal-hyprland/blob/v1.5.0/src/portals/GlobalShortcuts.cpp); [Hyprland wiki on global keybinds](https://github.com/hyprwm/hyprland-wiki/blob/main/content/configuring/core/binds/globals.md)
- [H4] [Hyprland wiki on clipboard managers](https://github.com/hyprwm/hyprland-wiki/blob/main/content/useful-utilities/clipboard-managers.md)

**Cinnamon and XFCE**
- [C1] Muffin 6.8.9 (`master`), [`meta-x11-selection.c`](https://github.com/linuxmint/muffin/blob/master/src/x11/meta-x11-selection.c)
- [C2] [`xapp.portal`](https://github.com/linuxmint/xdg-desktop-portal-xapp/blob/master/data/xapp.portal) (`master`)
- [C3] [What's new in Linux Mint 27](https://www.linuxmint.com/rel_adrien_whatsnew.php)
- [C4] cinnamon-desktop, [keybinding settings](https://github.com/linuxmint/cinnamon-desktop/blob/master/schemas/org.cinnamon.desktop.keybindings.gschema.xml.in)
- [C5] Muffin 6.8.9 (`master`), [`meta-wayland.c`](https://github.com/linuxmint/muffin/blob/master/src/wayland/meta-wayland.c), lines 399-412
- [X1] [Xfce Wayland roadmap](https://wiki.xfce.org/releng/wayland_roadmap)
- [X2] [xfwl4 documentation](https://docs.xfce.org/xfce/xfwl4/start) and [Xfce 4.22 schedule](https://wiki.xfce.org/releng/4.22/roadmap), read as search summaries only
- [X3] [Xfce keyboard settings](https://docs.xfce.org/xfce/xfce4-settings/keyboard)

**Protocols, portals and toolkits**
- [P1] wayland-protocols 1.50, [`ext-data-control-v1`](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/1.50/staging/ext-data-control/ext-data-control-v1.xml)
- [P2] xdg-desktop-portal 1.22.2, [Clipboard portal](https://github.com/flatpak/xdg-desktop-portal/blob/1.22.2/data/org.freedesktop.portal.Clipboard.xml), version 1
- [P3] xdg-desktop-portal 1.22.2, [host Registry](https://github.com/flatpak/xdg-desktop-portal/blob/1.22.2/data/org.freedesktop.host.portal.Registry.xml), version 1, and `NEWS.md` under 1.19.4
- [T1] GTK, [`NEWS`](https://gitlab.gnome.org/GNOME/gtk/-/blob/main/NEWS), "Deprecate the X11 backend" (!8060), listed under 4.17.4

**Packaging**
- [F1] Flatpak, [`NEWS`](https://github.com/flatpak/flatpak/blob/main/NEWS), 1.15.91
- [F2] [CopyQ's Flathub manifest](https://github.com/flathub/com.github.hluk.copyq/blob/master/com.github.hluk.copyq.yaml)
- [F3] [Flathub requirements](https://docs.flathub.org/docs/for-app-authors/requirements)

Package versions: [Launchpad](https://launchpad.net/ubuntu), [Debian](https://tracker.debian.org), [Fedora](https://packages.fedoraproject.org), [Arch Linux](https://archlinux.org/packages/), [openSUSE](https://build.opensuse.org).

## Final recommendation

1. **Minimum changes:** a data-control clipboard backend, a check that chooses the backend at start, a status that can say
   "unsupported", and alternatives for shortcut and paste where portals are missing. Storage, engine, search and popup stay.
2. **Order:** warn instead of failing silently, repair GNOME 51, add data control with KDE Plasma, then XFCE and Cinnamon on
   X11, then Sway and Hyprland, with packages following each desktop.
3. **Realistically universal:** history, search, pins, formats, clipboard monitoring and restoring, `pakarppu --toggle`, and
   pasting by hand.
4. **Desktop-specific for good:** the global shortcut, automatic paste, popup position, conflict detection, recognising
   terminals, and ignoring programs by name.
5. **Support officially first:** GNOME on Wayland (50 and 51), then KDE Plasma 6.8 on Wayland. Cinnamon and XFCE on X11 come
   next. Call Sway and Hyprland community-supported until they are tested regularly.
6. **The GNOME-first architecture can evolve step by step.** The boundary that matters most is already in place, and each
   step in section 10 can be released alone without changing how Pakarppu works on GNOME.

## Appendix A: tests run for this audit

All ran on Ubuntu 26.04.1 with GNOME Shell and Mutter 50.1, in private sessions apart from the real desktop. The existing debug
builds were used, which are newer than every source file.

| Test | Result |
|---|---|
| `cargo test` | 73 passed |
| `engine.py` | 32 of 32 checks passed |
| `portal.py shortcut` | 15 of 15 passed |
| `portal.py paste` | First run: one failure, "no CPU while hidden", by one clock tick while two other sandboxes were running. Second run: all passed |
| `companion.py paste` | All passed |
| Plain X server, clipboard (new) | First run: the first copy timed out after 3 s, which also stopped the script early. Two later runs, which first waited for the source program to respond, passed fully. A slow test program is the likely cause, but this was not proven |
| Plain X server, popup with `XDG_CURRENT_DESKTOP=XFCE` (new) | Popup appeared, `--toggle` hid and showed it. GlobalShortcuts, RemoteDesktop and Clipboard portals were all absent |
| Wayland interfaces of Mutter 50.1 (new) | No data control, layer shell or virtual keyboard |

An extra run of `portal.py shortcut` with `FREE_SUPER_V=1` failed two checks. That was a wrong invocation: the option removes
the conflict that the test expects.

**Not run:** `ui.py`, `popup.py`, `settings.py`, `recovery.py`, `rename.py`, `portal.py keys`, `companion.py place` and
`companion.py fallback`. The plain X server was a full-screen Xwayland without a window manager, so it shows how the clipboard
code behaves without GNOME's mirror, not how a complete XFCE or Cinnamon session behaves.
