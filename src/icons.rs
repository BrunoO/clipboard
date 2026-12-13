//! Application icon definitions backed by in-tree subsetted Material Symbols Rounded fonts
//! (Apache-2.0, with both `outlined` and `filled` variants registered).
//!
//! When adding a new icon codepoint here, regenerate the font subsets in `assets/fonts/`
//! with `scripts/subset-material-icons.sh`.

use eframe::egui::{
    self,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
    text::LayoutJob,
    Color32, FontData, FontFamily, FontId, TextFormat,
};

const FONT_DATA_OUTLINED: &[u8] =
    include_bytes!("../assets/fonts/MaterialSymbolsRounded-Regular.ttf");
const FONT_DATA_FILLED: &[u8] =
    include_bytes!("../assets/fonts/MaterialSymbolsRounded_Filled-Regular.ttf");

const FONT_FAMILY: &str = "material-icons";
const FONT_FAMILY_OUTLINED: &str = "material-icons-outlined";

// Material Symbols Rounded Unicode codepoints (matched to `assets/fonts/`).
pub(crate) const ARROWS_CLOCKWISE: &str = "\u{e5d5}"; // refresh
pub(crate) const ARROW_LEFT: &str = "\u{e5c4}"; // arrow_back
pub(crate) const ARROW_SQUARE_OUT: &str = "\u{e89e}"; // open_in_new
pub(crate) const BRACKETS_CURLY: &str = "\u{ead3}"; // data_object
pub(crate) const CHECK: &str = "\u{e668}"; // check
#[allow(dead_code)]
pub(crate) const CLIPBOARD: &str = "\u{e14f}"; // content_paste
pub(crate) const CLOCK_COUNTER_CLOCKWISE: &str = "\u{e8b3}"; // history
pub(crate) const CODE: &str = "\u{e86f}"; // code
pub(crate) const COPY: &str = "\u{e14d}"; // content_copy
pub(crate) const DATABASE: &str = "\u{f20e}"; // database
pub(crate) const EYE: &str = "\u{e8f4}"; // visibility
pub(crate) const EYE_SLASH: &str = "\u{e8f5}"; // visibility_off
pub(crate) const FILE_GENERIC: &str = "\u{e66d}"; // draft
pub(crate) const FILE_TEXT: &str = "\u{e873}"; // description
pub(crate) const FOLDER: &str = "\u{e2c7}"; // folder
pub(crate) const GEAR: &str = "\u{e8b8}"; // settings
pub(crate) const IMAGE: &str = "\u{e3f4}"; // image
pub(crate) const INFO: &str = "\u{e88e}"; // info
pub(crate) const KEY: &str = "\u{e73c}"; // key
pub(crate) const KEYBOARD: &str = "\u{e312}"; // keyboard
pub(crate) const LINK: &str = "\u{e250}"; // link
pub(crate) const LOCK: &str = "\u{e899}"; // lock
pub(crate) const LOCK_KEY: &str = "\u{e63f}"; // enhanced_encryption
pub(crate) const LOCK_OPEN: &str = "\u{e898}"; // lock_open
pub(crate) const MAGNIFYING_GLASS: &str = "\u{ef7a}"; // search
pub(crate) const PALETTE: &str = "\u{e40a}"; // palette
pub(crate) const PENCIL: &str = "\u{f097}"; // edit
pub(crate) const PUSH_PIN: &str = "\u{f10d}"; // push_pin
#[allow(dead_code)]
pub(crate) const POWER: &str = "\u{f8c7}"; // power_settings_new
pub(crate) const SHIELD_CHECK: &str = "\u{f013}"; // verified_user
pub(crate) const SLIDERS: &str = "\u{e429}"; // tune
pub(crate) const STACK: &str = "\u{f500}"; // stacks
pub(crate) const TERMINAL: &str = "\u{eb8e}"; // terminal
pub(crate) const TRASH: &str = "\u{e92e}"; // delete
pub(crate) const WARNING: &str = "\u{f083}"; // warning
pub(crate) const X: &str = "\u{e5cd}"; // close

/// Registers the subsetted Material Symbols Rounded fonts (outlined first as the default
/// fallback for inline icons, followed by filled for explicit active/selected states).
pub(crate) fn register_fonts(ctx: &egui::Context) {
    let make_insert = |name: &'static str, bytes: &'static [u8]| {
        let mut data = FontData::from_static(bytes);
        data.tweak.scale = 1.20;
        data.tweak.y_offset_factor = 0.0;
        FontInsert::new(
            name,
            data,
            vec![
                InsertFontFamily {
                    family: FontFamily::Proportional,
                    priority: FontPriority::Lowest,
                },
                InsertFontFamily {
                    family: FontFamily::Name(name.into()),
                    priority: FontPriority::Highest,
                },
            ],
        )
    };

    ctx.add_font(make_insert(FONT_FAMILY_OUTLINED, FONT_DATA_OUTLINED));
    ctx.add_font(make_insert(FONT_FAMILY, FONT_DATA_FILLED));
}

/// Returns a [`egui::RichText`] rendering `codepoint` with the outlined Material Symbols font.
pub(crate) fn outlined(codepoint: &'static str) -> egui::RichText {
    egui::RichText::new(codepoint).family(FontFamily::Name(FONT_FAMILY_OUTLINED.into()))
}

/// Icon-only buttons render glyphs at this size (egui's small-button text is tiny).
pub(crate) const BUTTON_ICON_SIZE: f32 = 14.0;

/// Multiplier applied to icons placed before label text so they match text visual weight.
const LABEL_ICON_SCALE: f32 = 1.15;

/// Returns an outlined icon [`egui::RichText`] sized for icon-only buttons.
pub(crate) fn button_icon(codepoint: &'static str) -> egui::RichText {
    outlined(codepoint).size(BUTTON_ICON_SIZE)
}

/// Builds an icon-and-label job for a button using that button's text size, with both
/// runs vertically centered and inheriting the button's enabled/hovered text color.
pub(crate) fn button_label_job(ui: &egui::Ui, codepoint: &str, text: &str) -> LayoutJob {
    // `Button::small()` changes button padding, not the text style: egui still uses
    // `TextStyle::Button` for both regular and small buttons.
    let text_font = ui.style().text_styles[&egui::TextStyle::Button].clone();
    let centered_format = |font_id| TextFormat {
        font_id,
        color: Color32::PLACEHOLDER,
        valign: egui::Align::Center,
        ..Default::default()
    };

    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        codepoint,
        0.0,
        centered_format(FontId::new(
            text_font.size * LABEL_ICON_SCALE,
            FontFamily::Name(FONT_FAMILY_OUTLINED.into()),
        )),
    );
    job.append(&format!(" {text}"), 0.0, centered_format(text_font));
    job
}

/// Builds a [`LayoutJob`] combining a Material icon (explicitly `filled` or `outlined`)
/// followed by a space and proportional label text, vertically centered.
pub(crate) fn label_job(
    codepoint: &str,
    filled: bool,
    text: &str,
    size: f32,
    color: Color32,
) -> LayoutJob {
    let icon_family = if filled {
        FontFamily::Name(FONT_FAMILY.into())
    } else {
        FontFamily::Name(FONT_FAMILY_OUTLINED.into())
    };
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        codepoint,
        0.0,
        TextFormat {
            font_id: FontId::new(size * LABEL_ICON_SCALE, icon_family),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job.append(
        &format!(" {text}"),
        0.0,
        TextFormat {
            font_id: FontId::new(size, FontFamily::Proportional),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_ICONS: &[(&str, &str)] = &[
        ("ARROWS_CLOCKWISE", ARROWS_CLOCKWISE),
        ("ARROW_LEFT", ARROW_LEFT),
        ("ARROW_SQUARE_OUT", ARROW_SQUARE_OUT),
        ("BRACKETS_CURLY", BRACKETS_CURLY),
        ("CHECK", CHECK),
        ("CLIPBOARD", CLIPBOARD),
        ("CLOCK_COUNTER_CLOCKWISE", CLOCK_COUNTER_CLOCKWISE),
        ("CODE", CODE),
        ("COPY", COPY),
        ("DATABASE", DATABASE),
        ("EYE", EYE),
        ("EYE_SLASH", EYE_SLASH),
        ("FILE_GENERIC", FILE_GENERIC),
        ("FILE_TEXT", FILE_TEXT),
        ("FOLDER", FOLDER),
        ("GEAR", GEAR),
        ("IMAGE", IMAGE),
        ("INFO", INFO),
        ("KEY", KEY),
        ("KEYBOARD", KEYBOARD),
        ("LINK", LINK),
        ("LOCK", LOCK),
        ("LOCK_KEY", LOCK_KEY),
        ("LOCK_OPEN", LOCK_OPEN),
        ("MAGNIFYING_GLASS", MAGNIFYING_GLASS),
        ("PALETTE", PALETTE),
        ("PENCIL", PENCIL),
        ("PUSH_PIN", PUSH_PIN),
        ("POWER", POWER),
        ("SHIELD_CHECK", SHIELD_CHECK),
        ("SLIDERS", SLIDERS),
        ("STACK", STACK),
        ("TERMINAL", TERMINAL),
        ("TRASH", TRASH),
        ("WARNING", WARNING),
        ("X", X),
    ];

    #[test]
    fn test_subset_fonts_register_and_icons_are_single_codepoints() {
        let ctx = egui::Context::default();
        register_fonts(&ctx);

        for &(name, cp) in ALL_ICONS {
            let mut chars = cp.chars();
            let ch = chars
                .next()
                .unwrap_or_else(|| panic!("{name} must not be empty"));
            assert!(
                chars.next().is_none(),
                "{name} must be a single Unicode scalar"
            );
            assert!(
                ('\u{e000}'..='\u{f8ff}').contains(&ch),
                "{name} (U+{:04X}) must be in the BMP Private Use Area",
                u32::from(ch)
            );
        }
    }
}
