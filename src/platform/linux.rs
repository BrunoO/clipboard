use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt, CreateWindowAux, EventMask, InputFocus, Window,
    WindowClass, CLIENT_MESSAGE_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as XTestConnectionExt;
use x11rb::rust_connection::RustConnection;

static PREVIOUS_X11_WINDOW: AtomicU32 = AtomicU32::new(0);

const X11_RECONNECT_BACKOFF: Duration = Duration::from_secs(5);

struct X11Session {
    conn: RustConnection,
    root: Window,
    net_active_window: u32,
    net_wm_pid: u32,
    wm_class: u32,
    clipboard: u32,
    targets: u32,
    password_manager_hint: u32,
    cipherclipboard_targets: u32,
    net_wm_state: u32,
    net_wm_state_hidden: u32,
}

impl X11Session {
    fn connect() -> Option<Self> {
        let (conn, screen_num) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen_num)?.root;

        // Pipeline all atom interning requests in a single flush/round-trip batch.
        let c_active = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW").ok()?;
        let c_pid = conn.intern_atom(true, b"_NET_WM_PID").ok()?;
        let c_class = conn.intern_atom(true, b"WM_CLASS").ok()?;
        let c_clipboard = conn.intern_atom(false, b"CLIPBOARD").ok()?;
        let c_targets = conn.intern_atom(false, b"TARGETS").ok()?;
        let c_hint = conn.intern_atom(false, b"x-kde-passwordManagerHint").ok()?;
        let c_prop = conn.intern_atom(false, b"_CIPHERCLIPBOARD_TARGETS").ok()?;
        let c_wm_state = conn.intern_atom(false, b"_NET_WM_STATE").ok()?;
        let c_wm_state_hidden = conn.intern_atom(false, b"_NET_WM_STATE_HIDDEN").ok()?;

        let net_active_window = c_active.reply().ok().map_or(0, |r| r.atom);
        let net_wm_pid = c_pid.reply().ok().map_or(0, |r| r.atom);
        let wm_class = c_class.reply().ok().map_or(0, |r| r.atom);
        let clipboard = c_clipboard.reply().ok().map_or(0, |r| r.atom);
        let targets = c_targets.reply().ok().map_or(0, |r| r.atom);
        let password_manager_hint = c_hint.reply().ok().map_or(0, |r| r.atom);
        let cipherclipboard_targets = c_prop.reply().ok().map_or(0, |r| r.atom);
        let net_wm_state = c_wm_state.reply().ok().map_or(0, |r| r.atom);
        let net_wm_state_hidden = c_wm_state_hidden.reply().ok().map_or(0, |r| r.atom);

        Some(Self {
            conn,
            root,
            net_active_window,
            net_wm_pid,
            wm_class,
            clipboard,
            targets,
            password_manager_hint,
            cipherclipboard_targets,
            net_wm_state,
            net_wm_state_hidden,
        })
    }
}

enum X11State {
    Uninitialized,
    Connected(Box<X11Session>),
    Unavailable(Instant),
}

thread_local! {
    static X11_STATE: RefCell<X11State> = const { RefCell::new(X11State::Uninitialized) };
}

/// Runs `f` with this thread's persistent X11 connection and cached atoms.
/// Avoids reconnecting on every UI frame or 200ms monitor tick, and backs off
/// when X11 is unavailable (e.g. pure Wayland).
fn with_x11<T>(f: impl FnOnce(&X11Session) -> Option<T>) -> Option<T> {
    X11_STATE.with(|cell| {
        let mut state = cell.borrow_mut();
        let needs_connect = match &*state {
            X11State::Uninitialized => true,
            X11State::Unavailable(next_retry) => Instant::now() >= *next_retry,
            X11State::Connected(_) => false,
        };
        if needs_connect {
            *state = X11Session::connect().map_or_else(
                || X11State::Unavailable(Instant::now() + X11_RECONNECT_BACKOFF),
                |s| X11State::Connected(Box::new(s)),
            );
        }
        let X11State::Connected(session) = &*state else {
            return None;
        };
        let result = f(session);
        // If the underlying X11 connection died, drop it so the next call reconnects.
        if result.is_none() && session.conn.flush().is_err() {
            *state = X11State::Uninitialized;
        }
        result
    })
}

fn active_window_and_pid_in(s: &X11Session) -> Option<(Window, Option<u32>)> {
    if s.net_active_window == 0 {
        return None;
    }

    let active_reply = s
        .conn
        .get_property(false, s.root, s.net_active_window, AtomEnum::WINDOW, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    let win = active_reply.value32()?.next()?;
    if win == 0 {
        return None;
    }

    let pid = window_pid(s, win);

    Some((win, pid))
}

/// Reads `_NET_WM_PID` from `win`, if the atom and property are available.
fn window_pid(s: &X11Session, win: Window) -> Option<u32> {
    if s.net_wm_pid == 0 {
        return None;
    }
    s.conn
        .get_property(false, win, s.net_wm_pid, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()?
        .next()
}

fn active_window_and_pid() -> Option<(Window, Option<u32>)> {
    with_x11(active_window_and_pid_in)
}

/// Reads `/proc/<pid>/comm` for a short process name (Linux).
fn proc_comm(pid: u32) -> Option<String> {
    let comm = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    let trimmed = comm.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Builds a [`super::SourceApp`] from an X11 window and its optional pid.
fn window_source_app(s: &X11Session, win: Window, pid: Option<u32>) -> Option<super::SourceApp> {
    if win == 0 {
        return None;
    }
    // Self-copies: pin the id to our own executable so the UI can hide them.
    if pid == Some(std::process::id()) {
        let id = super::own_source_app_id()?;
        return Some(super::SourceApp {
            name: "CipherClipboard".to_string(),
            id,
        });
    }
    // WM_CLASS holds two NUL-separated strings: res_name, then res_class.
    let class = s
        .conn
        .get_property(false, win, s.wm_class, AtomEnum::STRING, 0, 1024)
        .ok()?
        .reply()
        .ok()?;
    let mut parts = class
        .value
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty());
    let res_name = parts
        .next()
        .map(|part| String::from_utf8_lossy(part).into_owned());
    let res_class = parts
        .next()
        .map(|part| String::from_utf8_lossy(part).into_owned());
    let id = res_class.or(res_name)?;
    let name = pid.and_then(proc_comm).unwrap_or_else(|| id.clone());
    Some(super::SourceApp { name, id })
}

/// Best-effort source application for the current clipboard content on X11.
///
/// Prefers the active window (clipboard managers often own the `CLIPBOARD`
/// selection, which would misattribute copies to the manager); falls back to
/// the selection owner. Returns `None` on pure Wayland, where no global
/// clipboard owner is exposed.
pub(super) fn clipboard_source_app() -> Option<super::SourceApp> {
    with_x11(|s| {
        // 1. Active window at detection time.
        if let Some((win, pid)) = active_window_and_pid_in(s) {
            if let Some(app) = window_source_app(s, win, pid) {
                return Some(app);
            }
        }
        // 2. Fallback: the CLIPBOARD selection owner.
        if s.clipboard != 0 {
            let owner = s
                .conn
                .get_selection_owner(s.clipboard)
                .ok()?
                .reply()
                .ok()?
                .owner;
            if owner != 0 && owner != s.root {
                let pid = window_pid(s, owner);
                return window_source_app(s, owner, pid);
            }
        }
        None
    })
}

pub(super) fn is_active() -> Option<bool> {
    let (_win, pid) = active_window_and_pid()?;
    pid.map(|p| p == std::process::id())
}

pub(super) fn capture_frontmost() {
    if let Some((win, pid)) = active_window_and_pid() {
        if pid != Some(std::process::id()) {
            PREVIOUS_X11_WINDOW.store(win, Ordering::Relaxed);
        }
    }
}

pub(super) fn restore_focus() {
    let win = PREVIOUS_X11_WINDOW.load(Ordering::Relaxed);
    if win == 0 {
        return;
    }

    let _ = with_x11(|s| {
        if s.net_active_window != 0 {
            let event = ClientMessageEvent {
                response_type: CLIENT_MESSAGE_EVENT,
                format: 32,
                sequence: 0,
                window: win,
                type_: s.net_active_window,
                data: [1, x11rb::CURRENT_TIME, 0, 0, 0].into(),
            };
            let _ = s.conn.send_event(
                false,
                s.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            );
        }

        let _ = s
            .conn
            .set_input_focus(InputFocus::PARENT, win, x11rb::CURRENT_TIME);
        let _ = s.conn.flush();
        Some(())
    });
}

/// Finds the first top-level X11 window owned by `pid`.
fn find_toplevel_window_for_pid(s: &X11Session, pid: u32) -> Option<Window> {
    let tree = s.conn.query_tree(s.root).ok()?.reply().ok()?;
    tree.children
        .into_iter()
        .find(|&win| window_pid(s, win) == Some(pid))
}

/// Asks the window manager to unminimize and focus `win`.
fn activate_x11_window(s: &X11Session, win: Window) {
    if s.net_wm_state != 0 && s.net_wm_state_hidden != 0 {
        let event = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: win,
            type_: s.net_wm_state,
            data: [0, s.net_wm_state_hidden, 0, 1, 0].into(),
        };
        let _ = s.conn.send_event(
            false,
            s.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        );
    }
    if s.net_active_window != 0 {
        let event = ClientMessageEvent {
            response_type: CLIENT_MESSAGE_EVENT,
            format: 32,
            sequence: 0,
            window: win,
            type_: s.net_active_window,
            data: [1, x11rb::CURRENT_TIME, 0, 0, 0].into(),
        };
        let _ = s.conn.send_event(
            false,
            s.root,
            EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
            event,
        );
    }
    let _ = s.conn.map_window(win);
    let _ = s.conn.flush();
}

pub(super) fn order_front_main_window() {
    let pid = std::process::id();
    let _ = with_x11(|s| {
        let win = find_toplevel_window_for_pid(s, pid)?;
        activate_x11_window(s, win);
        Some(())
    });
}

pub(super) fn wake_hidden_window_for_hotkey() {
    order_front_main_window();
}

pub(super) fn activate_existing_instance(pid: Option<u32>) -> bool {
    let Some(pid) = pid else {
        return false;
    };
    with_x11(|s| {
        let win = find_toplevel_window_for_pid(s, pid)?;
        activate_x11_window(s, win);
        Some(())
    })
    .is_some()
}

pub(super) fn is_target_foreground() -> bool {
    let target_win = PREVIOUS_X11_WINDOW.load(Ordering::Relaxed);
    if target_win == 0 {
        return false;
    }
    active_window_and_pid().is_some_and(|(win, _)| win == target_win)
}

fn find_keycode<C: Connection>(conn: &C, target_keysym: u32) -> Option<u8> {
    let min_kc = conn.setup().min_keycode;
    let max_kc = conn.setup().max_keycode;
    let count = max_kc.checked_sub(min_kc)?.saturating_add(1);
    let mapping = conn
        .get_keyboard_mapping(min_kc, count)
        .ok()?
        .reply()
        .ok()?;
    let per_kc = usize::from(mapping.keysyms_per_keycode);
    if per_kc == 0 {
        return None;
    }
    for (idx, chunk) in mapping.keysyms.chunks(per_kc).enumerate() {
        if chunk.contains(&target_keysym) {
            let offset = u8::try_from(idx).ok()?;
            return min_kc.checked_add(offset);
        }
    }
    None
}

pub(super) fn simulate_paste() {
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_V_LOWER: u32 = 0x0076;

    let _ = with_x11(|s| {
        let ctrl_kc = find_keycode(&s.conn, XK_CONTROL_L)?;
        let v_kc = find_keycode(&s.conn, XK_V_LOWER)?;
        send_ctrl_v_xtest(s, ctrl_kc, v_kc);
        Some(())
    });
}

fn send_ctrl_v_xtest(s: &X11Session, ctrl_kc: u8, v_kc: u8) {
    const KEY_PRESS: u8 = 2;
    const KEY_RELEASE: u8 = 3;

    let _ = s
        .conn
        .xtest_fake_input(KEY_PRESS, ctrl_kc, 0, s.root, 0, 0, 0);
    let _ = s.conn.xtest_fake_input(KEY_PRESS, v_kc, 0, s.root, 0, 0, 0);
    let _ = s.conn.flush();

    std::thread::sleep(Duration::from_millis(15));

    let _ = s
        .conn
        .xtest_fake_input(KEY_RELEASE, v_kc, 0, s.root, 0, 0, 0);
    let _ = s
        .conn
        .xtest_fake_input(KEY_RELEASE, ctrl_kc, 0, s.root, 0, 0, 0);
    let _ = s.conn.flush();
}

pub(super) const fn read_clipboard_files() -> super::ClipboardFilesRead {
    super::ClipboardFilesRead::NotAvailable
}

pub(super) fn write_clipboard_files(_file_urls: &[String]) -> Result<(), String> {
    Err("File clipboard replay is not supported on Linux yet.".to_string())
}

fn modifier_keysyms(modifiers: global_hotkey::hotkey::Modifiers) -> Vec<u32> {
    const XK_SHIFT_L: u32 = 0xffe1;
    const XK_SHIFT_R: u32 = 0xffe2;
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_CONTROL_R: u32 = 0xffe4;
    const XK_ALT_L: u32 = 0xffe9;
    const XK_ALT_R: u32 = 0xffea;
    const XK_SUPER_L: u32 = 0xffeb;
    const XK_SUPER_R: u32 = 0xffec;

    let mut syms = Vec::new();
    if modifiers.contains(global_hotkey::hotkey::Modifiers::CONTROL) {
        syms.extend_from_slice(&[XK_CONTROL_L, XK_CONTROL_R]);
    }
    if modifiers.contains(global_hotkey::hotkey::Modifiers::SHIFT) {
        syms.extend_from_slice(&[XK_SHIFT_L, XK_SHIFT_R]);
    }
    if modifiers.contains(global_hotkey::hotkey::Modifiers::ALT) {
        syms.extend_from_slice(&[XK_ALT_L, XK_ALT_R]);
    }
    if modifiers.contains(global_hotkey::hotkey::Modifiers::META) {
        syms.extend_from_slice(&[XK_SUPER_L, XK_SUPER_R]);
    }
    syms
}

fn keycode_is_pressed(keymap: &[u8; 32], kc: u8) -> bool {
    let byte_idx = usize::from(kc / 8);
    let bit_mask = 1_u8 << (kc % 8);
    (keymap[byte_idx] & bit_mask) != 0
}

pub(super) fn are_modifiers_held(modifiers: global_hotkey::hotkey::Modifiers) -> bool {
    let syms = modifier_keysyms(modifiers);
    if syms.is_empty() {
        return false;
    }
    with_x11(|s| {
        let reply = s.conn.query_keymap().ok()?.reply().ok()?;
        let held = syms.iter().any(|&sym| {
            find_keycode(&s.conn, sym).is_some_and(|kc| keycode_is_pressed(&reply.keys, kc))
        });
        Some(held)
    })
    .unwrap_or(false)
}

pub(super) fn simulate_paste_foreground(
    release_modifiers: global_hotkey::hotkey::Modifiers,
) -> Result<(), &'static str> {
    const XK_CONTROL_L: u32 = 0xffe3;
    const XK_V_LOWER: u32 = 0x0076;
    const KEY_RELEASE: u8 = 3;

    let syms = modifier_keysyms(release_modifiers);
    let res = with_x11(|s| {
        let ctrl_kc = find_keycode(&s.conn, XK_CONTROL_L)?;
        let v_kc = find_keycode(&s.conn, XK_V_LOWER)?;

        if !syms.is_empty() {
            if let Ok(Ok(reply)) = s.conn.query_keymap().map(x11rb::cookie::Cookie::reply) {
                for &sym in &syms {
                    if let Some(kc) = find_keycode(&s.conn, sym) {
                        if keycode_is_pressed(&reply.keys, kc) {
                            let _ = s.conn.xtest_fake_input(KEY_RELEASE, kc, 0, s.root, 0, 0, 0);
                        }
                    }
                }
            }
        }

        send_ctrl_v_xtest(s, ctrl_kc, v_kc);
        Some(())
    });

    if res.is_some() {
        Ok(())
    } else {
        Err("Wayland paste simulation unavailable")
    }
}

/// Marker emission is intentionally unavailable on Linux/X11.
///
/// `arboard` owns the `CLIPBOARD` selection when a secret is copied, so adding
/// `x-kde-passwordManagerHint` would require taking ownership and proxying every
/// requested target. Detection remains available via [`is_clipboard_concealed`],
/// and the UI discloses this limitation.
pub(super) fn mark_clipboard_concealed() {
    #[cfg(test)]
    MARK_CALLED.store(true, Ordering::Release);
}

#[cfg(test)]
static MARK_CALLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(test)]
pub(super) fn reset_mark_called() {
    MARK_CALLED.store(false, Ordering::Release);
}

#[cfg(test)]
pub(super) fn mark_called() -> bool {
    MARK_CALLED.load(Ordering::Acquire)
}

pub(super) const fn is_clipboard_excel() -> bool {
    false
}

/// Detects concealed clipboard entries on X11 (e.g. `KeePassXC`, Bitwarden, 1Password)
/// by inspecting the `CLIPBOARD` selection's advertised `TARGETS` for
/// `x-kde-passwordManagerHint`.
pub(super) fn is_clipboard_concealed() -> bool {
    with_x11(|s| {
        if s.clipboard == 0
            || s.targets == 0
            || s.password_manager_hint == 0
            || s.cipherclipboard_targets == 0
        {
            return Some(false);
        }

        // Fast path: if nobody owns CLIPBOARD, there's nothing concealed.
        let owner_reply = s.conn.get_selection_owner(s.clipboard).ok()?.reply().ok()?;
        if owner_reply.owner == 0 {
            return Some(false);
        }

        let win = s.conn.generate_id().ok()?;
        if s.conn
            .create_window(
                0,
                win,
                s.root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new(),
            )
            .is_err()
        {
            return Some(false);
        }

        let concealed = s
            .conn
            .convert_selection(
                win,
                s.clipboard,
                s.targets,
                s.cipherclipboard_targets,
                x11rb::CURRENT_TIME,
            )
            .is_ok()
            && s.conn.flush().is_ok()
            && poll_selection_for_hint(&s.conn, win, s.password_manager_hint);

        let _ = s.conn.destroy_window(win);
        let _ = s.conn.flush();
        Some(concealed)
    })
    .unwrap_or(false)
}

fn poll_selection_for_hint(conn: &RustConnection, win: u32, hint_atom: u32) -> bool {
    use x11rb::protocol::Event;

    let deadline = Instant::now() + Duration::from_millis(50);
    while Instant::now() < deadline {
        match conn.poll_for_event() {
            Ok(Some(Event::SelectionNotify(ev))) => {
                if ev.requestor != win {
                    continue;
                }
                if ev.property == 0 {
                    return false;
                }
                return conn
                    .get_property(true, win, ev.property, AtomEnum::ATOM, 0, 1024)
                    .ok()
                    .and_then(|cookie| cookie.reply().ok())
                    .and_then(|reply| {
                        reply
                            .value32()
                            .map(|mut atoms| atoms.any(|a| a == hint_atom))
                    })
                    .unwrap_or(false);
            }
            Ok(Some(_)) => {}
            Ok(None) => std::thread::sleep(Duration::from_millis(2)),
            Err(_) => break,
        }
    }
    false
}

// ---------------------------------------------------------------------------
// X11 Quote-Key Global Hotkey Fallback
// ---------------------------------------------------------------------------

mod x11_quote_hotkey {
    use eframe::egui;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use std::sync::mpsc::{self, Sender, SyncSender};
    use std::thread;
    use std::time::Duration;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, GrabMode, KeyButMask, ModMask, Window};
    use x11rb::protocol::Event;

    enum Msg {
        Register(HotKey, crate::hotkey::HotkeyAction, Sender<Result<(), ()>>),
        Clear,
        Shutdown,
    }

    /// Fallback X11 key-grab listener used when `global-hotkey` fails to register
    /// `Code::Quote` on certain Linux X11 keyboard layouts.
    pub(crate) struct QuoteHotkeyFallback {
        tx: Sender<Msg>,
        handle: Option<thread::JoinHandle<()>>,
    }

    impl QuoteHotkeyFallback {
        pub(crate) fn new(
            hotkey_tx: SyncSender<()>,
            paste_next_tx: crossbeam_channel::Sender<()>,
            quick_transform_tx: SyncSender<()>,
            ctx: egui::Context,
        ) -> Self {
            let (tx, rx) = mpsc::channel::<Msg>();
            let handle = thread::Builder::new()
                .name("x11-quote-hotkey".to_string())
                .spawn(move || run_loop(&rx, &hotkey_tx, &paste_next_tx, &quick_transform_tx, &ctx))
                .ok();
            Self { tx, handle }
        }

        pub(crate) fn try_register(&self, hk: HotKey, action: crate::hotkey::HotkeyAction) -> bool {
            if hk.key != Code::Quote {
                return false;
            }
            let (reply_tx, reply_rx) = mpsc::channel();
            if self.tx.send(Msg::Register(hk, action, reply_tx)).is_err() {
                return false;
            }
            matches!(reply_rx.recv(), Ok(Ok(())))
        }

        pub(crate) fn clear(&self) {
            let _ = self.tx.send(Msg::Clear);
        }

        pub(crate) fn shutdown(&mut self) {
            let _ = self.tx.send(Msg::Shutdown);
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    fn mods_to_x11(mods: Modifiers) -> ModMask {
        let mut mask = ModMask::default();
        if mods.contains(Modifiers::CONTROL) {
            mask |= ModMask::CONTROL;
        }
        if mods.contains(Modifiers::SHIFT) {
            mask |= ModMask::SHIFT;
        }
        if mods.contains(Modifiers::ALT) {
            mask |= ModMask::M1;
        }
        if mods.contains(Modifiers::META) {
            mask |= ModMask::M4;
        }
        mask
    }

    fn ignored_mods() -> [ModMask; 4] {
        [
            ModMask::default(),
            ModMask::M2,
            ModMask::LOCK,
            ModMask::M2 | ModMask::LOCK,
        ]
    }

    fn find_quote_keycode<C: Connection>(conn: &C) -> Option<u8> {
        const XK_UGRAVE: u32 = 0x00f9;
        const XK_APOSTROPHE: u32 = 0x0027;
        let min_kc = conn.setup().min_keycode;
        let max_kc = conn.setup().max_keycode;
        let count = max_kc.checked_sub(min_kc)?.saturating_add(1);
        let mapping = conn
            .get_keyboard_mapping(min_kc, count)
            .ok()?
            .reply()
            .ok()?;
        let per_kc = usize::from(mapping.keysyms_per_keycode);
        if per_kc == 0 {
            return None;
        }
        for target in [XK_UGRAVE, XK_APOSTROPHE] {
            for (idx, chunk) in mapping.keysyms.chunks(per_kc).enumerate() {
                if chunk.contains(&target) {
                    if let Ok(offset) = u8::try_from(idx) {
                        if let Some(kc) = min_kc.checked_add(offset) {
                            return Some(kc);
                        }
                    }
                }
            }
        }
        None
    }

    fn ungrab_all<C: Connection>(
        conn: &C,
        root: Window,
        grabs: &mut Vec<(u8, ModMask, crate::hotkey::HotkeyAction)>,
    ) {
        for (kc, mods, _) in grabs.drain(..) {
            for m in ignored_mods() {
                let _ = conn.ungrab_key(kc, root, mods | m);
            }
        }
        let _ = conn.flush();
    }

    fn drain_until_shutdown(rx: &mpsc::Receiver<Msg>) {
        while let Ok(msg) = rx.recv() {
            match msg {
                Msg::Register(_, _, reply) => {
                    let _ = reply.send(Err(()));
                }
                Msg::Clear => {}
                Msg::Shutdown => break,
            }
        }
    }

    fn poll_x11_key_events(
        conn: &x11rb::rust_connection::RustConnection,
        grabs: &[(u8, ModMask, crate::hotkey::HotkeyAction)],
        full_mask: KeyButMask,
        hotkey_tx: &SyncSender<()>,
        paste_next_tx: &crossbeam_channel::Sender<()>,
        quick_transform_tx: &SyncSender<()>,
        ctx: &egui::Context,
    ) {
        while let Ok(Some(event)) = conn.poll_for_event() {
            if let Event::KeyPress(ev) = event {
                let ev_mods = ModMask::from((ev.state & full_mask).bits());
                if let Some(&(_, _, action)) = grabs
                    .iter()
                    .find(|&&(kc, mods, _)| kc == ev.detail && mods == ev_mods)
                {
                    match action {
                        crate::hotkey::HotkeyAction::ToggleWindow => {
                            crate::platform::capture_active_window();
                            let _ = hotkey_tx.try_send(());
                            ctx.request_repaint();
                        }
                        crate::hotkey::HotkeyAction::PasteNext => {
                            if !crate::platform::is_paste_next_in_flight() {
                                if let Err(e) = paste_next_tx.try_send(()) {
                                    crate::logging::log_message(
                                        "WARN",
                                        &format!("Paste Next channel full/closed: {e}"),
                                    );
                                }
                                ctx.request_repaint();
                            }
                        }
                        crate::hotkey::HotkeyAction::QuickTransform => {
                            if !crate::platform::is_paste_next_in_flight() {
                                let _ = quick_transform_tx.try_send(());
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }
        }
    }

    fn grab_quote_key(
        conn: &x11rb::rust_connection::RustConnection,
        root: u32,
        grabs: &mut Vec<(u8, ModMask, crate::hotkey::HotkeyAction)>,
        hk: HotKey,
        action: crate::hotkey::HotkeyAction,
    ) -> Result<(), ()> {
        let kc = find_quote_keycode(conn).ok_or(())?;
        let mods = mods_to_x11(hk.mods);
        let ok = ignored_mods().into_iter().all(|m| {
            conn.grab_key(false, root, mods | m, kc, GrabMode::ASYNC, GrabMode::ASYNC)
                .is_ok()
        });
        let _ = conn.flush();
        if ok {
            grabs.push((kc, mods, action));
            Ok(())
        } else {
            Err(())
        }
    }

    fn handle_x11_msg(
        conn: &x11rb::rust_connection::RustConnection,
        root: u32,
        grabs: &mut Vec<(u8, ModMask, crate::hotkey::HotkeyAction)>,
        msg: Msg,
    ) -> bool {
        match msg {
            Msg::Register(hk, action, reply) => {
                let _ = reply.send(grab_quote_key(conn, root, grabs, hk, action));
                true
            }
            Msg::Clear => {
                ungrab_all(conn, root, grabs);
                true
            }
            Msg::Shutdown => {
                ungrab_all(conn, root, grabs);
                false
            }
        }
    }

    fn run_loop(
        rx: &mpsc::Receiver<Msg>,
        hotkey_tx: &SyncSender<()>,
        paste_next_tx: &crossbeam_channel::Sender<()>,
        quick_transform_tx: &SyncSender<()>,
        ctx: &egui::Context,
    ) {
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            // Still drain messages until shutdown so callers don't block
            drain_until_shutdown(rx);
            return;
        };
        let Some(root) = conn.setup().roots.get(screen_num).map(|s| s.root) else {
            return;
        };

        let mut grabs: Vec<(u8, ModMask, crate::hotkey::HotkeyAction)> = Vec::new();
        let full_mask =
            KeyButMask::CONTROL | KeyButMask::SHIFT | KeyButMask::MOD4 | KeyButMask::MOD1;

        loop {
            if !grabs.is_empty() {
                poll_x11_key_events(
                    &conn,
                    &grabs,
                    full_mask,
                    hotkey_tx,
                    paste_next_tx,
                    quick_transform_tx,
                    ctx,
                );
            }

            let next_msg = if grabs.is_empty() {
                // Zero idle wakeups while no fallback Quote hotkey is registered.
                rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(Duration::from_millis(50))
            };

            match next_msg {
                Ok(msg) => {
                    if !handle_x11_msg(&conn, root, &mut grabs, msg) {
                        return;
                    }
                    loop {
                        match rx.try_recv() {
                            Ok(msg) => {
                                if !handle_x11_msg(&conn, root, &mut grabs, msg) {
                                    return;
                                }
                            }
                            Err(mpsc::TryRecvError::Empty) => break,
                            Err(mpsc::TryRecvError::Disconnected) => {
                                ungrab_all(&conn, root, &mut grabs);
                                return;
                            }
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    ungrab_all(&conn, root, &mut grabs);
                    return;
                }
            }
        }
    }
}

pub(crate) use x11_quote_hotkey::QuoteHotkeyFallback;

pub(super) const fn is_native_drag_active() -> bool {
    false
}

pub(super) const fn take_native_drag_ended() -> bool {
    false
}

#[allow(clippy::unnecessary_wraps)]
pub(super) fn start_native_drag(
    _payload: super::DragPayload,
    _pointer_pos: eframe::egui::Pos2,
) -> Result<super::DragOutcome, super::DragError> {
    Ok(super::DragOutcome::Unsupported)
}

const LINUX_AUTOSTART_FILENAME: &str = "cipherclipboard.desktop";

fn linux_autostart_path() -> Option<std::path::PathBuf> {
    dirs::config_dir().map(|cfg| cfg.join("autostart").join(LINUX_AUTOSTART_FILENAME))
}

pub(super) fn autostart_status() -> super::AutostartStatus {
    match linux_autostart_path() {
        Some(path) if path.is_file() => super::AutostartStatus::Enabled,
        Some(_) | None => super::AutostartStatus::Disabled,
    }
}

pub(super) fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = linux_autostart_path()
        .ok_or_else(|| "Could not locate XDG config directory".to_string())?;
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|e| format!("Failed to locate CipherClipboard executable: {e}"))?;
        let exe_str = exe
            .to_str()
            .ok_or_else(|| "Executable path is not valid UTF-8".to_string())?;
        let desktop = super::format_linux_autostart_desktop(exe_str)?;
        super::write_file_atomically(&path, &desktop)
    } else {
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Failed to remove autostart desktop entry: {e}")),
        }
    }
}
