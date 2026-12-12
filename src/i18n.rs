//! Embedded compile-time internationalization (i18n) catalogs and live locale state.
//!
//! Translation JSON files under `locales/` are embedded with `include_str!`, merged over
//! `en.json` for safe English fallback on partial translations, deserialized once into
//! strongly-typed structs, and cached in `OnceLock` for zero per-frame allocations.

use serde::Deserialize;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const EN_JSON: &str = include_str!("../locales/en.json");
const FR_JSON: &str = include_str!("../locales/fr.json");

/// Concrete resolved UI locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub(crate) enum ResolvedLocale {
    En = 0,
    Fr = 1,
}

impl ResolvedLocale {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 2] = [Self::En, Self::Fr];

    #[cfg(test)]
    #[must_use]
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    const fn from_u8(raw: u8) -> Self {
        match raw {
            1 => Self::Fr,
            _ => Self::En,
        }
    }
}

static ACTIVE_LOCALE: AtomicU8 = AtomicU8::new(ResolvedLocale::En as u8);

/// Updates the process-wide active locale (read by both the UI and background
/// platform helpers such as the Windows native system tray menu).
pub(crate) fn set_active_locale(locale: ResolvedLocale) {
    ACTIVE_LOCALE.store(locale as u8, Ordering::Release);
}

/// Returns the currently active UI locale.
#[must_use]
pub(crate) fn active_locale() -> ResolvedLocale {
    ResolvedLocale::from_u8(ACTIVE_LOCALE.load(Ordering::Acquire))
}

/// Detects the user's OS locale via `sys-locale`, falling back to English.
#[must_use]
pub(crate) fn detect_system_locale() -> ResolvedLocale {
    sys_locale::get_locale().map_or(ResolvedLocale::En, |tag| parse_locale_tag(&tag))
}

/// Maps a BCP-47 / POSIX locale tag (e.g. `"fr-FR"`, `"fr_CA"`, `"en-US"`) to a
/// supported [`ResolvedLocale`], defaulting to [`ResolvedLocale::En`].
#[must_use]
pub(crate) fn parse_locale_tag(tag: &str) -> ResolvedLocale {
    let primary = tag.trim().split(['-', '_', '.']).next().unwrap_or_default();
    if primary.eq_ignore_ascii_case("fr") {
        ResolvedLocale::Fr
    } else {
        ResolvedLocale::En
    }
}

/// Root strongly-typed translation catalog organized into domain sub-structs.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Translations {
    #[allow(dead_code)]
    pub(crate) filters: FilterStrings,
    pub(crate) settings_appearance: SettingsAppearanceStrings,
    #[allow(dead_code)]
    pub(crate) tray: TrayStrings,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub(crate) struct FilterStrings {
    pub(crate) all: String,
    pub(crate) text: String,
    pub(crate) links: String,
    pub(crate) code: String,
    pub(crate) colors: String,
    pub(crate) files: String,
    pub(crate) pinned: String,
    pub(crate) images: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(
    clippy::struct_field_names,
    reason = "Phase 1 starts with language keys; theme and mode keys join in Phase 3"
)]
pub(crate) struct SettingsAppearanceStrings {
    pub(crate) language_label: String,
    pub(crate) language_desc: String,
    pub(crate) language_system_auto: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
pub(crate) struct TrayStrings {
    pub(crate) show: String,
    pub(crate) settings: String,
    pub(crate) quit: String,
}

fn merge_json_overlay(base: &mut serde_json::Value, overlay: serde_json::Value) {
    if let (serde_json::Value::Object(base_map), serde_json::Value::Object(overlay_map)) =
        (base, overlay)
    {
        for (k, v) in overlay_map {
            match base_map.get_mut(&k) {
                Some(existing) if existing.is_object() && v.is_object() => {
                    merge_json_overlay(existing, v);
                }
                _ => {
                    base_map.insert(k, v);
                }
            }
        }
    }
}

fn parse_with_english_fallback(overlay_json: Option<&str>) -> Translations {
    let mut base: serde_json::Value =
        serde_json::from_str(EN_JSON).expect("embedded locales/en.json must be valid JSON");
    if let Some(raw) = overlay_json {
        if let Ok(overlay) = serde_json::from_str::<serde_json::Value>(raw) {
            merge_json_overlay(&mut base, overlay);
        }
    }
    serde_json::from_value(base).expect("merged embedded locale catalog must match Translations")
}

/// Returns the cached translation catalog for `locale` (zero per-frame allocations).
#[must_use]
pub(crate) fn tr(locale: ResolvedLocale) -> &'static Translations {
    static EN: OnceLock<Translations> = OnceLock::new();
    static FR: OnceLock<Translations> = OnceLock::new();

    match locale {
        ResolvedLocale::En => EN.get_or_init(|| parse_with_english_fallback(None)),
        ResolvedLocale::Fr => FR.get_or_init(|| parse_with_english_fallback(Some(FR_JSON))),
    }
}

/// Returns the cached translation catalog for the currently active locale.
#[must_use]
pub(crate) fn current() -> &'static Translations {
    tr(active_locale())
}

/// Replaces `{0}` in a localized template with `value`.
#[allow(dead_code)]
#[must_use]
pub(crate) fn fmt1(template: &str, value: impl std::fmt::Display) -> String {
    template.replace("{0}", &value.to_string())
}

/// Selects singular (`count == 1`) or plural (`count != 1`) template.
#[allow(dead_code)]
#[must_use]
pub(crate) const fn plural<'a>(count: usize, one: &'a str, other: &'a str) -> &'a str {
    if count == 1 {
        one
    } else {
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn flatten_json_strings(
        value: &serde_json::Value,
        prefix: &str,
        out: &mut BTreeMap<String, String>,
    ) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    let next = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    flatten_json_strings(child, &next, out);
                }
            }
            serde_json::Value::String(text) => {
                out.insert(prefix.to_string(), text.clone());
            }
            other => panic!("unexpected non-string leaf at {prefix}: {other}"),
        }
    }

    fn extract_placeholders(text: &str) -> Vec<String> {
        let mut placeholders = Vec::new();
        let mut rest = text;
        while let Some(open) = rest.find('{') {
            let after_open = &rest[open + 1..];
            if let Some(close) = after_open.find('}') {
                placeholders.push(after_open[..close].to_string());
                rest = &after_open[close + 1..];
            } else {
                break;
            }
        }
        placeholders.sort();
        placeholders
    }

    #[test]
    fn test_parse_locale_tag_handles_variants_and_fallback() {
        assert_eq!(parse_locale_tag("fr"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("fr-FR"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("FR_CA.UTF-8"), ResolvedLocale::Fr);
        assert_eq!(parse_locale_tag("en-US"), ResolvedLocale::En);
        assert_eq!(parse_locale_tag("de-DE"), ResolvedLocale::En);
        assert_eq!(parse_locale_tag(""), ResolvedLocale::En);
    }

    #[test]
    fn test_all_locales_parse_and_have_exact_key_and_placeholder_parity() {
        let en_val: serde_json::Value = serde_json::from_str(EN_JSON).unwrap();
        let mut en_keys = BTreeMap::new();
        flatten_json_strings(&en_val, "", &mut en_keys);
        assert_ne!(en_keys.len(), 0);

        // Strict deserialization of EN itself (catches unknown/missing fields).
        let _: Translations = serde_json::from_str(EN_JSON).unwrap();

        for (code, raw) in [("fr", FR_JSON)] {
            // Strict deserialization guarantees no unknown keys and no missing keys.
            let _: Translations = serde_json::from_str(raw)
                .unwrap_or_else(|e| panic!("locales/{code}.json failed strict schema check: {e}"));

            let val: serde_json::Value = serde_json::from_str(raw).unwrap();
            let mut keys = BTreeMap::new();
            flatten_json_strings(&val, "", &mut keys);
            assert_eq!(
                keys.keys().collect::<Vec<_>>(),
                en_keys.keys().collect::<Vec<_>>(),
                "locales/{code}.json key set differs from locales/en.json"
            );

            for (key, en_text) in &en_keys {
                let loc_text = &keys[key];
                assert!(
                    !loc_text.trim().is_empty(),
                    "locales/{code}.json has empty translation for {key}"
                );
                assert_eq!(
                    extract_placeholders(loc_text),
                    extract_placeholders(en_text),
                    "locales/{code}.json placeholder mismatch for {key}"
                );
            }
        }

        // Verify cached runtime lookup works for every locale.
        for locale in ResolvedLocale::ALL {
            let catalog = tr(locale);
            assert_ne!(catalog.filters.all, "");
            assert_ne!(catalog.settings_appearance.language_label, "");
            assert_ne!(catalog.tray.quit, "");
        }
    }

    #[test]
    fn test_merge_json_overlay_falls_back_to_english_for_missing_keys() {
        let partial = r#"{ "filters": { "all": "Alles" } }"#;
        let merged = parse_with_english_fallback(Some(partial));
        assert_eq!(merged.filters.all, "Alles");
        assert_eq!(merged.filters.text, "Text");
        assert_eq!(merged.tray.quit, "Quit");
    }

    #[test]
    fn test_active_locale_and_formatting_helpers() {
        let prev = active_locale();
        set_active_locale(ResolvedLocale::Fr);
        assert_eq!(active_locale(), ResolvedLocale::Fr);
        assert_eq!(current().filters.all, "Tout");
        set_active_locale(prev);

        assert_eq!(fmt1("{0} matches", 3), "3 matches");
        assert_eq!(plural(1, "1 match", "{0} matches"), "1 match");
        assert_eq!(plural(2, "1 match", "{0} matches"), "{0} matches");
    }
}
