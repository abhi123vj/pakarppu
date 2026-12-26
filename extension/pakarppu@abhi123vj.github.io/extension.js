// Does for Pakarppu what a Wayland application cannot do itself: place the
// popup at the mouse, see which window had the focus, and press the paste
// keys there. Everything else stays in the application, because a mistake here
// affects the whole desktop.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Mtk from 'gi://Mtk';
import Shell from 'gi://Shell';

import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const APP_ID = 'io.github.abhi123vj.Pakarppu';
const PATH = '/io/github/abhi123vj/Pakarppu/Companion';
// Keep in step with src/companion.rs.
const INTERFACE = `
<node>
  <interface name="io.github.abhi123vj.Pakarppu.Companion">
    <property name="Version" type="u" access="read"/>
    <method name="Prepare">
      <arg type="s" direction="out" name="application"/>
      <arg type="b" direction="out" name="terminal"/>
    </method>
    <method name="Paste">
      <arg type="s" direction="in" name="keys"/>
      <arg type="b" direction="out" name="pasted"/>
    </method>
  </interface>
</node>`;

// The only keys that can be pressed through this interface.
const CHORDS = {
    'ctrl-v': [Clutter.KEY_Control_L, Clutter.KEY_v],
    'ctrl-shift-v': [Clutter.KEY_Control_L, Clutter.KEY_Shift_L, Clutter.KEY_v],
    'shift-insert': [Clutter.KEY_Shift_L, Clutter.KEY_Insert],
};
const TERMINAL_CHORD = 'ctrl-shift-v';
const MODIFIERS = Clutter.ModifierType.SHIFT_MASK | Clutter.ModifierType.CONTROL_MASK |
    Clutter.ModifierType.MOD1_MASK | Clutter.ModifierType.MOD4_MASK;

// How long after Prepare a new window still counts as the popup.
const PLACE_WITHIN_US = 2 * GLib.USEC_PER_SEC;
// How long to wait for the focus to return and for held keys to be released.
const PASTE_WITHIN_US = GLib.USEC_PER_SEC;
const STEP_MS = 10;

export default class PakarppuCompanion extends Extension {
    enable() {
        this._target = null;
        this._terminal = false;
        this._place = null;
        this._paste = null;
        this._watch = Gio.bus_watch_name(Gio.BusType.SESSION, APP_ID, Gio.BusNameWatcherFlags.NONE,
            (_connection, _name, owner) => (this._owner = owner),
            () => (this._owner = null));
        global.window_manager.connectObject('map', (_wm, actor) => this._mapped(actor), this);
        this._object = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._object.export(Gio.DBus.session, PATH);
    }

    disable() {
        this._object.unexport();
        this._object = null;
        global.window_manager.disconnectObject(this);
        Gio.bus_unwatch_name(this._watch);
        this._owner = null;
        this._finishPaste(false);
        this._forgetTarget();
        this._keyboard = null;
        this._place = null;
    }

    get Version() {
        return 1;
    }

    // Called right before the popup appears.
    PrepareAsync(_parameters, invocation) {
        if (!this._allowed(invocation))
            return;
        const focus = global.display.focus_window;
        // An open Pakarppu window must not become its own target.
        if (!focus || !this._isOurs(focus))
            this._setTarget(focus);
        const [x, y] = global.get_pointer();
        this._place = {x, y, until: GLib.get_monotonic_time() + PLACE_WITHIN_US};
        const app = this._target && Shell.WindowTracker.get_default().get_window_app(this._target);
        invocation.return_value(new GLib.Variant('(sb)', [app?.get_id() ?? '', this._terminal]));
    }

    // Presses the paste keys once the window that had the focus has it again.
    PasteAsync([keys], invocation) {
        if (!this._allowed(invocation))
            return;
        this._finishPaste(false);
        const chord = CHORDS[this._terminal ? TERMINAL_CHORD : keys];
        if (!chord || !this._target) {
            invocation.return_value(new GLib.Variant('(b)', [false]));
            return;
        }
        this._keyboard ??= global.stage.context.get_backend().get_default_seat()
            .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this._paste = {
            invocation,
            until: GLib.get_monotonic_time() + PASTE_WITHIN_US,
            press: [...chord],
            release: [],
        };
        this._paste.source = GLib.timeout_add(GLib.PRIORITY_DEFAULT, STEP_MS, () => this._step());
    }

    // One key event at a time, because applications can otherwise see the
    // modifiers change before the key arrives.
    _step() {
        const paste = this._paste;
        if (paste.release.length === 0 && !this._ready()) {
            if (GLib.get_monotonic_time() < paste.until)
                return GLib.SOURCE_CONTINUE;
            paste.source = 0;
            this._finishPaste(false);
            return GLib.SOURCE_REMOVE;
        }
        if (paste.press.length > 0) {
            const key = paste.press.shift();
            this._notify(key, Clutter.KeyState.PRESSED);
            paste.release.unshift(key);
            return GLib.SOURCE_CONTINUE;
        }
        this._notify(paste.release.shift(), Clutter.KeyState.RELEASED);
        if (paste.release.length > 0)
            return GLib.SOURCE_CONTINUE;
        paste.source = 0;
        this._finishPaste(true);
        return GLib.SOURCE_REMOVE;
    }

    // Shift is still down after Shift+Enter and would change the paste keys.
    _ready() {
        const [, , held] = global.get_pointer();
        return this._target && global.display.focus_window === this._target && !(held & MODIFIERS);
    }

    _notify(key, state) {
        this._keyboard.notify_keyval(GLib.get_monotonic_time(), key, state);
    }

    // Also releases what is still pressed, so that no key stays down.
    _finishPaste(pasted) {
        const paste = this._paste;
        if (!paste)
            return;
        this._paste = null;
        if (paste.source)
            GLib.source_remove(paste.source);
        for (const key of paste.release)
            this._notify(key, Clutter.KeyState.RELEASED);
        paste.invocation.return_value(new GLib.Variant('(b)', [pasted]));
    }

    _mapped(actor) {
        const window = actor.meta_window;
        const place = this._place;
        if (!place || !this._isOurs(window) || window.get_transient_for())
            return;
        this._place = null;
        if (GLib.get_monotonic_time() > place.until)
            return;
        const monitor = global.display.get_monitor_index_for_rect(
            new Mtk.Rectangle({x: Math.floor(place.x), y: Math.floor(place.y), width: 1, height: 1}));
        const area = window.get_work_area_for_monitor(Math.max(monitor, 0));
        const {width, height} = window.get_frame_rect();
        const fit = (at, start, space, size) => Math.floor(Math.max(start, Math.min(at, start + space - size)));
        window.move_frame(true, fit(place.x, area.x, area.width, width), fit(place.y, area.y, area.height, height));
    }

    _setTarget(window) {
        this._forgetTarget();
        if (!window)
            return;
        this._target = window;
        this._terminal = isTerminal(window);
        window.connectObject('unmanaged', () => this._forgetTarget(), this);
    }

    _forgetTarget() {
        this._target?.disconnectObject(this);
        this._target = null;
        this._terminal = false;
    }

    _isOurs(window) {
        return window.get_wm_class() === APP_ID;
    }

    // Other programs must not learn the focused window or press keys.
    _allowed(invocation) {
        if (this._owner && invocation.get_sender() === this._owner)
            return true;
        invocation.return_dbus_error('org.freedesktop.DBus.Error.AccessDenied', 'Only Pakarppu may use this');
        return false;
    }
}

function isTerminal(window) {
    // Also recognises a terminal inside another application, if it says so.
    if (Main.inputMethod.content_purpose === Clutter.InputContentPurpose.TERMINAL)
        return true;
    const info = Shell.WindowTracker.get_default().get_window_app(window)?.get_app_info();
    return info?.get_categories()?.split(';').includes('TerminalEmulator') ?? false;
}
