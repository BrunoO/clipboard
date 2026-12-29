//! Platform module: hotkey layout.

/// No-op Quote-key global hotkey fallback on non-Linux platforms.
#[cfg(not(target_os = "linux"))]
pub(crate) struct QuoteHotkeyFallback;

// This type mirrors the Linux fallback's instance API so callers stay platform-agnostic.
#[cfg(not(target_os = "linux"))]
#[allow(clippy::unused_self, clippy::needless_pass_by_ref_mut)]
impl QuoteHotkeyFallback {
    #[must_use]
    pub(crate) fn new(
        _hotkey_tx: std::sync::mpsc::SyncSender<()>,
        _paste_next_tx: crossbeam_channel::Sender<()>,
        _quick_transform_tx: std::sync::mpsc::SyncSender<()>,
        _ctx: eframe::egui::Context,
    ) -> Self {
        Self
    }

    #[must_use]
    pub(crate) const fn try_register(
        &self,
        _hk: global_hotkey::hotkey::HotKey,
        _action: crate::hotkey::HotkeyAction,
    ) -> bool {
        false
    }

    pub(crate) const fn clear(&self) {}

    pub(crate) const fn shutdown(&mut self) {}
}

/// Result of resolving a punctuation character (e.g. `'\\'`, `'['`, `';'`) to a
/// `global_hotkey::hotkey::Code` on the active OS keyboard layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub(crate) enum PunctuationKeyResolution {
    /// Resolved to a layout-specific key code (e.g. `Code::IntlBackslash` for `\` on ISO QWERTY).
    Resolved(global_hotkey::hotkey::Code),
    /// The character requires `AltGr` (`Ctrl+Alt`) on the active layout (e.g. `\` on French AZERTY),
    /// so it cannot be bound as a standalone global hotkey key.
    RequiresAltGr,
    /// The key maps to a Windows virtual key (such as `VK_OEM_8`, e.g. `!` on French AZERTY)
    /// that `global-hotkey` cannot register on Windows.
    UnsupportedKey,
    /// No layout override available or needed; use the default US-QWERTY mapping.
    Default,
}

/// Decodes the packed `i16` returned by Win32 `VkKeyScanExW` into a layout-aware
/// `global_hotkey::hotkey::Code` (or `RequiresAltGr` when both Ctrl and Alt are needed).
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn decode_windows_vk_key_scan(packed: i16) -> PunctuationKeyResolution {
    if packed == -1 {
        return PunctuationKeyResolution::Default;
    }
    let raw = u16::from_ne_bytes(packed.to_ne_bytes());
    let vk = raw & 0x00FF;
    let shift_state = (raw >> 8) & 0x00FF;
    // Bit 1 = Ctrl (0x02), Bit 2 = Alt (0x04); both set indicates AltGr.
    if (shift_state & 0x06) == 0x06 {
        return PunctuationKeyResolution::RequiresAltGr;
    }
    let code = match vk {
        0x30 => global_hotkey::hotkey::Code::Digit0,
        0x31 => global_hotkey::hotkey::Code::Digit1,
        0x32 => global_hotkey::hotkey::Code::Digit2,
        0x33 => global_hotkey::hotkey::Code::Digit3,
        0x34 => global_hotkey::hotkey::Code::Digit4,
        0x35 => global_hotkey::hotkey::Code::Digit5,
        0x36 => global_hotkey::hotkey::Code::Digit6,
        0x37 => global_hotkey::hotkey::Code::Digit7,
        0x38 => global_hotkey::hotkey::Code::Digit8,
        0x39 => global_hotkey::hotkey::Code::Digit9,
        0xBA => global_hotkey::hotkey::Code::Semicolon, // VK_OEM_1
        0xBB => global_hotkey::hotkey::Code::Equal,     // VK_OEM_PLUS
        0xBC => global_hotkey::hotkey::Code::Comma,     // VK_OEM_COMMA
        0xBD => global_hotkey::hotkey::Code::Minus,     // VK_OEM_MINUS
        0xBE => global_hotkey::hotkey::Code::Period,    // VK_OEM_PERIOD
        0xBF => global_hotkey::hotkey::Code::Slash,     // VK_OEM_2
        0xC0 => global_hotkey::hotkey::Code::Backquote, // VK_OEM_3
        0xDB => global_hotkey::hotkey::Code::BracketLeft, // VK_OEM_4
        0xDC => global_hotkey::hotkey::Code::Backslash, // VK_OEM_5
        0xDD => global_hotkey::hotkey::Code::BracketRight, // VK_OEM_6
        0xDE => global_hotkey::hotkey::Code::Quote,     // VK_OEM_7
        0xDF => return PunctuationKeyResolution::UnsupportedKey, // VK_OEM_8 (not supported by global-hotkey)
        0xE2 => global_hotkey::hotkey::Code::IntlBackslash,      // VK_OEM_102
        _ => return PunctuationKeyResolution::Default,
    };
    PunctuationKeyResolution::Resolved(code)
}

/// Resolves a punctuation character against the active Windows keyboard layout so
/// `RegisterHotKey` binds the physical key that actually produces `ch` on non-US/ISO layouts.
#[must_use]
pub(crate) fn resolve_punctuation_key(ch: char) -> PunctuationKeyResolution {
    #[cfg(target_os = "windows")]
    {
        super::windows::resolve_punctuation_key(ch)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = ch;
        PunctuationKeyResolution::Default
    }
}

/// Maps an OEM/punctuation `Code` to its Windows `VK_*` and US-QWERTY default unshifted char.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) const fn code_to_windows_oem_vk(
    code: global_hotkey::hotkey::Code,
) -> Option<(u32, char)> {
    use global_hotkey::hotkey::Code;
    match code {
        Code::Semicolon => Some((0xBA, ';')),      // VK_OEM_1
        Code::Equal => Some((0xBB, '=')),          // VK_OEM_PLUS
        Code::Comma => Some((0xBC, ',')),          // VK_OEM_COMMA
        Code::Minus => Some((0xBD, '-')),          // VK_OEM_MINUS
        Code::Period => Some((0xBE, '.')),         // VK_OEM_PERIOD
        Code::Slash => Some((0xBF, '/')),          // VK_OEM_2
        Code::Backquote => Some((0xC0, '`')),      // VK_OEM_3
        Code::BracketLeft => Some((0xDB, '[')),    // VK_OEM_4
        Code::Backslash => Some((0xDC, '\\')),     // VK_OEM_5
        Code::BracketRight => Some((0xDD, ']')),   // VK_OEM_6
        Code::Quote => Some((0xDE, '\'')),         // VK_OEM_7
        Code::IntlBackslash => Some((0xE2, '\\')), // VK_OEM_102
        _ => None,
    }
}

/// Decodes the `u32` returned by Win32 `MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, hkl)` into
/// a displayable keycap label when it differs from the US-QWERTY default character.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn decode_windows_vk_to_char(raw: u32, us_default: char) -> Option<String> {
    // High bit (0x8000_0000) flags a dead key; the lower bits hold the base UTF-16 code unit.
    let code_point = raw & 0x7FFF_FFFF;
    if code_point == 0 {
        return None;
    }
    let ch = char::from_u32(code_point)?;
    if ch.is_control() || ch.is_whitespace() {
        return None;
    }
    if ch == us_default {
        return None;
    }
    if ch == '+' {
        // '+' is the hotkey delimiter; use the canonical token name so it round-trips safely.
        return Some("Plus".to_string());
    }
    Some(ch.to_string())
}

/// Returns the actual printed keycap character for an OEM/punctuation `Code` on the active
/// Windows keyboard layout when it differs from US-QWERTY (e.g. `*`, `ù`, `$`, `²`), so
/// hotkey badges match the user's physical keyboard instead of hardcoded guesses.
#[must_use]
pub(crate) fn layout_keycap_label(code: global_hotkey::hotkey::Code) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        super::windows::layout_keycap_label(code)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = code;
        None
    }
}

/// Resolves a Windows hardware scan code (from `egui::Event::Key::physical_key`) to its
/// actual unshifted printed keycap character when it differs from `us_default`.
///
/// Used during hotkey recording when `egui` falls back to `physical_key` for keys without
/// a dedicated `egui::Key` variant (e.g. `*` on French AZERTY, which arrives as `Key::Backslash`).
#[must_use]
pub(crate) fn layout_scancode_keycap_label(scancode: u32, us_default: char) -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        super::windows::layout_scancode_keycap_label(scancode, us_default)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (scancode, us_default);
        None
    }
}

pub(crate) fn quote_key_label() -> Option<&'static str> {
    #[cfg(target_os = "linux")]
    {
        if super::backend::quote_key_is_ugrave() {
            return Some("ù");
        }
    }
    if quote_key_is_ugrave() {
        Some("ù")
    } else {
        None
    }
}

/// Returns `true` on Windows when the current keyboard layout produces `ù` for the
/// physical key in the US `Quote` position (French/Belgian AZERTY layouts).
#[must_use]
pub(crate) fn quote_key_is_ugrave() -> bool {
    #[cfg(target_os = "windows")]
    {
        super::windows::quote_key_is_ugrave()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}
