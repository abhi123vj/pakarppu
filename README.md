<img src="data/icons/hicolor/scalable/apps/io.github.abhi123vj.Pakarppu.svg" width="96" alt="Pakarppu logo">

# Pakarppu

*Pakarppu* (പകർപ്പ്) is Malayalam for "copy". The logo is its first letter, പ, bent from a paper clip.

A clipboard history for GNOME, similar to Win+V on Windows. It keeps copied text, files and images on this
computer, opens with a keyboard shortcut and can paste what you pick. Written in Rust with GTK 4 and
libadwaita.

![The popup in the dark theme](docs/screenshots/dark.png)

Developed and tested on Ubuntu 26.04 with GNOME 50 on Wayland. Pasting and placing the popup were also tested with
GNOME 51. Other GNOME systems are untested. KDE Plasma, Sway and Hyprland are not supported yet: most copies would not
be recorded there, and Pakarppu says so.

## Install

On Ubuntu 26.04, for 64-bit Intel and AMD. Add the repository once, then install:

    sudo wget -O /etc/apt/sources.list.d/pakarppu.sources https://abhi123vj.github.io/pakarppu/apt/pakarppu.sources
    sudo apt update
    sudo apt install pakarppu

New versions then arrive with the other updates of the system. The package is also on the
[releases page](https://github.com/abhi123vj/pakarppu/releases).

### Build it yourself

    sudo apt install libgtk-4-dev libadwaita-1-dev dpkg-dev    # needed for building only
    scripts/build-deb.sh
    sudo apt install ./target/deb/pakarppu_0.2.3_amd64.deb

Rust 1.92 or newer is required to build.

If you used `scripts/install-user.sh` before, remove that copy first. It would be started instead of
the package:

    scripts/install-user.sh --uninstall

## First steps

1. Open **Pakarppu** from the applications.
2. Press **Set Up…** to choose the shortcut, normally Super+V. GNOME asks for confirmation.
3. Open the menu, then **Preferences…**, and turn on **Start at Login**.
4. Optional: turn on **Paste Automatically**. In GNOME's "Remote Desktop" dialog, turn on "Allow Remote
   Interaction" and choose Share. Terminals usually need Ctrl+Shift+V under **Paste With**.

| Key | Action |
|---|---|
| Up, Down, Enter | Choose an item. The newest one is selected at first |
| Ctrl+1 to Ctrl+9 | Take one of the first nine items at once |
| Shift+Enter | Take the item without its formatting |
| Ctrl+C | Copy the item without pasting it |
| Typing, Ctrl+F | Search. Letters may be left out: `ubclip` finds `ubuntu-clipboard` |
| Tab, Shift+Tab | Change the filter |
| Space | Enlarge a picture |
| Ctrl+E | Edit a text |
| Ctrl+P | Pin or unpin |
| Delete, then Ctrl+Z | Delete, and undo that within six seconds |
| Shift+Up/Down, Ctrl+A | Select several items, to pin or delete them |
| F10 | Menu |
| Escape | Close |

## GNOME Shell extension (experimental)

An optional extension does what GNOME does not let an application do itself:

- The popup opens at the mouse.
- **Paste Automatically** works without the "Remote Desktop" permission.
- Terminals get Ctrl+Shift+V by themselves. Other applications get the keys chosen under **Paste With**.

It is part of the package but off at first, and is made for GNOME 50 and 51. After installing the package, log out and in
again, then turn it on:

    gnome-extensions enable pakarppu@abhi123vj.github.io

`gnome-extensions disable` with the same name turns it off. Pakarppu works without it as before.

To try changes to the extension without building a package, use `scripts/install-extension.sh`. Its copy in your home
folder is used instead of the packaged one until `scripts/install-extension.sh --uninstall` removes it.
[More about it](docs/phase8-companion.md)

## Update

    sudo apt update && sudo apt install pakarppu

The old version keeps running until it is restarted. From 0.2.3 on, the popup says **Pakarppu was updated** after an
update: press **Restart** there. When updating from an older version, log out and in again, or run:

    gapplication action io.github.abhi123vj.Pakarppu quit
    pakarppu --background

### From Ubuntu Clipboard

This application was called Ubuntu Clipboard before. Installing the package removes the old one. At its first start,
Pakarppu stops the old application and copies its history and settings. Set up the shortcut and **Paste Automatically**
again, because GNOME allows them for each application separately.

The old files stay as a backup, and deleting items in Pakarppu does not change them. Once everything is there, remove
them:

    rm -r ~/.local/share/ubuntu-clipboard ~/.config/ubuntu-clipboard

## Uninstall

    gapplication action io.github.abhi123vj.Pakarppu quit
    sudo apt remove pakarppu
    sudo rm -f /etc/apt/sources.list.d/pakarppu.sources

This keeps your history and settings. To delete them too, along with the autostart entry:

    rm -r ~/.local/share/pakarppu ~/.config/pakarppu
    rm -f ~/.config/autostart/io.github.abhi123vj.Pakarppu.desktop

## Large pictures

- Pictures of up to 64 MB are kept. Pakarppu tells you when one was larger.
- Pictures above about 40 megapixels are kept without a preview, because showing them would take too much memory.

## Graphics cards

On computers with an Intel or AMD card as the primary one and an additional NVIDIA card, Pakarppu does not load the
NVIDIA driver. That saves memory and opens the popup faster. To load all drivers anyway, start it with
`VK_LOADER_DRIVERS_DISABLE=none`.

## Privacy

- Everything stays on this computer. Nothing is sent over the network.
- The history is not encrypted. Only your user account can read the files.
- Passwords are skipped only if the password manager marks them. Otherwise use **Pause Recording**.
- Known password managers are always skipped, but only if they use X11 or mark their copies.
- Links are shown without a preview of the page, because loading one would tell the website about the copy.
- If a setting for what is recorded cannot be read, recording starts paused.
- A damaged history is replaced by an empty one. The old files stay in `~/.local/share/pakarppu`, with `.damaged-1` or
  a higher number in their names. **Delete All** does not remove them, so delete them yourself.
- Single programs can be ignored only if they use X11. Wayland does not reveal where a copy came from.

The documents in `docs` describe the design, the limits and the tests in more detail.

## Licence

[MIT](LICENSE)
