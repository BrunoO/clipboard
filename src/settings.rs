use crate::db::Database;
use crate::password::PasswordConfig;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use serde::{Deserialize, Serialize};

/// Default platform global shortcut for toggling the clipboard window.
#[must_use]
pub(crate) fn default_toggle_hotkey() -> String {
    crate::platform::platform_select("Cmd+Shift+V", "Ctrl+Shift+V", "Ctrl+Shift+V").to_string()
}

/// Default preferred text transform for the Quick Transform hotkey.
pub(crate) const DEFAULT_QUICK_TRANSFORM_TEXT: &str = "builtin:prepare_code_for_ai";

/// Default Quick Transform hotkey (disabled by default to avoid colliding with OS/IDE shortcuts).
#[must_use]
pub(crate) const fn default_quick_transform_hotkey() -> String {
    String::new()
}

fn default_quick_transform_text() -> String {
    DEFAULT_QUICK_TRANSFORM_TEXT.to_string()
}

/// Default platform global shortcut for Paste Next (Paste Stack).
#[must_use]
pub(crate) fn default_paste_next_hotkey() -> String {
    crate::platform::platform_select("Cmd+Option+V", "Ctrl+Alt+V", "Ctrl+Alt+V").to_string()
}

/// Validation errors when recording or saving a global hotkey binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HotkeyValidationError {
    MissingModifier,
    ReservedOsPaste,
    ConflictsWithOtherAction,
}

impl HotkeyValidationError {
    #[must_use]
    pub(crate) fn message(self) -> String {
        let hk = &crate::i18n::current().hotkeys;
        match self {
            Self::MissingModifier => hk.validation_missing_modifier.clone(),
            Self::ReservedOsPaste => hk.validation_reserved_paste.clone(),
            Self::ConflictsWithOtherAction => hk.validation_conflicts.clone(),
        }
    }
}

/// User's preferred UI display language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum AppLanguage {
    #[default]
    System,
    En,
    Fr,
}

impl AppLanguage {
    pub(crate) const ALL: [Self; 3] = [Self::System, Self::En, Self::Fr];

    /// Native display label for the Language dropdown (self-named so users can
    /// always recognize their language even if the UI is in another language).
    #[must_use]
    pub(crate) const fn display_name(self, system_label: &'static str) -> &'static str {
        match self {
            Self::System => system_label,
            Self::En => "English",
            Self::Fr => "Français",
        }
    }

    /// Resolves this preference to a concrete [`crate::i18n::ResolvedLocale`].
    #[must_use]
    pub(crate) fn resolve(self) -> crate::i18n::ResolvedLocale {
        match self {
            Self::System => crate::i18n::detect_system_locale(),
            Self::En => crate::i18n::ResolvedLocale::En,
            Self::Fr => crate::i18n::ResolvedLocale::Fr,
        }
    }
}

/// User's preferred color theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum AppThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl AppThemeMode {
    /// Human-readable label for settings UI.
    #[must_use]
    pub(crate) fn display_name(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::System => &app.theme_system,
            Self::Dark => &app.theme_dark,
            Self::Light => &app.theme_light,
        }
    }

    /// Resolves this preference to a concrete boolean (true = dark, false = light).
    #[must_use]
    pub(crate) fn resolve(self, ctx: &eframe::egui::Context) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => ctx
                .system_theme()
                .is_none_or(|t| t == eframe::egui::Theme::Dark),
        }
    }
}

/// Controls whether invisible and special characters are visually revealed on non-image cards.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum InvisibleCharsMode {
    /// Normal rendering (no whitespace or invisible-character markers).
    #[default]
    Off,
    /// Reveal tabs, line endings, trailing spaces, and invisible/control characters (no dots on normal spaces).
    SpecialOnly,
    /// Reveal all whitespace (including normal spaces as `·`) plus all invisible/control characters.
    AllWhitespace,
}

impl InvisibleCharsMode {
    /// Human-readable label for settings UI.
    #[must_use]
    pub(crate) fn display_name(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::Off => &app.invisibles_off,
            Self::SpecialOnly => &app.invisibles_special,
            Self::AllWhitespace => &app.invisibles_all,
        }
    }

    /// Short description of what this mode reveals.
    #[must_use]
    pub(crate) fn description(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::Off => &app.invisibles_off_desc,
            Self::SpecialOnly => &app.invisibles_special_desc,
            Self::AllWhitespace => &app.invisibles_all_desc,
        }
    }

    /// Returns true when any invisible-character reveal mode is active.
    #[must_use]
    pub(crate) const fn is_enabled(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Cycles through `Off -> SpecialOnly -> AllWhitespace -> Off`.
    #[must_use]
    pub(crate) const fn next(self) -> Self {
        match self {
            Self::Off => Self::SpecialOnly,
            Self::SpecialOnly => Self::AllWhitespace,
            Self::AllWhitespace => Self::Off,
        }
    }
}

/// Error returned when parsing a hotkey string fails or when the key cannot be bound
/// on the active OS keyboard layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum HotkeyParseError {
    InvalidFormat,
    RequiresAltGr(char),
    UnsupportedKey(char),
}

impl HotkeyParseError {
    #[must_use]
    pub(crate) fn message(&self) -> String {
        let hk = &crate::i18n::current().hotkeys;
        match self {
            Self::InvalidFormat => hk.parse_invalid_format.clone(),
            Self::RequiresAltGr(ch) => crate::i18n::fmt1(&hk.parse_requires_altgr, ch),
            Self::UnsupportedKey(ch) => crate::i18n::fmt1(&hk.parse_unsupported_key, ch),
        }
    }
}

fn resolve_punctuation_code(
    ch: char,
    canonical_name: &'static str,
    fallback: Code,
    resolver: &impl Fn(char) -> crate::platform::PunctuationKeyResolution,
) -> Result<(Code, Option<&'static str>), HotkeyParseError> {
    match resolver(ch) {
        crate::platform::PunctuationKeyResolution::Resolved(code) => {
            Ok((code, Some(canonical_name)))
        }
        crate::platform::PunctuationKeyResolution::RequiresAltGr => {
            Err(HotkeyParseError::RequiresAltGr(ch))
        }
        crate::platform::PunctuationKeyResolution::UnsupportedKey => {
            Err(HotkeyParseError::UnsupportedKey(ch))
        }
        crate::platform::PunctuationKeyResolution::Default => Ok((fallback, None)),
    }
}

/// Parsed representation of a custom hotkey string (e.g., "Ctrl+Shift+X").
#[derive(Debug, Clone)]
pub(crate) struct ParsedHotkey {
    modifiers: Modifiers,
    key: Code,
    /// Preserves the logical key name when Windows layout resolution maps a punctuation
    /// key to a different physical `Code` (e.g., `Backslash` -> `Code::IntlBackslash` on
    /// ISO QWERTY, or `Semicolon` -> `Code::Period` on French AZERTY).
    display_key: Option<&'static str>,
}

impl PartialEq for ParsedHotkey {
    fn eq(&self, other: &Self) -> bool {
        self.modifiers == other.modifiers && self.key == other.key
    }
}

impl Eq for ParsedHotkey {}

impl ParsedHotkey {
    /// Parses a string like "Ctrl+Shift+V" into modifiers and key code.
    pub(crate) fn parse(s: &str) -> Option<Self> {
        Self::parse_detailed(s).ok()
    }

    /// Parses a hotkey string, returning a structured error when the format is invalid
    /// or when a punctuation key requires `AltGr` on the active Windows keyboard layout.
    pub(crate) fn parse_detailed(s: &str) -> Result<Self, HotkeyParseError> {
        Self::parse_with_resolver(
            s,
            crate::platform::quote_key_is_ugrave(),
            &crate::platform::resolve_punctuation_key,
        )
    }

    #[allow(
        clippy::too_many_lines,
        clippy::match_same_arms,
        reason = "exhaustive keyboard code mapping table"
    )]
    fn parse_with_resolver(
        s: &str,
        azerty: bool,
        resolver: &impl Fn(char) -> crate::platform::PunctuationKeyResolution,
    ) -> Result<Self, HotkeyParseError> {
        let parts: Vec<&str> = s.split('+').collect();
        if parts.is_empty() {
            return Err(HotkeyParseError::InvalidFormat);
        }
        let key_str = parts
            .last()
            .copied()
            .ok_or(HotkeyParseError::InvalidFormat)?
            .trim();
        let mod_strs = &parts[..parts.len() - 1];

        let mut modifiers = Modifiers::empty();
        for m in mod_strs {
            let m = m.trim().to_lowercase();
            match m.as_str() {
                "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
                "alt" | "option" => modifiers |= Modifiers::ALT,
                "shift" => modifiers |= Modifiers::SHIFT,
                "cmd" | "meta" | "super" | "win" => modifiers |= Modifiers::META,
                _ => return Err(HotkeyParseError::InvalidFormat),
            }
        }

        let mut display_key: Option<&'static str> = None;
        let key = match key_str.to_lowercase().as_str() {
            "space" => Code::Space,
            "enter" | "return" => Code::Enter,
            "tab" => Code::Tab,
            "esc" | "escape" => Code::Escape,
            "backspace" => Code::Backspace,
            "delete" => Code::Delete,
            "home" => Code::Home,
            "end" => Code::End,
            "pageup" => Code::PageUp,
            "pagedown" => Code::PageDown,
            "up" => Code::ArrowUp,
            "down" => Code::ArrowDown,
            "left" => Code::ArrowLeft,
            "right" => Code::ArrowRight,
            "insert" => Code::Insert,
            "f1" => Code::F1,
            "f2" => Code::F2,
            "f3" => Code::F3,
            "f4" => Code::F4,
            "f5" => Code::F5,
            "f6" => Code::F6,
            "f7" => Code::F7,
            "f8" => Code::F8,
            "f9" => Code::F9,
            "f10" => Code::F10,
            "f11" => Code::F11,
            "f12" => Code::F12,
            "f13" => Code::F13,
            "f14" => Code::F14,
            "f15" => Code::F15,
            "f16" => Code::F16,
            "f17" => Code::F17,
            "f18" => Code::F18,
            "f19" => Code::F19,
            "f20" => Code::F20,
            "f21" => Code::F21,
            "f22" => Code::F22,
            "f23" => Code::F23,
            "f24" => Code::F24,
            "ù" if azerty => Code::Backquote,
            "ù" => Code::Quote,
            "²" => Code::Quote,
            "quote" | "'" if azerty => Code::Backquote,
            "quote" | "'" => Code::Quote,
            "comma" | "," => {
                let (code, label) = resolve_punctuation_code(',', "Comma", Code::Comma, resolver)?;
                display_key = label;
                code
            }
            "minus" | "-" => {
                let (code, label) = resolve_punctuation_code('-', "Minus", Code::Minus, resolver)?;
                display_key = label;
                code
            }
            "equal" | "equals" | "=" => {
                let (code, label) = resolve_punctuation_code('=', "Equal", Code::Equal, resolver)?;
                display_key = label;
                code
            }
            "plus" | "+" => {
                let (code, label) = resolve_punctuation_code('+', "Plus", Code::Equal, resolver)?;
                display_key = label;
                code
            }
            "period" | "." => {
                let (code, label) =
                    resolve_punctuation_code('.', "Period", Code::Period, resolver)?;
                display_key = label;
                code
            }
            "slash" | "/" => {
                let (code, label) = resolve_punctuation_code('/', "Slash", Code::Slash, resolver)?;
                display_key = label;
                code
            }
            "questionmark" | "?" => {
                let (code, label) =
                    resolve_punctuation_code('?', "Questionmark", Code::Slash, resolver)?;
                display_key = label;
                code
            }
            "semicolon" | ";" => {
                let (code, label) =
                    resolve_punctuation_code(';', "Semicolon", Code::Semicolon, resolver)?;
                display_key = label;
                code
            }
            "colon" | ":" => {
                let (code, label) =
                    resolve_punctuation_code(':', "Colon", Code::Semicolon, resolver)?;
                display_key = label;
                code
            }
            "backslash" | "\\" => {
                let (code, label) =
                    resolve_punctuation_code('\\', "Backslash", Code::Backslash, resolver)?;
                display_key = label;
                code
            }
            "pipe" | "|" => {
                let (code, label) =
                    resolve_punctuation_code('|', "Pipe", Code::Backslash, resolver)?;
                display_key = label;
                code
            }
            "intlbackslash" => Code::IntlBackslash,
            "bracketleft" | "openbracket" | "[" => {
                let (code, label) =
                    resolve_punctuation_code('[', "BracketLeft", Code::BracketLeft, resolver)?;
                display_key = label;
                code
            }
            "bracketright" | "closebracket" | "]" => {
                let (code, label) =
                    resolve_punctuation_code(']', "BracketRight", Code::BracketRight, resolver)?;
                display_key = label;
                code
            }
            "grave" | "backtick" | "`" => {
                let (code, label) =
                    resolve_punctuation_code('`', "Grave", Code::Backquote, resolver)?;
                display_key = label;
                code
            }
            "capslock" => Code::CapsLock,
            "scrolllock" => Code::ScrollLock,
            "numlock" => Code::NumLock,
            "printscreen" => Code::PrintScreen,
            "pause" => Code::Pause,
            s if s.chars().count() == 1 => {
                // Single character keys (ASCII letters, digits, or layout-specific keycaps like `*`, `$`, `µ`)
                let ch = s.chars().next().ok_or(HotkeyParseError::InvalidFormat)?;
                if ch.is_ascii_alphabetic() {
                    match ch.to_ascii_uppercase() {
                        'A' => Code::KeyA,
                        'B' => Code::KeyB,
                        'C' => Code::KeyC,
                        'D' => Code::KeyD,
                        'E' => Code::KeyE,
                        'F' => Code::KeyF,
                        'G' => Code::KeyG,
                        'H' => Code::KeyH,
                        'I' => Code::KeyI,
                        'J' => Code::KeyJ,
                        'K' => Code::KeyK,
                        'L' => Code::KeyL,
                        'M' => Code::KeyM,
                        'N' => Code::KeyN,
                        'O' => Code::KeyO,
                        'P' => Code::KeyP,
                        'Q' => Code::KeyQ,
                        'R' => Code::KeyR,
                        'S' => Code::KeyS,
                        'T' => Code::KeyT,
                        'U' => Code::KeyU,
                        'V' => Code::KeyV,
                        'W' => Code::KeyW,
                        'X' => Code::KeyX,
                        'Y' => Code::KeyY,
                        'Z' => Code::KeyZ,
                        _ => return Err(HotkeyParseError::InvalidFormat),
                    }
                } else if ch.is_ascii_digit() {
                    match ch {
                        '0' => Code::Digit0,
                        '1' => Code::Digit1,
                        '2' => Code::Digit2,
                        '3' => Code::Digit3,
                        '4' => Code::Digit4,
                        '5' => Code::Digit5,
                        '6' => Code::Digit6,
                        '7' => Code::Digit7,
                        '8' => Code::Digit8,
                        '9' => Code::Digit9,
                        _ => return Err(HotkeyParseError::InvalidFormat),
                    }
                } else {
                    match resolver(ch) {
                        crate::platform::PunctuationKeyResolution::Resolved(code) => code,
                        crate::platform::PunctuationKeyResolution::RequiresAltGr => {
                            return Err(HotkeyParseError::RequiresAltGr(ch));
                        }
                        crate::platform::PunctuationKeyResolution::UnsupportedKey => {
                            return Err(HotkeyParseError::UnsupportedKey(ch));
                        }
                        crate::platform::PunctuationKeyResolution::Default => {
                            return Err(HotkeyParseError::InvalidFormat);
                        }
                    }
                }
            }
            _ => return Err(HotkeyParseError::InvalidFormat),
        };

        Ok(Self {
            modifiers,
            key,
            display_key,
        })
    }

    /// Converts to a `HotKey` with a new unique ID.
    fn to_hotkey(&self) -> HotKey {
        HotKey::new(Some(self.modifiers), self.key)
    }

    /// Formats back to a display string like "Ctrl+Shift+V".
    #[allow(
        clippy::too_many_lines,
        reason = "exhaustive keyboard code display formatting table"
    )]
    pub(crate) fn format(&self) -> String {
        let mut parts = Vec::new();
        if self.modifiers.contains(Modifiers::CONTROL) {
            parts.push("Ctrl");
        }
        if self.modifiers.contains(Modifiers::ALT) {
            parts.push("Alt");
        }
        if self.modifiers.contains(Modifiers::SHIFT) {
            parts.push("Shift");
        }
        if self.modifiers.contains(Modifiers::META) {
            parts.push(crate::platform::META_MODIFIER_NAME);
        }
        let dynamic_keycap = if self.display_key.is_none() {
            crate::platform::layout_keycap_label(self.key)
        } else {
            None
        };
        if let Some(label) = self.display_key {
            parts.push(label);
        } else if let Some(ref keycap) = dynamic_keycap {
            parts.push(keycap.as_str());
        } else {
            parts.push(match self.key {
                Code::Space => "Space",
                Code::Enter => "Enter",
                Code::Tab => "Tab",
                Code::Escape => "Esc",
                Code::Backspace => "Backspace",
                Code::Delete => "Delete",
                Code::Home => "Home",
                Code::End => "End",
                Code::PageUp => "PageUp",
                Code::PageDown => "PageDown",
                Code::ArrowUp => "Up",
                Code::ArrowDown => "Down",
                Code::ArrowLeft => "Left",
                Code::ArrowRight => "Right",
                Code::Insert => "Insert",
                Code::F1 => "F1",
                Code::F2 => "F2",
                Code::F3 => "F3",
                Code::F4 => "F4",
                Code::F5 => "F5",
                Code::F6 => "F6",
                Code::F7 => "F7",
                Code::F8 => "F8",
                Code::F9 => "F9",
                Code::F10 => "F10",
                Code::F11 => "F11",
                Code::F12 => "F12",
                Code::F13 => "F13",
                Code::F14 => "F14",
                Code::F15 => "F15",
                Code::F16 => "F16",
                Code::F17 => "F17",
                Code::F18 => "F18",
                Code::F19 => "F19",
                Code::F20 => "F20",
                Code::F21 => "F21",
                Code::F22 => "F22",
                Code::F23 => "F23",
                Code::F24 => "F24",
                Code::Quote => crate::platform::quote_key_label().unwrap_or("Quote"),
                Code::Comma => "Comma",
                Code::Minus => "Minus",
                Code::Equal => "Equal",
                Code::Period => "Period",
                Code::Slash => "Slash",
                Code::Semicolon => "Semicolon",
                Code::Backslash => "Backslash",
                Code::IntlBackslash => "IntlBackslash",
                Code::BracketLeft => "BracketLeft",
                Code::BracketRight => "BracketRight",
                Code::Backquote => {
                    if crate::platform::quote_key_is_ugrave() {
                        "ù"
                    } else {
                        "Grave"
                    }
                }
                Code::CapsLock => "CapsLock",
                Code::ScrollLock => "ScrollLock",
                Code::NumLock => "NumLock",
                Code::PrintScreen => "PrintScreen",
                Code::Pause => "Pause",
                Code::KeyA => "A",
                Code::KeyB => "B",
                Code::KeyC => "C",
                Code::KeyD => "D",
                Code::KeyE => "E",
                Code::KeyF => "F",
                Code::KeyG => "G",
                Code::KeyH => "H",
                Code::KeyI => "I",
                Code::KeyJ => "J",
                Code::KeyK => "K",
                Code::KeyL => "L",
                Code::KeyM => "M",
                Code::KeyN => "N",
                Code::KeyO => "O",
                Code::KeyP => "P",
                Code::KeyQ => "Q",
                Code::KeyR => "R",
                Code::KeyS => "S",
                Code::KeyT => "T",
                Code::KeyU => "U",
                Code::KeyV => "V",
                Code::KeyW => "W",
                Code::KeyX => "X",
                Code::KeyY => "Y",
                Code::KeyZ => "Z",
                Code::Digit0 => "0",
                Code::Digit1 => "1",
                Code::Digit2 => "2",
                Code::Digit3 => "3",
                Code::Digit4 => "4",
                Code::Digit5 => "5",
                Code::Digit6 => "6",
                Code::Digit7 => "7",
                Code::Digit8 => "8",
                Code::Digit9 => "9",
                _ => "?",
            });
        }
        parts.join("+")
    }

    /// Returns the modifiers required by this hotkey.
    #[must_use]
    pub(crate) const fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    /// Returns `true` if this binding is the OS standard paste (`Cmd+V` on macOS, `Ctrl+V` elsewhere).
    #[must_use]
    pub(crate) fn is_os_paste(&self) -> bool {
        let primary = crate::platform::platform_select(
            Modifiers::META,
            Modifiers::CONTROL,
            Modifiers::CONTROL,
        );
        self.key == Code::KeyV && self.modifiers == primary
    }

    /// Validates this binding against hard rules (modifier required, not OS paste, no collision).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn validate_binding(
        &self,
        other_binding: Option<&Self>,
    ) -> Result<(), HotkeyValidationError> {
        self.validate_binding_against(&[other_binding])
    }

    /// Validates this binding against hard rules and any number of sibling hotkey bindings.
    pub(crate) fn validate_binding_against(
        &self,
        other_bindings: &[Option<&Self>],
    ) -> Result<(), HotkeyValidationError> {
        if self.modifiers.is_empty() {
            return Err(HotkeyValidationError::MissingModifier);
        }
        if self.is_os_paste() {
            return Err(HotkeyValidationError::ReservedOsPaste);
        }
        let self_id = self.to_hotkey().id();
        for other in other_bindings.iter().flatten() {
            if other.to_hotkey().id() == self_id {
                return Err(HotkeyValidationError::ConflictsWithOtherAction);
            }
        }
        Ok(())
    }

    /// Returns a soft warning if this global hotkey shadows an in-app or common OS shortcut.
    #[must_use]
    pub(crate) fn soft_conflict_warning(&self) -> Option<String> {
        let hk = &crate::i18n::current().hotkeys;
        let primary = crate::platform::platform_select(
            Modifiers::META,
            Modifiers::CONTROL,
            Modifiers::CONTROL,
        );
        let is_primary_only = self.modifiers == primary;
        let is_ctrl_only = self.modifiers == Modifiers::CONTROL;
        let is_primary_shift = self.modifiers == (primary | Modifiers::SHIFT);

        if is_primary_only
            && matches!(
                self.key,
                Code::KeyQ
                    | Code::KeyL
                    | Code::KeyE
                    | Code::KeyN
                    | Code::Digit1
                    | Code::Digit2
                    | Code::Digit3
                    | Code::Digit4
                    | Code::Digit5
                    | Code::Digit6
                    | Code::Digit7
                    | Code::Digit8
                    | Code::Digit9
            )
        {
            return Some(hk.warn_shadows_shortcut.clone());
        }
        if is_ctrl_only
            && matches!(
                self.key,
                Code::KeyN | Code::KeyP | Code::KeyJ | Code::KeyK | Code::KeyD
            )
        {
            return Some(hk.warn_shadows_navigation.clone());
        }
        if is_primary_shift && self.key == Code::KeyM {
            return Some(hk.warn_shadows_paste_next.clone());
        }
        if is_primary_only && self.key == Code::Space {
            return Some(hk.warn_spotlight.clone());
        }
        None
    }
}

/// Interface presentation mode for the main history window.
///
/// Compact density is folded into `Minimal` so users choose a single mode rather than
/// managing a separate density axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum UiMode {
    #[default]
    Full,
    Minimal,
}

impl UiMode {
    #[must_use]
    pub(crate) fn display_name(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::Full => &app.ui_mode_full,
            Self::Minimal => &app.ui_mode_minimal,
        }
    }
}

/// Preferred UI font family (`System`, bundled `Inter Medium`, or Windows `Tahoma`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum AppFontFamily {
    #[default]
    System,
    InterMedium,
    Tahoma,
}

impl AppFontFamily {
    #[must_use]
    pub(crate) fn display_name(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::System => &app.font_family_system,
            Self::InterMedium => &app.font_family_inter,
            Self::Tahoma => &app.font_family_tahoma,
        }
    }
}

/// Preferred UI font weight (`Auto` selects Semibold on standard-DPI Windows displays
/// to keep text crisp on 96-DPI/1440p monitors, and Regular elsewhere).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub(crate) enum FontWeight {
    #[default]
    Auto,
    Regular,
    Semibold,
}

impl FontWeight {
    #[must_use]
    pub(crate) fn display_name(self) -> &'static str {
        let app = &crate::i18n::current().settings_appearance;
        match self {
            Self::Auto => &app.font_weight_auto,
            Self::Regular => &app.font_weight_regular,
            Self::Semibold => &app.font_weight_semibold,
        }
    }

    #[must_use]
    pub(crate) fn resolve_prefer_semibold(self, native_pixels_per_point: f32) -> bool {
        match self {
            Self::Auto => crate::platform::should_auto_semibold(native_pixels_per_point),
            Self::Regular => false,
            Self::Semibold => true,
        }
    }
}

pub(crate) const MIN_UI_ZOOM_PERCENT: u16 = 90;
pub(crate) const MAX_UI_ZOOM_PERCENT: u16 = 150;
pub(crate) const DEFAULT_UI_ZOOM_PERCENT: u16 = 100;

const fn default_ui_zoom_percent() -> u16 {
    DEFAULT_UI_ZOOM_PERCENT
}

/// Persistent user configuration for the clipboard manager.
#[allow(
    clippy::struct_excessive_bools,
    reason = "persisted flat JSON schema for user preferences"
)]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AppSettings {
    #[serde(default = "default_toggle_hotkey")]
    pub(crate) toggle_hotkey: String, // e.g. "Cmd+Shift+V" / "Ctrl+Shift+V"; empty means disabled
    #[serde(default = "default_paste_next_hotkey")]
    pub(crate) paste_next_hotkey: String, // e.g. "Cmd+Option+V" / "Ctrl+Alt+V"; empty means disabled
    /// Global shortcut for Quick Transform (disabled by default; empty means disabled).
    #[serde(default = "default_quick_transform_hotkey")]
    pub(crate) quick_transform_hotkey: String,
    /// Preferred transform for text/code/URL entries (`"builtin:<id>"` or `"script:<filename>"`).
    #[serde(default = "default_quick_transform_text")]
    pub(crate) quick_transform_text: String,
    /// Optional preferred transform for image entries (`"script:<filename>"`; empty means none).
    #[serde(default)]
    pub(crate) quick_transform_image: String,
    #[serde(default)]
    pub(crate) theme: AppThemeMode,
    #[serde(default)]
    pub(crate) language: AppLanguage,
    #[serde(default)]
    pub(crate) ui_mode: UiMode,
    /// Preferred UI font family (`System`, `InterMedium`, or `Tahoma` on Windows).
    #[serde(default)]
    pub(crate) font_family: AppFontFamily,
    /// Preferred UI font weight (`Auto`, `Regular`, `Semibold`).
    #[serde(default)]
    pub(crate) font_weight: FontWeight,
    /// UI zoom percentage (`90`..=`150`, default `100`).
    #[serde(default = "default_ui_zoom_percent")]
    pub(crate) ui_zoom_percent: u16,
    /// Visually reveal special and invisible characters on non-image cards (display only).
    #[serde(default)]
    pub(crate) invisible_chars_mode: InvisibleCharsMode,
    pub(crate) hide_on_copy: bool,
    /// Maximum unpinned vault storage budget in MiB (`0` = Unlimited).
    #[serde(default = "default_max_db_size_mb")]
    pub(crate) max_db_size_mb: u64,
    #[serde(default = "default_hide_on_blur")]
    pub(crate) hide_on_blur: bool,
    /// One-time migration marker: older Linux builds defaulted `hide_on_blur` to `true`
    /// before a tray fallback existed, stranding the window on Alt+Tab.
    #[serde(default)]
    pub(crate) linux_hide_on_blur_migrated: bool,
    #[serde(default = "default_minimize_to_taskbar")]
    pub(crate) minimize_to_taskbar: bool,
    #[serde(default = "default_restore_focus")]
    pub(crate) restore_focus: bool,
    #[serde(default = "default_auto_paste")]
    pub(crate) auto_paste: bool,
    /// Re-publish captured RTF/HTML representations when copying an item.
    #[serde(default = "default_preserve_formatting")]
    pub(crate) preserve_formatting: bool,
    /// Open the history window at the cursor position on summon (macOS/Windows);
    /// when false the window keeps its remembered position.
    #[serde(default = "default_open_window_at_cursor")]
    pub(crate) open_window_at_cursor: bool,
    #[serde(default = "default_ignore_concealed")]
    pub(crate) ignore_concealed: bool,
    /// Allow capturing clipboard items from Remote Desktop / VDI clients even when
    /// the client attaches Windows exclusion markers (e.g. `ExcludeClipboardContentFromMonitorProcessing`).
    #[serde(default = "default_allow_rdp_concealed")]
    pub(crate) allow_rdp_concealed: bool,
    #[serde(default = "default_auto_detect_secrets")]
    pub(crate) auto_detect_secrets: bool,
    /// Extract QR payloads from clipboard images in the background for search.
    #[serde(default = "default_index_images_qr")]
    pub(crate) index_images_qr: bool,
    /// Extract text from clipboard images in the background for search (supported platforms only).
    #[serde(default = "default_index_images_ocr")]
    pub(crate) index_images_ocr: bool,
    /// Backfill the whole image history instead of only the newest N images.
    #[serde(default = "default_index_all_images")]
    pub(crate) index_all_images: bool,
    /// Record the source application of each new clipboard capture (best effort, per OS).
    #[serde(default = "default_record_source_app")]
    pub(crate) record_source_app: bool,
    /// Show the recorded source application on history cards (display only).
    #[serde(default = "default_show_source_app")]
    pub(crate) show_source_app: bool,
    #[serde(default = "default_auto_clear_secret_secs")]
    pub(crate) auto_clear_secret_secs: u64,
    #[serde(default = "default_auto_paste_delay_ms")]
    pub(crate) auto_paste_delay_ms: u64,
    #[serde(default)]
    pub(crate) password_config: PasswordConfig,
    #[serde(default = "default_generator_skip_history")]
    pub(crate) generator_skip_history: bool,
    #[serde(default = "default_generator_reveal_value")]
    pub(crate) generator_reveal_value: bool,
    #[serde(default = "default_keyring_explanation_shown")]
    pub(crate) keyring_explanation_shown: bool,
    /// Prevents the starter guide from being recreated after the user removes it.
    #[serde(default)]
    pub(crate) quick_start_guide_initialized: bool,
    /// Prevents the Rhai prompt from being recreated after the user removes it.
    #[serde(default)]
    pub(crate) rhai_script_prompt_initialized: bool,
    /// Prevents the shortcut reference from being recreated after the user removes it.
    #[serde(default)]
    pub(crate) keyboard_shortcuts_initialized: bool,

    /// When true, disables animated transitions (e.g. toggle switch animation).
    #[serde(default)]
    pub(crate) reduce_motion: bool,
}

const fn default_max_db_size_mb() -> u64 {
    100
}

const fn default_hide_on_blur() -> bool {
    crate::platform::default_hide_on_blur()
}

const fn default_minimize_to_taskbar() -> bool {
    crate::platform::default_minimize_to_taskbar()
}

const fn default_restore_focus() -> bool {
    true
}

const fn default_auto_paste() -> bool {
    true
}

const fn default_preserve_formatting() -> bool {
    true
}

const fn default_open_window_at_cursor() -> bool {
    true
}

const fn default_ignore_concealed() -> bool {
    true
}

const fn default_allow_rdp_concealed() -> bool {
    true
}

const fn default_auto_detect_secrets() -> bool {
    true
}

const fn default_index_images_qr() -> bool {
    true
}

const fn default_index_images_ocr() -> bool {
    true
}

const fn default_index_all_images() -> bool {
    false
}

const fn default_record_source_app() -> bool {
    true
}

const fn default_show_source_app() -> bool {
    true
}

const fn default_auto_clear_secret_secs() -> u64 {
    30
}

const fn default_auto_paste_delay_ms() -> u64 {
    120
}

const fn default_generator_skip_history() -> bool {
    true
}

const fn default_generator_reveal_value() -> bool {
    true
}

const fn default_keyring_explanation_shown() -> bool {
    false
}

/// One-time Linux migration for settings persisted by older builds that defaulted
/// `hide_on_blur` to `true` before a tray fallback existed. Once migrated, an explicit
/// user choice (with a live tray) is preserved.
const fn apply_linux_hide_on_blur_migration(settings: &mut AppSettings, is_linux: bool) {
    if is_linux && !settings.linux_hide_on_blur_migrated {
        settings.hide_on_blur = false;
        settings.linux_hide_on_blur_migrated = true;
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            toggle_hotkey: default_toggle_hotkey(),
            paste_next_hotkey: default_paste_next_hotkey(),
            quick_transform_hotkey: default_quick_transform_hotkey(),
            quick_transform_text: default_quick_transform_text(),
            quick_transform_image: String::new(),
            theme: AppThemeMode::System,
            language: AppLanguage::System,
            ui_mode: UiMode::Full,
            font_family: AppFontFamily::System,
            font_weight: FontWeight::Auto,
            ui_zoom_percent: DEFAULT_UI_ZOOM_PERCENT,
            invisible_chars_mode: InvisibleCharsMode::Off,
            hide_on_copy: true,
            max_db_size_mb: default_max_db_size_mb(),
            hide_on_blur: default_hide_on_blur(),
            linux_hide_on_blur_migrated: cfg!(target_os = "linux"),
            minimize_to_taskbar: default_minimize_to_taskbar(),
            restore_focus: true,
            auto_paste: true,
            preserve_formatting: true,
            open_window_at_cursor: default_open_window_at_cursor(),
            auto_paste_delay_ms: 120,
            ignore_concealed: true,
            allow_rdp_concealed: true,
            auto_detect_secrets: true,
            index_images_qr: true,
            index_images_ocr: true,
            index_all_images: false,
            record_source_app: true,
            show_source_app: true,
            auto_clear_secret_secs: 30,
            password_config: PasswordConfig::default(),
            generator_skip_history: true,
            generator_reveal_value: true,
            keyring_explanation_shown: false,
            quick_start_guide_initialized: false,
            rhai_script_prompt_initialized: false,
            keyboard_shortcuts_initialized: false,
            reduce_motion: false,
        }
    }
}

impl AppSettings {
    const SETTINGS_KEY: &str = "app_config";

    /// Returns the clamped UI zoom factor (`0.90`..=`1.50`).
    #[must_use]
    pub(crate) fn ui_zoom_factor(&self) -> f32 {
        f32::from(
            self.ui_zoom_percent
                .clamp(MIN_UI_ZOOM_PERCENT, MAX_UI_ZOOM_PERCENT),
        ) / 100.0
    }

    /// Converts `max_db_size_mb` into bytes (`0` means unlimited).
    #[must_use]
    pub(crate) const fn max_db_bytes(&self) -> u64 {
        self.max_db_size_mb.saturating_mul(1024 * 1024)
    }

    /// Loads settings from the database, falling back to default if unset or corrupted.
    #[must_use]
    pub(crate) fn load(db: &Database) -> Self {
        match db.get_setting(Self::SETTINGS_KEY) {
            Ok(Some(json)) => match serde_json::from_str::<Self>(&json) {
                Ok(mut settings) => {
                    settings.ui_zoom_percent = settings
                        .ui_zoom_percent
                        .clamp(MIN_UI_ZOOM_PERCENT, MAX_UI_ZOOM_PERCENT);
                    apply_linux_hide_on_blur_migration(&mut settings, cfg!(target_os = "linux"));
                    settings
                }
                Err(e) => {
                    crate::logging::log_message(
                        "WARN",
                        &format!("Failed to parse persistent app_config settings JSON: {e}; falling back to defaults"),
                    );
                    Self::default()
                }
            },
            Ok(None) => Self::default(),
            Err(e) => {
                crate::logging::log_message(
                    "WARN",
                    &format!(
                        "Failed to read app_config from database: {e}; falling back to defaults"
                    ),
                );
                Self::default()
            }
        }
    }

    /// Saves the settings to the database.
    ///
    /// # Errors
    /// Returns [`SettingsError`] if settings serialization or the database write fails.
    pub(crate) fn save(&self, db: &Database) -> Result<(), SettingsError> {
        let json = serde_json::to_string(self)?;
        db.set_setting(Self::SETTINGS_KEY, &json)?;
        Ok(())
    }

    /// Parses the Toggle Window hotkey if set and valid.
    #[must_use]
    pub(crate) fn toggle_hotkey_parsed(&self) -> Option<ParsedHotkey> {
        ParsedHotkey::parse(&self.toggle_hotkey)
    }

    /// Parses the Paste Next hotkey if set and valid.
    #[must_use]
    pub(crate) fn paste_next_hotkey_parsed(&self) -> Option<ParsedHotkey> {
        ParsedHotkey::parse(&self.paste_next_hotkey)
    }

    /// Parses the Quick Transform hotkey if set and valid.
    #[must_use]
    pub(crate) fn quick_transform_hotkey_parsed(&self) -> Option<ParsedHotkey> {
        ParsedHotkey::parse(&self.quick_transform_hotkey)
    }

    /// Returns the effective Toggle Window hotkey (`None` when disabled or unparseable).
    #[must_use]
    pub(crate) fn active_toggle_hotkey(&self) -> Option<HotKey> {
        self.toggle_hotkey_parsed().map(|p| p.to_hotkey())
    }

    /// Returns `true` if Paste Next collides with Toggle Window.
    #[must_use]
    pub(crate) fn has_paste_next_collision(&self) -> bool {
        match (self.active_toggle_hotkey(), self.paste_next_hotkey_parsed()) {
            (Some(toggle), Some(paste_next)) => toggle.id() == paste_next.to_hotkey().id(),
            _ => false,
        }
    }

    /// Returns `true` if Quick Transform collides with Toggle Window or Paste Next.
    #[must_use]
    pub(crate) fn has_quick_transform_collision(&self) -> bool {
        let Some(qt) = self.quick_transform_hotkey_parsed() else {
            return false;
        };
        let qt_id = qt.to_hotkey().id();
        self.active_toggle_hotkey()
            .is_some_and(|toggle| toggle.id() == qt_id)
            || self
                .active_paste_next_hotkey()
                .is_some_and(|paste_next| paste_next.id() == qt_id)
    }

    /// Returns `true` if any two configured global shortcuts collide on the same hotkey id.
    #[must_use]
    pub(crate) fn has_hotkey_collision(&self) -> bool {
        self.has_paste_next_collision() || self.has_quick_transform_collision()
    }

    /// Returns `true` when the user has requested reduced motion (animations disabled).
    #[must_use]
    pub(crate) const fn reduce_motion(&self) -> bool {
        self.reduce_motion
    }

    /// Returns the effective Paste Next hotkey (`None` when disabled, unparseable, or colliding
    /// with Toggle Window — Toggle Window wins on startup/upgrade collisions).
    #[must_use]
    pub(crate) fn active_paste_next_hotkey(&self) -> Option<HotKey> {
        if self.has_paste_next_collision() {
            return None;
        }
        self.paste_next_hotkey_parsed().map(|p| p.to_hotkey())
    }

    /// Returns the effective Quick Transform hotkey (`None` when disabled, unparseable, or colliding
    /// with Toggle Window or Paste Next).
    #[must_use]
    pub(crate) fn active_quick_transform_hotkey(&self) -> Option<HotKey> {
        if self.has_quick_transform_collision() {
            return None;
        }
        self.quick_transform_hotkey_parsed().map(|p| p.to_hotkey())
    }

    /// Short badge label for Toggle Window debug logging.
    #[cfg(any(debug_assertions, test))]
    #[must_use]
    pub(crate) fn toggle_hotkey_badge(&self) -> &str {
        if self.toggle_hotkey.is_empty() {
            "Disabled"
        } else {
            &self.toggle_hotkey
        }
    }

    /// Short badge label for Paste Next display.
    #[must_use]
    pub(crate) fn paste_next_hotkey_badge(&self) -> &str {
        if self.paste_next_hotkey.is_empty() {
            "Disabled"
        } else {
            &self.paste_next_hotkey
        }
    }
}

/// Domain error type for settings persistence operations.
#[derive(Debug)]
pub(crate) enum SettingsError {
    /// Failed to serialize settings to JSON.
    Serialization(serde_json::Error),
    /// Failed to write serialized settings into the database.
    Database(rusqlite::Error),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Serialization(err) => write!(f, "Failed to serialize settings: {err}"),
            Self::Database(err) => write!(f, "Failed to write settings to database: {err}"),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Serialization(err) => Some(err),
            Self::Database(err) => Some(err),
        }
    }
}

impl From<serde_json::Error> for SettingsError {
    fn from(err: serde_json::Error) -> Self {
        Self::Serialization(err)
    }
}

impl From<rusqlite::Error> for SettingsError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Database(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn test_hex_key(seed: u64) -> String {
        format!("{seed:016x}").repeat(4)
    }

    #[test]
    fn test_linux_hide_on_blur_migration_is_one_time() {
        let mut legacy = AppSettings {
            hide_on_blur: true,
            linux_hide_on_blur_migrated: false,
            ..AppSettings::default()
        };
        apply_linux_hide_on_blur_migration(&mut legacy, true);
        assert!(!legacy.hide_on_blur);
        assert!(legacy.linux_hide_on_blur_migrated);

        // An explicit choice made after migration is preserved on later loads.
        legacy.hide_on_blur = true;
        apply_linux_hide_on_blur_migration(&mut legacy, true);
        assert!(legacy.hide_on_blur);

        // Non-Linux platforms are untouched.
        let mut other = AppSettings {
            hide_on_blur: true,
            linux_hide_on_blur_migrated: false,
            ..AppSettings::default()
        };
        apply_linux_hide_on_blur_migration(&mut other, false);
        assert!(other.hide_on_blur);
        assert!(!other.linux_hide_on_blur_migrated);
    }

    #[test]
    fn test_settings_default_and_roundtrip() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("settings_module_test.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        // Initially default
        let loaded = AppSettings::load(&db);
        assert_eq!(loaded, AppSettings::default());

        // Modify and save
        let mut modified = loaded;
        modified.toggle_hotkey = "Alt+Space".to_string();
        modified.hide_on_copy = false;
        modified.hide_on_blur = false;
        modified.restore_focus = false;
        modified.auto_paste = false;
        modified.open_window_at_cursor = false;
        modified.auto_clear_secret_secs = 45;
        modified.max_db_size_mb = 250;
        modified.ui_mode = UiMode::Minimal;
        modified.generator_skip_history = false;
        modified.generator_reveal_value = false;
        modified.quick_start_guide_initialized = true;
        modified.rhai_script_prompt_initialized = true;
        modified.keyboard_shortcuts_initialized = true;
        modified.password_config.length = 32;
        modified.password_config.exclude_ambiguous = true;
        modified.password_config.mode = crate::password::GeneratorMode::Passphrase;
        modified.password_config.word_count = 6;
        modified.password_config.capitalize = true;
        modified.save(&db).expect("Save should succeed");

        // Reload
        let reloaded = AppSettings::load(&db);
        assert_eq!(reloaded.toggle_hotkey, "Alt+Space");
        assert!(!reloaded.hide_on_copy);
        assert!(!reloaded.hide_on_blur);
        assert!(!reloaded.restore_focus);
        assert!(!reloaded.auto_paste);
        assert!(!reloaded.open_window_at_cursor);
        assert_eq!(reloaded.auto_clear_secret_secs, 45);
        assert_eq!(reloaded.max_db_size_mb, 250);
        assert_eq!(reloaded.ui_mode, UiMode::Minimal);
        assert!(!reloaded.generator_skip_history);
        assert!(!reloaded.generator_reveal_value);
        assert!(reloaded.quick_start_guide_initialized);
        assert!(reloaded.rhai_script_prompt_initialized);
        assert!(reloaded.keyboard_shortcuts_initialized);
        assert_eq!(reloaded.password_config.length, 32);
        assert!(reloaded.password_config.exclude_ambiguous);
        assert_eq!(
            reloaded.password_config.mode,
            crate::password::GeneratorMode::Passphrase
        );
        assert_eq!(reloaded.password_config.word_count, 6);
        assert!(reloaded.password_config.capitalize);

        // Legacy configs containing removed fields still deserialize with default toggle_hotkey, max_db_size_mb, and ui_mode.
        let legacy: AppSettings =
            serde_json::from_str(r#"{"hotkey":"Universal","hide_on_copy":true,"max_history":50,"preserve_secrets_on_prune":true}"#)
                .expect("Legacy settings with removed fields should deserialize");
        assert_eq!(legacy.max_db_size_mb, 100);
        assert_eq!(legacy.ui_mode, UiMode::Full);
        assert_eq!(legacy.toggle_hotkey, default_toggle_hotkey());
        assert!(!legacy.quick_start_guide_initialized);
        assert!(!legacy.rhai_script_prompt_initialized);
        assert!(!legacy.keyboard_shortcuts_initialized);
    }

    #[test]
    fn test_default_toggle_hotkey_is_valid() {
        let settings = AppSettings::default();
        assert_eq!(settings.toggle_hotkey, default_toggle_hotkey());
        assert!(settings.active_toggle_hotkey().is_some());
        assert_eq!(settings.toggle_hotkey_badge(), default_toggle_hotkey());
        assert_eq!(settings.paste_next_hotkey, default_paste_next_hotkey());
        assert!(settings.active_paste_next_hotkey().is_some());
        assert_eq!(
            settings.paste_next_hotkey_badge(),
            default_paste_next_hotkey()
        );
        assert!(!settings.has_hotkey_collision());

        let disabled = AppSettings {
            toggle_hotkey: String::new(),
            paste_next_hotkey: String::new(),
            ..AppSettings::default()
        };
        assert!(disabled.active_toggle_hotkey().is_none());
        assert_eq!(disabled.toggle_hotkey_badge(), "Disabled");
        assert!(disabled.active_paste_next_hotkey().is_none());
        assert_eq!(disabled.paste_next_hotkey_badge(), "Disabled");
    }

    #[test]
    fn test_paste_next_hotkey_legacy_default_and_validation() {
        let legacy: AppSettings =
            serde_json::from_str(r#"{"hide_on_copy":true,"max_history":100}"#)
                .expect("Old JSON without paste_next_hotkey should load with platform default");
        assert_eq!(legacy.paste_next_hotkey, default_paste_next_hotkey());
        assert!(legacy.active_paste_next_hotkey().is_some());

        // Startup collision guard: Toggle Window wins over Paste Next
        let colliding = AppSettings {
            toggle_hotkey: default_paste_next_hotkey(),
            paste_next_hotkey: default_paste_next_hotkey(),
            ..AppSettings::default()
        };
        assert!(colliding.has_hotkey_collision());
        assert!(colliding.active_toggle_hotkey().is_some());
        assert!(colliding.active_paste_next_hotkey().is_none());

        // Validation rules: bare key, OS paste, and collision rejected
        let bare = ParsedHotkey::parse("F1").unwrap();
        assert_eq!(
            bare.validate_binding(None),
            Err(HotkeyValidationError::MissingModifier)
        );
        let os_paste_str = crate::platform::platform_select("Cmd+V", "Ctrl+V", "Ctrl+V");
        let os_paste = ParsedHotkey::parse(os_paste_str).unwrap();
        assert_eq!(
            os_paste.validate_binding(None),
            Err(HotkeyValidationError::ReservedOsPaste)
        );
        let toggle = ParsedHotkey::parse(&default_toggle_hotkey()).unwrap();
        assert_eq!(
            toggle.validate_binding(Some(&toggle)),
            Err(HotkeyValidationError::ConflictsWithOtherAction)
        );
        let paste_next = ParsedHotkey::parse(&default_paste_next_hotkey()).unwrap();
        assert_eq!(paste_next.validate_binding(Some(&toggle)), Ok(()));
        assert!(paste_next.soft_conflict_warning().is_none());

        let shadowed = ParsedHotkey::parse(crate::platform::platform_select(
            "Cmd+Q", "Ctrl+Q", "Ctrl+Q",
        ))
        .unwrap();
        assert!(shadowed.soft_conflict_warning().is_some());
    }

    #[test]
    fn test_custom_hotkey_parsing() {
        // Test basic parsing
        let parsed = ParsedHotkey::parse("Ctrl+Shift+V").unwrap();
        assert!(parsed.modifiers.contains(Modifiers::CONTROL));
        assert!(parsed.modifiers.contains(Modifiers::SHIFT));
        assert_eq!(parsed.key, Code::KeyV);
        assert_eq!(parsed.format(), "Ctrl+Shift+V");

        // Test Alt+Space
        let parsed = ParsedHotkey::parse("Alt+Space").unwrap();
        assert!(parsed.modifiers.contains(Modifiers::ALT));
        assert_eq!(parsed.key, Code::Space);

        // Test Cmd+Option+Shift+X (macOS)
        let parsed = ParsedHotkey::parse("Cmd+Option+Shift+X").unwrap();
        assert!(parsed.modifiers.contains(Modifiers::META));
        assert!(parsed.modifiers.contains(Modifiers::ALT));
        assert!(parsed.modifiers.contains(Modifiers::SHIFT));
        assert_eq!(parsed.key, Code::KeyX);

        // Test single key
        let parsed = ParsedHotkey::parse("F1").unwrap();
        assert_eq!(parsed.key, Code::F1);
        assert_eq!(parsed.modifiers, Modifiers::empty());

        // Test Ctrl+ù (layout-aware on Windows: Backquote on AZERTY, Quote otherwise)
        let parsed = ParsedHotkey::parse("Ctrl+ù").unwrap();
        assert!(parsed.modifiers.contains(Modifiers::CONTROL));
        if crate::platform::quote_key_is_ugrave() {
            assert_eq!(parsed.key, Code::Backquote);
            assert_eq!(parsed.format(), "Ctrl+ù");
        } else {
            assert_eq!(parsed.key, Code::Quote);
            assert_eq!(parsed.format(), "Ctrl+Quote");
        }

        // Test invalid
        assert!(ParsedHotkey::parse("").is_none());
        assert!(ParsedHotkey::parse("InvalidKey").is_none());
        assert!(ParsedHotkey::parse("Ctrl+InvalidMod+V").is_none());
    }

    #[test]
    fn test_theme_mode_serialization_and_legacy_compatibility() {
        assert_eq!(AppThemeMode::default(), AppThemeMode::System);
        assert_eq!(AppThemeMode::System.display_name(), "System (Auto)");
        assert_eq!(AppThemeMode::Dark.display_name(), "Dark Mode");
        assert_eq!(AppThemeMode::Light.display_name(), "Light Mode");

        // Legacy JSON without "theme" field should deserialize with AppThemeMode::System
        let legacy_json = r#"{
            "hotkey": "Universal",
            "hide_on_copy": true,
            "max_history": 100,
            "hide_on_blur": true,
            "restore_focus": true,
            "auto_paste": true
        }"#;
        let parsed: AppSettings =
            serde_json::from_str(legacy_json).expect("Legacy JSON should parse");
        assert_eq!(parsed.theme, AppThemeMode::System);
        assert!(parsed.ignore_concealed);
        assert!(parsed.allow_rdp_concealed);

        // Explicit theme mode JSON
        let light_json = r#"{
            "hotkey": "Universal",
            "theme": "Light",
            "hide_on_copy": true,
            "max_history": 100
        }"#;
        let parsed_light: AppSettings =
            serde_json::from_str(light_json).expect("Light theme JSON should parse");
        assert_eq!(parsed_light.theme, AppThemeMode::Light);
    }

    #[test]
    fn test_load_corrupted_json_falls_back_to_default() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("corrupted_settings.db");
        let db = Database::open(&db_path, &test_hex_key(1)).unwrap();

        // Write invalid JSON into app_config setting
        db.set_setting(AppSettings::SETTINGS_KEY, "{not valid json")
            .unwrap();

        let loaded = AppSettings::load(&db);
        assert_eq!(loaded, AppSettings::default());
    }

    #[test]
    fn test_settings_error_display() {
        let json_err = serde_json::from_str::<AppSettings>("{invalid").unwrap_err();
        let err = SettingsError::Serialization(json_err);
        assert!(err.to_string().contains("Failed to serialize settings"));
        assert!(std::error::Error::source(&err).is_some());
    }

    #[test]
    fn test_minimize_to_taskbar_serialization_and_legacy_fallback() {
        let expected_default = crate::platform::default_minimize_to_taskbar();
        let default_settings = AppSettings::default();
        assert_eq!(default_settings.minimize_to_taskbar, expected_default);

        // Legacy JSON without minimize_to_taskbar must deserialize to the platform default.
        let legacy_json = r#"{
            "hotkey": "Universal",
            "hide_on_copy": true,
            "max_history": 100,
            "hide_on_blur": false
        }"#;
        let parsed: AppSettings =
            serde_json::from_str(legacy_json).expect("Legacy JSON should deserialize");
        assert_eq!(parsed.minimize_to_taskbar, expected_default);

        // JSON with explicit minimize_to_taskbar: true
        let modern_json = r#"{
            "hotkey": "Universal",
            "hide_on_copy": true,
            "max_history": 100,
            "minimize_to_taskbar": true
        }"#;
        let parsed_modern: AppSettings =
            serde_json::from_str(modern_json).expect("Modern JSON should deserialize");
        assert!(parsed_modern.minimize_to_taskbar);

        // JSON with explicit minimize_to_taskbar: false
        let tray_only_json = r#"{
            "hide_on_copy": true,
            "max_history": 100,
            "minimize_to_taskbar": false
        }"#;
        let parsed_tray_only: AppSettings =
            serde_json::from_str(tray_only_json).expect("Tray-only JSON should deserialize");
        assert!(!parsed_tray_only.minimize_to_taskbar);
    }

    #[test]
    fn test_preserve_formatting_default_and_legacy_fallback() {
        assert!(AppSettings::default().preserve_formatting);

        // Legacy JSON without preserve_formatting must deserialize to true.
        let legacy_json = r#"{
            "hotkey": "Universal",
            "hide_on_copy": true,
            "max_history": 100
        }"#;
        let parsed: AppSettings =
            serde_json::from_str(legacy_json).expect("Legacy JSON should deserialize");
        assert!(parsed.preserve_formatting);

        let modern_json = r#"{
            "hotkey": "Universal",
            "hide_on_copy": true,
            "max_history": 100,
            "preserve_formatting": false
        }"#;
        let parsed_modern: AppSettings =
            serde_json::from_str(modern_json).expect("Modern JSON should deserialize");
        assert!(!parsed_modern.preserve_formatting);
    }

    #[test]
    fn test_quick_transform_defaults_legacy_and_three_way_collision() {
        let defaults = AppSettings::default();
        assert_eq!(defaults.quick_transform_hotkey, "");
        assert!(defaults.active_quick_transform_hotkey().is_none());
        assert_eq!(defaults.quick_transform_text, DEFAULT_QUICK_TRANSFORM_TEXT);
        assert_eq!(defaults.quick_transform_image, "");

        // Every built-in TextTransform id round-trips through from_id.
        for &t in crate::transform::TextTransform::ALL {
            assert_eq!(crate::transform::TextTransform::from_id(t.id()), Some(t));
        }

        // Legacy JSON without quick_transform_* fields deserializes to safe defaults.
        let legacy: AppSettings =
            serde_json::from_str(r#"{"hide_on_copy": true}"#).expect("legacy JSON parses");
        assert_eq!(legacy.quick_transform_hotkey, "");
        assert_eq!(legacy.quick_transform_text, DEFAULT_QUICK_TRANSFORM_TEXT);
        assert_eq!(legacy.quick_transform_image, "");

        // Colliding with Toggle Window or Paste Next disables Quick Transform.
        let mut s = AppSettings::default();
        s.quick_transform_hotkey.clone_from(&s.toggle_hotkey);
        assert!(s.has_quick_transform_collision());
        assert!(s.has_hotkey_collision());
        assert!(s.active_quick_transform_hotkey().is_none());

        s.quick_transform_hotkey.clone_from(&s.paste_next_hotkey);
        assert!(s.has_quick_transform_collision());
        assert!(s.active_quick_transform_hotkey().is_none());

        s.quick_transform_hotkey = "Ctrl+Alt+T".to_string();
        assert!(!s.has_quick_transform_collision());
        assert!(s.active_quick_transform_hotkey().is_some());
    }

    #[test]
    fn test_windows_vk_key_scan_decoding_and_layout_aware_punctuation_parsing() {
        use crate::platform::{
            code_to_windows_oem_vk, decode_windows_vk_key_scan, decode_windows_vk_to_char,
            PunctuationKeyResolution,
        };

        // UK / ISO QWERTY: `\` is VK_OEM_102 (0xE2), unshifted (shift_state = 0x00).
        assert_eq!(
            decode_windows_vk_key_scan(0x00E2),
            PunctuationKeyResolution::Resolved(Code::IntlBackslash)
        );
        // US QWERTY: `\` is VK_OEM_5 (0xDC), unshifted.
        assert_eq!(
            decode_windows_vk_key_scan(0x00DC),
            PunctuationKeyResolution::Resolved(Code::Backslash)
        );
        // French AZERTY: `\` is AltGr+8 (shift_state = 0x06 = Ctrl|Alt, vk = 0x38).
        assert_eq!(
            decode_windows_vk_key_scan(0x0638),
            PunctuationKeyResolution::RequiresAltGr
        );
        // French AZERTY: `-` is unshifted Digit6 (vk = 0x36).
        assert_eq!(
            decode_windows_vk_key_scan(0x0036),
            PunctuationKeyResolution::Resolved(Code::Digit6)
        );
        // French AZERTY: `!` is VK_OEM_8 (0xDF), which global-hotkey does not map on Windows.
        assert_eq!(
            decode_windows_vk_key_scan(0x00DF),
            PunctuationKeyResolution::UnsupportedKey
        );
        // Unmapped character (-1) falls back to Default.
        assert_eq!(
            decode_windows_vk_key_scan(-1),
            PunctuationKeyResolution::Default
        );

        // ISO QWERTY: Ctrl+Backslash resolves to Code::IntlBackslash while preserving the
        // user-facing "Ctrl+Backslash" display label and round-tripping cleanly.
        let iso_resolver = |ch: char| match ch {
            '\\' => PunctuationKeyResolution::Resolved(Code::IntlBackslash),
            _ => PunctuationKeyResolution::Default,
        };
        let parsed = ParsedHotkey::parse_with_resolver("Ctrl+Backslash", false, &iso_resolver)
            .expect("ISO backslash should resolve");
        assert_eq!(parsed.key, Code::IntlBackslash);
        assert_eq!(parsed.format(), "Ctrl+Backslash");
        let reparsed = ParsedHotkey::parse_with_resolver(&parsed.format(), false, &iso_resolver)
            .expect("Backslash should round-trip");
        assert_eq!(reparsed.key, Code::IntlBackslash);

        // French AZERTY: Ctrl+Backslash returns an actionable RequiresAltGr error, while
        // `:` (VK_OEM_2 -> Code::Slash) and `;` (VK_OEM_PERIOD -> Code::Period) resolve independently
        // and preserve their logical display labels while still detecting physical key collisions.
        let azerty_resolver = |ch: char| match ch {
            '\\' | '[' | ']' | '|' => PunctuationKeyResolution::RequiresAltGr,
            ';' | '.' => PunctuationKeyResolution::Resolved(Code::Period),
            ':' => PunctuationKeyResolution::Resolved(Code::Slash),
            _ => PunctuationKeyResolution::Default,
        };
        let err = ParsedHotkey::parse_with_resolver("Ctrl+Backslash", true, &azerty_resolver)
            .expect_err("AltGr backslash should be rejected");
        assert_eq!(err, HotkeyParseError::RequiresAltGr('\\'));
        assert!(err.message().contains("AltGr"));

        let semi = ParsedHotkey::parse_with_resolver("Ctrl+Semicolon", true, &azerty_resolver)
            .expect("AZERTY semicolon should resolve");
        assert_eq!(semi.key, Code::Period);
        assert_eq!(semi.format(), "Ctrl+Semicolon");

        let period = ParsedHotkey::parse_with_resolver("Ctrl+Period", true, &azerty_resolver)
            .expect("AZERTY period should resolve");
        assert_eq!(
            semi, period,
            "physical key collision must still be detected"
        );

        let colon = ParsedHotkey::parse_with_resolver("Ctrl+Colon", true, &azerty_resolver)
            .expect("AZERTY colon should resolve independently from semicolon");
        assert_eq!(colon.key, Code::Slash);
        assert_eq!(colon.format(), "Ctrl+Colon");

        // Dynamic Windows keycap label decoding (MapVirtualKeyExW MAPVK_VK_TO_CHAR):
        let (vk_oem3, us_grave) = code_to_windows_oem_vk(Code::Backquote).expect("VK_OEM_3");
        assert_eq!(vk_oem3, 0xC0);
        // US QWERTY returns the default '`' -> None (keeps "Grave").
        assert_eq!(decode_windows_vk_to_char(u32::from('`'), us_grave), None);
        // French AZERTY returns 'ù' (or '*' on layouts where VK_OEM_3 prints '*').
        assert_eq!(
            decode_windows_vk_to_char(u32::from('ù'), us_grave).as_deref(),
            Some("ù")
        );
        assert_eq!(
            decode_windows_vk_to_char(u32::from('*'), us_grave).as_deref(),
            Some("*")
        );
        // Dead-key flag (0x8000_0000) is stripped so base char '^' is returned.
        assert_eq!(
            decode_windows_vk_to_char(0x8000_0000 | u32::from('^'), '[').as_deref(),
            Some("^")
        );
        // '+' delimiter is normalized to "Plus" so it never breaks '+' splitting.
        assert_eq!(
            decode_windows_vk_to_char(u32::from('+'), '=').as_deref(),
            Some("Plus")
        );

        // Single non-ASCII / layout-specific keycaps (like '*') parse via the layout resolver.
        let star_resolver = |ch: char| match ch {
            '*' => PunctuationKeyResolution::Resolved(Code::Backslash),
            _ => PunctuationKeyResolution::Default,
        };
        let alt_star = ParsedHotkey::parse_with_resolver("Alt+*", true, &star_resolver)
            .expect("Alt+* should parse via layout resolver");
        assert_eq!(alt_star.key, Code::Backslash);
    }
}
