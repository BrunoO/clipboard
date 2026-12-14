//! Keyboard navigation, shortcut consumption, and hotkey-editor key formatting.

use eframe::egui;

#[derive(Clone, Copy)]
pub(super) enum NavStep {
    Clamp,
    Wrap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HistoryNavAction {
    CopyShortcutSlot(usize),
    CopySelected,
    CopyRawSelected,
    DeleteSelected,
    ToggleSecretSelected,
    EditAnnotationSelected,
    SetPasteNextMarkerSelected,
    OpenInWorkbench,
    NewSecret,
}

#[derive(Default, Clone, Copy)]
pub(super) struct HistoryNavInput {
    pub(super) down: Option<NavStep>,
    pub(super) up: Option<NavStep>,
    pub(super) action: Option<HistoryNavAction>,
}

/// Consumes a `Cmd/Ctrl+1..9` quick-copy shortcut by logical or physical key.
///
/// Allows `Shift` to be held so non-US layouts where top-row digits require `Shift`
/// (such as French AZERTY `Shift+&`..`Shift+ç`) work naturally whether the user presses
/// `Ctrl+&` or `Ctrl+Shift+&`, while rejecting `Alt`/`AltGr` so typing `#`, `{`, `[`, `|`
/// in the search bar is never intercepted.
fn consume_shortcut_slot_key(i: &mut egui::InputState, key: egui::Key) -> bool {
    let mut count = 0usize;
    i.events.retain(|event| {
        let is_match = matches!(
            event,
            egui::Event::Key {
                key: ev_key,
                physical_key,
                modifiers: ev_mods,
                pressed: true,
                ..
            } if (*ev_key == key || *physical_key == Some(key))
                && ev_mods.command
                && !ev_mods.alt
        );
        count += usize::from(is_match);
        !is_match
    });
    count > 0
}

fn consume_any_key(
    input: &mut egui::InputState,
    bindings: &[(egui::Modifiers, egui::Key)],
) -> bool {
    bindings
        .iter()
        .any(|&(modifiers, key)| input.consume_key(modifiers, key))
}

pub(super) fn read_history_nav_input(ctx: &egui::Context) -> HistoryNavInput {
    const NUM_KEYS: [egui::Key; 9] = [
        egui::Key::Num1,
        egui::Key::Num2,
        egui::Key::Num3,
        egui::Key::Num4,
        egui::Key::Num5,
        egui::Key::Num6,
        egui::Key::Num7,
        egui::Key::Num8,
        egui::Key::Num9,
    ];
    const DOWN_KEYS: [(egui::Modifiers, egui::Key); 3] = [
        (egui::Modifiers::NONE, egui::Key::ArrowDown),
        (egui::Modifiers::CTRL, egui::Key::N),
        (egui::Modifiers::CTRL, egui::Key::J),
    ];
    const UP_KEYS: [(egui::Modifiers, egui::Key); 3] = [
        (egui::Modifiers::NONE, egui::Key::ArrowUp),
        (egui::Modifiers::CTRL, egui::Key::P),
        (egui::Modifiers::CTRL, egui::Key::K),
    ];
    const DELETE_KEYS: [(egui::Modifiers, egui::Key); 4] = [
        (egui::Modifiers::NONE, egui::Key::Delete),
        (egui::Modifiers::COMMAND, egui::Key::Backspace),
        (egui::Modifiers::CTRL, egui::Key::Backspace),
        (egui::Modifiers::CTRL, egui::Key::D),
    ];
    const EDIT_KEYS: [(egui::Modifiers, egui::Key); 2] = [
        (egui::Modifiers::NONE, egui::Key::F2),
        (egui::Modifiers::COMMAND, egui::Key::E),
    ];

    let mut nav = HistoryNavInput::default();
    ctx.input_mut(|i| {
        if let Some(idx) = NUM_KEYS
            .iter()
            .position(|&k| consume_shortcut_slot_key(i, k))
        {
            nav.action = Some(HistoryNavAction::CopyShortcutSlot(idx));
            return;
        }

        if consume_any_key(i, &DOWN_KEYS) {
            nav.down = Some(NavStep::Clamp);
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
            nav.down = Some(NavStep::Wrap);
        }

        if consume_any_key(i, &UP_KEYS) {
            nav.up = Some(NavStep::Clamp);
        } else if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
            nav.up = Some(NavStep::Wrap);
        }

        let new_secret_pressed = crate::platform::consume_new_secret_shortcut(i);

        nav.action = if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Enter) {
            Some(HistoryNavAction::CopyRawSelected)
        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
            Some(HistoryNavAction::CopySelected)
        } else if consume_any_key(i, &DELETE_KEYS) {
            Some(HistoryNavAction::DeleteSelected)
        } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::L) {
            Some(HistoryNavAction::ToggleSecretSelected)
        } else if consume_any_key(i, &EDIT_KEYS) {
            Some(HistoryNavAction::EditAnnotationSelected)
        } else if i.consume_key(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::M,
        ) {
            Some(HistoryNavAction::SetPasteNextMarkerSelected)
        } else if i.consume_key(egui::Modifiers::COMMAND, egui::Key::T) {
            Some(HistoryNavAction::OpenInWorkbench)
        } else if new_secret_pressed {
            Some(HistoryNavAction::NewSecret)
        } else {
            None
        };
    });
    nav
}

pub(crate) fn active_modifier_labels(modifiers: egui::Modifiers) -> Vec<&'static str> {
    // Note: in egui, `modifiers.command` aliases `ctrl` on Linux/Windows,
    // so only treat `mac_cmd` / `command` as Cmd on macOS.
    let mut parts = Vec::with_capacity(4);
    if modifiers.ctrl {
        parts.push("Ctrl");
    }
    if modifiers.alt {
        parts.push("Alt");
    }
    if modifiers.shift {
        parts.push("Shift");
    }
    if crate::platform::has_recorded_command_modifier(modifiers) {
        parts.push("Cmd");
    }
    parts
}

const fn oem_key_windows_scancode(key: egui::Key) -> Option<(u32, char)> {
    match key {
        egui::Key::Minus => Some((0x000C, '-')),
        egui::Key::Equals => Some((0x000D, '=')),
        egui::Key::OpenBracket => Some((0x001A, '[')),
        egui::Key::CloseBracket => Some((0x001B, ']')),
        egui::Key::Semicolon => Some((0x0027, ';')),
        egui::Key::Quote => Some((0x0028, '\'')),
        egui::Key::Backtick => Some((0x0029, '`')),
        egui::Key::Backslash => Some((0x002B, '\\')),
        egui::Key::Comma => Some((0x0033, ',')),
        egui::Key::Period => Some((0x0034, '.')),
        egui::Key::Slash => Some((0x0035, '/')),
        _ => None,
    }
}

pub(super) fn format_recorded_hotkey(
    modifiers: egui::Modifiers,
    key: egui::Key,
    physical_key: Option<egui::Key>,
) -> Option<String> {
    // On Windows, when `egui` has no variant for a non-US keycap (e.g. `*` or `$` on French
    // AZERTY), `egui-winit` falls back to `physical_key` (`Key::Backslash` / `Key::CloseBracket`).
    // Query the hardware scan code's actual keycap on the active layout so `*` records as `*`
    // instead of `Backslash`.
    let dynamic_keycap = if physical_key == Some(key) {
        oem_key_windows_scancode(key).and_then(|(sc, us_default)| {
            crate::platform::layout_scancode_keycap_label(sc, us_default)
        })
    } else {
        None
    };

    let mut parts = active_modifier_labels(modifiers);
    if let Some(ref keycap) = dynamic_keycap {
        parts.push(keycap.as_str());
    } else {
        let key_name = egui_key_to_hotkey_name(key)?;
        parts.push(key_name);
    }
    Some(parts.join("+"))
}

#[allow(
    clippy::too_many_lines,
    reason = "exhaustive egui::Key mapping is kept in one place for hotkey editor auditability"
)]
fn egui_key_to_hotkey_name(key: egui::Key) -> Option<&'static str> {
    let name = match key {
        egui::Key::Space => "Space",
        egui::Key::Enter => "Enter",
        egui::Key::Tab => "Tab",
        egui::Key::Escape => "Esc",
        egui::Key::Backspace => "Backspace",
        egui::Key::Delete => "Delete",
        egui::Key::Home => "Home",
        egui::Key::End => "End",
        egui::Key::PageUp => "PageUp",
        egui::Key::PageDown => "PageDown",
        egui::Key::ArrowUp => "Up",
        egui::Key::ArrowDown => "Down",
        egui::Key::ArrowLeft => "Left",
        egui::Key::ArrowRight => "Right",
        egui::Key::Insert => "Insert",
        egui::Key::F1 => "F1",
        egui::Key::F2 => "F2",
        egui::Key::F3 => "F3",
        egui::Key::F4 => "F4",
        egui::Key::F5 => "F5",
        egui::Key::F6 => "F6",
        egui::Key::F7 => "F7",
        egui::Key::F8 => "F8",
        egui::Key::F9 => "F9",
        egui::Key::F10 => "F10",
        egui::Key::F11 => "F11",
        egui::Key::F12 => "F12",
        egui::Key::F13 => "F13",
        egui::Key::F14 => "F14",
        egui::Key::F15 => "F15",
        egui::Key::F16 => "F16",
        egui::Key::F17 => "F17",
        egui::Key::F18 => "F18",
        egui::Key::F19 => "F19",
        egui::Key::F20 => "F20",
        egui::Key::F21 => "F21",
        egui::Key::F22 => "F22",
        egui::Key::F23 => "F23",
        egui::Key::F24 => "F24",
        egui::Key::A => "A",
        egui::Key::B => "B",
        egui::Key::C => "C",
        egui::Key::D => "D",
        egui::Key::E => "E",
        egui::Key::F => "F",
        egui::Key::G => "G",
        egui::Key::H => "H",
        egui::Key::I => "I",
        egui::Key::J => "J",
        egui::Key::K => "K",
        egui::Key::L => "L",
        egui::Key::M => "M",
        egui::Key::N => "N",
        egui::Key::O => "O",
        egui::Key::P => "P",
        egui::Key::Q => "Q",
        egui::Key::R => "R",
        egui::Key::S => "S",
        egui::Key::T => "T",
        egui::Key::U => "U",
        egui::Key::V => "V",
        egui::Key::W => "W",
        egui::Key::X => "X",
        egui::Key::Y => "Y",
        egui::Key::Z => "Z",
        egui::Key::Num0 => "0",
        egui::Key::Num1 => "1",
        egui::Key::Num2 => "2",
        egui::Key::Num3 => "3",
        egui::Key::Num4 => "4",
        egui::Key::Num5 => "5",
        egui::Key::Num6 => "6",
        egui::Key::Num7 => "7",
        egui::Key::Num8 => "8",
        egui::Key::Num9 => "9",
        egui::Key::Quote => {
            if crate::platform::quote_key_is_ugrave() {
                "ù"
            } else {
                "Quote"
            }
        }
        egui::Key::Comma => "Comma",
        egui::Key::Minus => "Minus",
        egui::Key::Equals => "Equal",
        egui::Key::Plus => "Plus",
        egui::Key::Period => "Period",
        egui::Key::Slash => "Slash",
        egui::Key::Questionmark => "Questionmark",
        egui::Key::Exclamationmark => "!",
        egui::Key::Semicolon => "Semicolon",
        egui::Key::Colon => "Colon",
        egui::Key::Backslash => "Backslash",
        egui::Key::Pipe => "Pipe",
        egui::Key::OpenBracket => "BracketLeft",
        egui::Key::CloseBracket => "BracketRight",
        egui::Key::OpenCurlyBracket => "{",
        egui::Key::CloseCurlyBracket => "}",
        egui::Key::Backtick => "Grave",
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::{read_history_nav_input, HistoryNavAction};
    use eframe::egui;

    #[test]
    fn test_read_history_nav_input_consumes_cmd_l_for_toggle_secret() {
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::L,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
        });
        let nav = read_history_nav_input(&ctx);
        assert_eq!(nav.action, Some(HistoryNavAction::ToggleSecretSelected));
    }

    #[test]
    fn test_read_history_nav_input_consumes_shift_enter_for_copy_raw() {
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::SHIFT,
            });
        });
        let nav = read_history_nav_input(&ctx);
        assert_eq!(nav.action, Some(HistoryNavAction::CopyRawSelected));
    }

    #[test]
    fn test_read_history_nav_input_azerty_digit_shortcuts_and_altgr_guard() {
        // AZERTY shifted digit: Ctrl+Shift+1 -> CopyShortcutSlot(0)
        let ctx = egui::Context::default();
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Num1,
                physical_key: Some(egui::Key::Num1),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            });
        });
        assert_eq!(
            read_history_nav_input(&ctx).action,
            Some(HistoryNavAction::CopyShortcutSlot(0))
        );

        // AZERTY unshifted physical Digit6 (`-` key): Ctrl+- -> CopyShortcutSlot(5)
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Minus,
                physical_key: Some(egui::Key::Num6),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            });
        });
        assert_eq!(
            read_history_nav_input(&ctx).action,
            Some(HistoryNavAction::CopyShortcutSlot(5))
        );

        // AZERTY AltGr+3 (`#` key, Ctrl+Alt+Digit3) must NOT be intercepted as slot 2.
        ctx.input_mut(|i| {
            i.events.push(egui::Event::Key {
                key: egui::Key::Num3,
                physical_key: Some(egui::Key::Num3),
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::ALT,
            });
        });
        assert_eq!(read_history_nav_input(&ctx).action, None);
    }
}
