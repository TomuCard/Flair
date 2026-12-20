// Flair's GNOME Shell extension (MIT OR Apache-2.0, like Flair).
//
// GNOME gives the active window to no ordinary application on Wayland. This
// extension tells it to Flair, for its macros, on the session bus:
// - the active window (application, WM_CLASS, title, pid), and a signal when
//   it changes, and the names of each new window (GNOME may leave it in the
//   background: Flair brings it to the front), sent only while Flair
//   watches (during a macro);
// - bringing a window of an application to the front;
// - holding the stop key while a macro runs (the key then does not reach
//   the application), with a signal when it is pressed.
//
// It never sends keys (the RemoteDesktop portal does, with the user's
// permission). It answers Flair alone: the caller's executable must be the
// one written in `flair-exe` by Flair's installation. Its signals go to
// Flair alone too. Nothing is logged but errors, never a title.

import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';

import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

const BUS_NAME = 'io.github.tomucard.Flair.Shell';
const OBJECT_PATH = '/io/github/tomucard/Flair/Shell';
const INTERFACE_NAME = 'io.github.tomucard.Flair.Shell';
const DENIED = `${INTERFACE_NAME}.Error.Denied`;

const INTERFACE = `<node>
  <interface name="${INTERFACE_NAME}">
    <property name="Version" type="s" access="read"/>
    <method name="ActiveWindow">
      <arg type="s" direction="out" name="app"/>
      <arg type="s" direction="out" name="wm_class"/>
      <arg type="s" direction="out" name="wm_instance"/>
      <arg type="s" direction="out" name="title"/>
      <arg type="u" direction="out" name="pid"/>
      <arg type="t" direction="out" name="id"/>
    </method>
    <method name="Watch">
      <arg type="b" direction="in" name="on"/>
    </method>
    <method name="Activate">
      <arg type="as" direction="in" name="names"/>
      <arg type="b" direction="out" name="done"/>
    </method>
    <method name="GrabStop">
      <arg type="s" direction="in" name="accelerator"/>
      <arg type="b" direction="out" name="grabbed"/>
    </method>
    <method name="ReleaseStop"/>
    <signal name="ActiveChanged">
      <arg type="s" name="app"/>
      <arg type="s" name="wm_class"/>
      <arg type="s" name="wm_instance"/>
      <arg type="s" name="title"/>
      <arg type="u" name="pid"/>
      <arg type="t" name="id"/>
    </signal>
    <signal name="WindowCreated">
      <arg type="as" name="names"/>
    </signal>
    <signal name="StopPressed"/>
  </interface>
</node>`;

/** What tells a window's application: lowercase, `.desktop` dropped. */
function names(win) {
    const app = Shell.WindowTracker.get_default().get_window_app(win);
    const id = app?.get_id() ?? '';
    return [id.replace(/\.desktop$/, ''), win.get_wm_class() ?? '', win.get_wm_class_instance() ?? '']
        .filter(n => n !== '')
        .map(n => n.toLowerCase());
}

/** `[app, wm_class, wm_instance, title, pid, id]` of a window, or of none. */
function describe(win) {
    if (!win)
        return ['', '', '', '', 0, 0];
    const app = Shell.WindowTracker.get_default().get_window_app(win);
    const pid = win.get_pid();
    return [
        app?.get_id() ?? '',
        win.get_wm_class() ?? '',
        win.get_wm_class_instance() ?? '',
        win.get_title() ?? '',
        pid > 0 ? pid : 0,
        win.get_id(),
    ];
}

class Service {
    constructor(extension) {
        this._extension = extension;
        // The unique bus name of the Flair process already checked.
        this._flair = null;
        this._flairWatch = 0;
        this._focusId = 0;
        this._createdId = 0;
        this._stop = null;
        this._exported = Gio.DBusExportedObject.wrapJSObject(INTERFACE, this);
        this._exported.export(Gio.DBus.session, OBJECT_PATH);
        this._nameId = Gio.bus_own_name_on_connection(
            Gio.DBus.session, BUS_NAME, Gio.BusNameOwnerFlags.NONE, null, null);
    }

    destroy() {
        this._forgetFlair();
        Gio.bus_unown_name(this._nameId);
        this._exported.unexport();
    }

    get Version() {
        return this._extension.metadata['version-name'] ?? '';
    }

    // --- Who may call -------------------------------------------------

    /** The executable allowed: written by Flair's installation. */
    _allowedExe() {
        try {
            const file = GLib.build_filenamev([this._extension.path, 'flair-exe']);
            const [, bytes] = GLib.file_get_contents(file);
            return new TextDecoder().decode(bytes).trim();
        } catch {
            return '';
        }
    }

    /** Calls `then()` when the caller is Flair, else answers an error. */
    _guard(invocation, then) {
        const sender = invocation.get_sender();
        if (sender !== null && sender === this._flair) {
            then();
            return;
        }
        Gio.DBus.session.call(
            'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
            'GetConnectionUnixProcessID', new GLib.Variant('(s)', [sender]),
            new GLib.VariantType('(u)'), Gio.DBusCallFlags.NONE, -1, null,
            (connection, result) => {
                let allowed = false;
                try {
                    const [pid] = connection.call_finish(result).deep_unpack();
                    let exe = GLib.file_read_link(`/proc/${pid}/exe`);
                    // Replaced by an update while it runs.
                    exe = exe.replace(/ \(deleted\)$/, '');
                    const wanted = this._allowedExe();
                    allowed = wanted !== '' && exe === wanted;
                } catch (e) {
                    logError(e, 'Flair: caller not checked');
                }
                if (!allowed) {
                    invocation.return_dbus_error(DENIED, 'Only Flair may call this extension');
                    return;
                }
                this._setFlair(sender);
                then();
            });
    }

    _setFlair(sender) {
        if (this._flair === sender)
            return;
        this._forgetFlair();
        this._flair = sender;
        // Flair quits or crashes during a macro: nothing stays watched nor held.
        this._flairWatch = Gio.bus_watch_name_on_connection(
            Gio.DBus.session, sender, Gio.BusNameWatcherFlags.NONE,
            null, () => this._forgetFlair());
    }

    _forgetFlair() {
        this._watch(false);
        this._releaseStop();
        if (this._flairWatch !== 0) {
            Gio.bus_unwatch_name(this._flairWatch);
            this._flairWatch = 0;
        }
        this._flair = null;
    }

    /** A signal for Flair alone. */
    _emit(name, parameters) {
        if (this._flair === null)
            return;
        Gio.DBus.session.emit_signal(
            this._flair, OBJECT_PATH, INTERFACE_NAME, name, parameters);
    }

    // --- Methods --------------------------------------------------------

    ActiveWindowAsync(_parameters, invocation) {
        this._guard(invocation, () => {
            const window = describe(global.display.focus_window);
            invocation.return_value(new GLib.Variant('(ssssut)', window));
        });
    }

    WatchAsync([on], invocation) {
        this._guard(invocation, () => {
            this._watch(on);
            invocation.return_value(null);
        });
    }

    _watch(on) {
        if (on && this._focusId === 0) {
            this._focusId = global.display.connect('notify::focus-window', () => {
                const window = describe(global.display.focus_window);
                this._emit('ActiveChanged', new GLib.Variant('(ssssut)', window));
            });
            this._createdId = global.display.connect('window-created', (_display, win) => {
                // Its application is known once the window is shown.
                const shown = win.connect('shown', () => {
                    win.disconnect(shown);
                    this._emit('WindowCreated', new GLib.Variant('(as)', [names(win)]));
                });
            });
        } else if (!on && this._focusId !== 0) {
            global.display.disconnect(this._focusId);
            global.display.disconnect(this._createdId);
            this._focusId = 0;
            this._createdId = 0;
        }
    }

    ActivateAsync([wanted], invocation) {
        this._guard(invocation, () => {
            const lower = wanted.map(n => n.toLowerCase());
            // Most recently used first.
            const windows = global.display.get_tab_list(Meta.TabList.NORMAL_ALL, null);
            const found = windows.find(w => names(w).some(n => lower.includes(n)));
            if (found)
                Main.activateWindow(found);
            invocation.return_value(new GLib.Variant('(b)', [found !== undefined]));
        });
    }

    GrabStopAsync([accelerator], invocation) {
        this._guard(invocation, () => {
            this._releaseStop();
            const action = global.display.grab_accelerator(accelerator, Meta.KeyBindingFlags.NONE);
            if (action === Meta.KeyBindingAction.NONE) {
                invocation.return_value(new GLib.Variant('(b)', [false]));
                return;
            }
            const name = Meta.external_binding_name_for_action(action);
            Main.wm.allowKeybinding(name, Shell.ActionMode.ALL);
            const signal = global.display.connect('accelerator-activated', (_display, pressed) => {
                if (pressed === action)
                    this._emit('StopPressed', null);
            });
            this._stop = {action, name, signal};
            invocation.return_value(new GLib.Variant('(b)', [true]));
        });
    }

    ReleaseStopAsync(_parameters, invocation) {
        this._guard(invocation, () => {
            this._releaseStop();
            invocation.return_value(null);
        });
    }

    _releaseStop() {
        if (this._stop === null)
            return;
        global.display.disconnect(this._stop.signal);
        Main.wm.allowKeybinding(this._stop.name, Shell.ActionMode.NONE);
        global.display.ungrab_accelerator(this._stop.action);
        this._stop = null;
    }
}

export default class FlairExtension extends Extension {
    enable() {
        this._service = new Service(this);
    }

    disable() {
        this._service?.destroy();
        this._service = null;
    }
}
