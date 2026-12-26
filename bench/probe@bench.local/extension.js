// Benchmark sandbox only. Runs scripts sent over the private session bus and
// times painted frames, the same way for all programs.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import System from 'system';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const now = () => GLib.get_monotonic_time() / 1000;
const sleep = ms => new Promise(r => GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => (r(), GLib.SOURCE_REMOVE)));
const COPYOUS = 'copyous@boerdereinar.dev';
const APP = 'io.github.abhi123vj.Pakarppu';

// Resolves after the next frame of the stage was painted.
function painted() {
    return new Promise(resolve => {
        const id = global.stage.connect('after-paint', () => {
            global.stage.disconnect(id);
            resolve(now());
        });
        global.stage.queue_redraw();
    });
}

const lib = {
    now, sleep, painted, Main, Gio, GLib,
    gc() { System.gc(); System.gc(); return true; },
    copyous: () => Main.extensionManager.lookup(COPYOUS)?.stateObj,

    // Longest time the shell's main loop did not run while `work` was pending.
    async stall(work) {
        let last = now(), worst = 0;
        const id = GLib.timeout_add(GLib.PRIORITY_HIGH, 1, () => {
            const t = now(); worst = Math.max(worst, t - last); last = t;
            return GLib.SOURCE_CONTINUE;
        });
        const result = await work();
        await sleep(20);
        GLib.source_remove(id);
        return {...result, stall: Math.max(worst, now() - last - 20)};
    },
    async openCopyous() {
        const dialog = lib.copyous().clipboardDialog;
        const start = now();
        Gio.DBus.session.call('org.gnome.Shell.Extensions.Copyous', '/org/gnome/Shell/Extensions/Copyous',
            'org.gnome.Shell.Extensions.Copyous', 'Toggle', null, null, 0, -1, null, null);
        if (!dialog.opened)
            await new Promise(r => { const id = dialog.connect('notify::opened', () => (dialog.disconnect(id), r())); });
        return {ms: await painted() - start};
    },
    // Resolves when a new window of the program has shown its first frame.
    firstFrame(wmClass) {
        return new Promise(resolve => {
            const id = global.display.connect('window-created', (_d, window) => {
                const actor = window.get_compositor_private();
                const f = actor.connect('first-frame', () => {
                    actor.disconnect(f);
                    if (window.get_wm_class() !== wmClass) return;
                    global.display.disconnect(id);
                    resolve();
                });
            });
        });
    },
    // `copyq toggle` is what a GNOME shortcut for CopyQ runs, so its process counts.
    async openCopyq(env) {
        const start = now();
        const first = lib.firstFrame('copyq');
        const launcher = new Gio.SubprocessLauncher({flags: Gio.SubprocessFlags.STDOUT_SILENCE});
        for (const [name, value] of Object.entries(env)) launcher.setenv(name, value, true);
        launcher.spawnv(['copyq', 'toggle']);
        await first;
        return {ms: await painted() - start};
    },
    async openPakarppu() {
        const start = now();
        const first = lib.firstFrame(APP);
        // The same request that `pakarppu --toggle` sends, without starting a second process.
        Gio.DBus.session.call(APP, '/io/github/abhi123vj/Pakarppu', 'org.gtk.Application', 'CommandLine',
            new GLib.Variant('(oaaya{sv})', ['/bench', [new TextEncoder().encode('pakarppu\0'), new TextEncoder().encode('--toggle\0')],
                {options: new GLib.Variant('a{sv}', {toggle: new GLib.Variant('b', true)})}]), null, 0, -1, null, null);
        await first;
        return {ms: await painted() - start};
    },
    async enable(uuid) {
        const start = now();
        Main.extensionManager.enableExtension(uuid);
        while (lib.copyous()?.clipboardDialog === undefined || !lib.copyous()?.entryTracker?._entries.size) await sleep(2);
        await painted();
        return {ms: now() - start};
    },
};

export default class Probe extends Extension {
    enable() {
        this._o = Gio.DBusExportedObject.wrapJSObject(
            '<node><interface name="bench.Probe"><method name="Run"><arg type="s" direction="in"/><arg type="s" direction="out"/></method></interface></node>', this);
        this._o.export(Gio.DBus.session, '/bench/Probe');
    }
    disable() { this._o.unexport(); }
    async RunAsync([code], invocation) {
        let out;
        try {
            out = await new Function('lib', `return (async () => { ${code} })()`)(lib);
        } catch (e) { out = {error: `${e}\n${e.stack}`}; }
        invocation.return_value(new GLib.Variant('(s)', [JSON.stringify(out ?? null)]));
    }
}
