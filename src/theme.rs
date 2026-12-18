//! Platform-adaptive UI theme providing native macOS Apple HIG styling,
//! Windows 11 Fluent styling, and Linux Adwaita styling in both Dark and Light modes.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Shadow, Stroke,
};

/// Applies the platform-adaptive theme visuals (Dark or Light) to the egui context.
pub(crate) fn setup_theme(ctx: &egui::Context, is_dark: bool) {
    refresh_os_accent_color();
    let mut visuals = if is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    // Window & Panel backgrounds
    visuals.panel_fill = panel_background(is_dark);
    visuals.window_fill = panel_background(is_dark);
    visuals.window_corner_radius = card_rounding();
    visuals.override_text_color = Some(text_primary(is_dark));

    // Base widget frames
    visuals.widgets.noninteractive.bg_fill = card_fill(is_dark, false);
    visuals.widgets.noninteractive.bg_stroke = card_stroke(is_dark, false);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text_primary(is_dark));
    visuals.widgets.noninteractive.corner_radius = card_rounding();

    visuals.widgets.inactive.bg_fill = button_inactive_fill(is_dark);
    visuals.widgets.inactive.bg_stroke = Stroke::new(
        1.0_f32,
        if is_dark {
            Color32::from_rgb(70, 70, 75)
        } else {
            Color32::from_rgb(209, 209, 214)
        },
    );
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, text_primary(is_dark));
    visuals.widgets.inactive.corner_radius = button_rounding();

    visuals.widgets.hovered.bg_fill = button_hover_fill(is_dark);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent_color(is_dark));
    visuals.widgets.hovered.fg_stroke = Stroke::new(
        1.5_f32,
        if is_dark {
            Color32::WHITE
        } else {
            Color32::from_rgb(10, 10, 12)
        },
    );
    visuals.widgets.hovered.corner_radius = button_rounding();

    visuals.widgets.active.bg_fill = accent_color(is_dark);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent_color(is_dark));
    visuals.widgets.active.fg_stroke = Stroke::new(2.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = button_rounding();

    // Selection visuals
    visuals.selection.bg_fill = selection_fill(is_dark);
    visuals.selection.stroke = selection_stroke(is_dark);

    // High-contrast semantic indicators
    visuals.hyperlink_color = link_color(is_dark);
    visuals.warn_fg_color = warning_color(is_dark);
    visuals.error_fg_color = danger_button_fill();
    visuals.code.bg_color = code_canvas_bg(is_dark);

    // Tune glyph rasterization for crisp stems on standard-DPI (96-DPI / 1440p) monitors:
    // - Keep TrueType hinting enabled
    // - Disable horizontal sub-pixel binning on Windows so stems snap cleanly to pixels
    // - Apply modest stem-darkening gamma in Light mode so dark-on-light text isn't washed out
    visuals.text_options.font_hinting = true;
    visuals.text_options.subpixel_binning = !crate::platform::prefer_pixel_snapped_text();
    visuals.text_options.color_transfer_function = if is_dark {
        egui::epaint::FontColorTransferFunction::DARK_MODE_DEFAULT
    } else {
        egui::epaint::FontColorTransferFunction::Gamma(0.68)
    };

    ctx.set_visuals(visuals);
}

/// Summary of system fonts loaded during startup, used for diagnostics logging.
#[derive(Debug)]
pub(crate) struct LoadedFontsSummary {
    pub(crate) primary: Option<std::path::PathBuf>,
    pub(crate) monospace: Option<std::path::PathBuf>,
    pub(crate) scale: f32,
    pub(crate) fallbacks: Vec<std::path::PathBuf>,
}

/// Bundled Inter Medium (weight 500, SIL OFL 1.1) Latin/Greek/symbols subset for crisp
/// screen rendering on standard-DPI displays.
const INTER_MEDIUM_FONT: &[u8] = include_bytes!("../assets/fonts/Inter-Medium.otf");

/// Reloads native/bundled UI fonts and Material Symbols icons atomically into `ctx`.
pub(crate) fn reload_fonts(
    ctx: &egui::Context,
    font_family: crate::settings::AppFontFamily,
    prefer_semibold: bool,
) -> LoadedFontsSummary {
    let mut fonts = FontDefinitions::default();
    let summary = setup_fonts(&mut fonts, font_family, prefer_semibold);
    crate::icons::insert_into_definitions(&mut fonts);
    ctx.set_fonts(fonts);
    summary
}

/// Probes for native system UI and monospace fonts (San Francisco / SF Mono on macOS,
/// Segoe UI / Cascadia Mono / Consolas on Windows, `DejaVu` Sans / `JetBrains` Mono on Linux)
/// and registers them into `FontDefinitions`, along with optional bundled `Inter Medium`,
/// Windows `Tahoma`, and platform symbol/emoji fallbacks, while keeping Material Symbols intact.
pub(crate) fn setup_fonts(
    fonts: &mut FontDefinitions,
    font_family: crate::settings::AppFontFamily,
    prefer_semibold: bool,
) -> LoadedFontsSummary {
    let scale = crate::platform::system_font_scale();
    let (primary, proportional_insert_idx) =
        register_primary_font(fonts, scale, font_family, prefer_semibold);
    let monospace = register_mono_font(fonts, scale);
    let fallbacks = register_symbol_fallback_fonts(fonts, scale, proportional_insert_idx);

    LoadedFontsSummary {
        primary,
        monospace,
        scale,
        fallbacks,
    }
}

fn read_first_existing_font(
    candidates: impl IntoIterator<Item = std::path::PathBuf>,
) -> Option<(std::path::PathBuf, Vec<u8>)> {
    candidates
        .into_iter()
        .filter(|path| path.exists())
        .find_map(|path| std::fs::read(&path).ok().map(|bytes| (path, bytes)))
}

fn insert_proportional_font(
    fonts: &mut FontDefinitions,
    name: String,
    mut font_data: FontData,
    scale: f32,
    at_index: usize,
) -> usize {
    font_data.tweak.scale = scale;
    fonts.font_data.insert(name.clone(), font_data.into());
    let next_idx = fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .map_or(at_index, |family| {
            let pos = at_index.min(family.len());
            family.insert(pos, name.clone());
            pos + 1
        });
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.push(name);
    }
    next_idx
}

fn register_primary_font(
    fonts: &mut FontDefinitions,
    scale: f32,
    font_family: crate::settings::AppFontFamily,
    prefer_semibold: bool,
) -> (Option<std::path::PathBuf>, usize) {
    match font_family {
        crate::settings::AppFontFamily::InterMedium => {
            let mut idx = insert_proportional_font(
                fonts,
                "inter_medium".to_owned(),
                FontData::from_static(INTER_MEDIUM_FONT),
                1.0,
                0,
            );
            // Keep the system UI font directly behind Inter Medium as a fallback for non-Latin scripts.
            if let Some((_, bytes)) =
                read_first_existing_font(crate::platform::system_font_candidates_for_weight(false))
            {
                idx = insert_proportional_font(
                    fonts,
                    "system_ui_fallback".to_owned(),
                    FontData::from_owned(bytes),
                    scale,
                    idx,
                );
            }
            (
                Some(std::path::PathBuf::from("bundled:Inter-Medium.otf")),
                idx,
            )
        }
        crate::settings::AppFontFamily::Tahoma => {
            if let Some((path, bytes)) =
                read_first_existing_font(crate::platform::system_tahoma_font_candidates())
            {
                let idx = insert_proportional_font(
                    fonts,
                    "system_tahoma".to_owned(),
                    FontData::from_owned(bytes),
                    1.0,
                    0,
                );
                return (Some(path), idx);
            }
            register_system_ui_font(fonts, scale, prefer_semibold)
        }
        crate::settings::AppFontFamily::System => {
            register_system_ui_font(fonts, scale, prefer_semibold)
        }
    }
}

fn register_system_ui_font(
    fonts: &mut FontDefinitions,
    scale: f32,
    prefer_semibold: bool,
) -> (Option<std::path::PathBuf>, usize) {
    let Some((path, bytes)) = read_first_existing_font(
        crate::platform::system_font_candidates_for_weight(prefer_semibold),
    ) else {
        return (None, 0);
    };
    let idx = insert_proportional_font(
        fonts,
        "system_ui".to_owned(),
        FontData::from_owned(bytes),
        scale,
        0,
    );
    (Some(path), idx)
}

fn register_mono_font(fonts: &mut FontDefinitions, scale: f32) -> Option<std::path::PathBuf> {
    let (path, bytes) = read_first_existing_font(crate::platform::system_mono_font_candidates())?;
    let font_name = "system_mono".to_owned();
    let mut font_data = FontData::from_owned(bytes);
    font_data.tweak.scale = scale;
    fonts.font_data.insert(font_name.clone(), font_data.into());
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, font_name);
    }
    Some(path)
}

fn register_symbol_fallback_fonts(
    fonts: &mut FontDefinitions,
    scale: f32,
    mut proportional_insert_idx: usize,
) -> Vec<std::path::PathBuf> {
    let mut fallbacks = Vec::new();
    for (idx, path) in crate::platform::system_symbol_font_candidates()
        .into_iter()
        .enumerate()
    {
        let Some(bytes) = path.exists().then(|| std::fs::read(&path).ok()).flatten() else {
            continue;
        };
        let font_name = format!("system_symbol_{idx}");
        let mut font_data = FontData::from_owned(bytes);
        font_data.tweak.scale = scale;
        fonts.font_data.insert(font_name.clone(), font_data.into());
        if let Some(family) = fonts.families.get_mut(&FontFamily::Proportional) {
            let pos = proportional_insert_idx.min(family.len());
            family.insert(pos, font_name.clone());
            proportional_insert_idx += 1;
        }
        if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
            mono.push(font_name);
        }
        fallbacks.push(path);
    }
    fallbacks
}

// ---------------------------------------------------------------------------
// Platform-Adaptive Color Palette (Dark & Light)
// ---------------------------------------------------------------------------

use crate::platform::platform_select;

const fn themed_platform_color(
    is_dark: bool,
    dark: (Color32, Color32, Color32),
    light: (Color32, Color32, Color32),
) -> Color32 {
    let palette = if is_dark { dark } else { light };
    platform_select(palette.0, palette.1, palette.2)
}

/// Primary window and panel background color.
#[must_use]
pub(crate) const fn panel_background(is_dark: bool) -> Color32 {
    themed_platform_color(
        is_dark,
        (
            Color32::from_rgb(30, 30, 30),
            Color32::from_rgb(32, 32, 32),
            Color32::from_rgb(36, 36, 36),
        ),
        (
            Color32::from_rgb(242, 242, 247), // Apple System Grouped Background Light (#F2F2F7)
            Color32::from_rgb(243, 243, 243), // Windows 11 Light Background (#F3F3F3)
            Color32::from_rgb(246, 246, 246),
        ),
    )
}

/// Background fill for item cards.
#[must_use]
pub(crate) const fn card_fill(is_dark: bool, is_selected: bool) -> Color32 {
    if is_selected {
        themed_platform_color(
            is_dark,
            (
                Color32::from_rgb(30, 58, 95),
                Color32::from_rgb(29, 54, 74),
                Color32::from_rgb(31, 56, 88),
            ),
            (
                // Soft Apple blue selection in light mode (#E5F0FF)
                Color32::from_rgb(229, 240, 255),
                Color32::from_rgb(232, 242, 251),
                Color32::from_rgb(228, 240, 255),
            ),
        )
    } else if is_dark {
        platform_select(
            Color32::from_rgb(40, 40, 43),
            Color32::from_rgb(43, 43, 43),
            Color32::from_rgb(46, 46, 48),
        )
    } else {
        // Pure crisp white card in light mode (#FFFFFF)
        Color32::WHITE
    }
}

/// Border stroke for item cards.
#[must_use]
pub(crate) fn card_stroke(is_dark: bool, is_selected: bool) -> Stroke {
    if is_selected {
        Stroke::new(1.5_f32, accent_color(is_dark))
    } else {
        Stroke::new(
            1.0_f32,
            themed_platform_color(
                is_dark,
                (
                    Color32::from_rgb(72, 72, 78),
                    Color32::from_rgb(64, 64, 68),
                    Color32::from_rgb(72, 72, 78),
                ),
                (
                    Color32::from_rgb(210, 210, 218),
                    Color32::from_rgb(218, 218, 222),
                    Color32::from_rgb(210, 210, 218),
                ),
            ),
        )
    }
}

/// Ambient elevation drop shadow for clipboard item cards.
/// Selected cards receive an elevated shadow to provide visual focus and depth,
/// while unselected cards remain flush.
#[must_use]
pub(crate) const fn card_shadow(is_dark: bool, is_selected: bool) -> Shadow {
    if is_selected {
        Shadow {
            offset: [0, 2],
            blur: 10,
            spread: 0,
            color: if is_dark {
                Color32::from_black_alpha(70)
            } else {
                Color32::from_black_alpha(28)
            },
        }
    } else {
        Shadow::NONE
    }
}

/// Unselected card container frame using the shared surface, border, shadow, and rounding tokens.
pub(crate) fn card_frame(is_dark: bool) -> egui::Frame {
    egui::Frame::new()
        .corner_radius(card_rounding())
        .fill(card_fill(is_dark, false))
        .stroke(card_stroke(is_dark, false))
        .shadow(card_shadow(is_dark, false))
}

/// Luminous brand accent color stops (Electric Cyan -> Electric Indigo -> Soft Violet).
#[must_use]
pub(crate) const fn brand_accent_stops(is_dark: bool) -> [Color32; 3] {
    if is_dark {
        [
            Color32::from_rgb(34, 211, 238),  // Electric Cyan (#22D3EE)
            Color32::from_rgb(99, 102, 241),  // Electric Indigo (#6366F1)
            Color32::from_rgb(129, 140, 248), // Soft Violet (#818CF8)
        ]
    } else {
        [
            Color32::from_rgb(8, 145, 178),  // Deep Cyan (#0891B2)
            Color32::from_rgb(79, 70, 229),  // Vibrant Indigo (#4F46E5)
            Color32::from_rgb(109, 40, 217), // Deep Violet (#6D28D9)
        ]
    }
}

/// Paints a subtle, luminous horizontal gradient accent line along the top of a rectangle.
/// Represents `CipherClipboard`'s brand signature: cryptographic vault protection meets electric speed.
#[allow(
    clippy::cast_possible_truncation,
    reason = "u32::from(c.r()) * pct / 100 is bounded by the original u8 range 0..=255"
)]
pub(crate) fn paint_brand_top_accent(painter: &egui::Painter, rect: egui::Rect, is_dark: bool) {
    let height = 2.0_f32;
    if rect.width() <= 0.0 {
        return;
    }
    let accent_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), height));

    let [c_start, c_mid, _] = brand_accent_stops(is_dark);
    let pct = if is_dark { 85_u32 } else { 70_u32 };
    let apply_alpha = |c: Color32| -> Color32 {
        Color32::from_rgba_premultiplied(
            ((u32::from(c.r()) * pct) / 100) as u8,
            ((u32::from(c.g()) * pct) / 100) as u8,
            ((u32::from(c.b()) * pct) / 100) as u8,
            ((255_u32 * pct) / 100) as u8,
        )
    };

    let half_w = accent_rect.width() / 2.0;
    let left_rect = egui::Rect::from_min_size(accent_rect.min, egui::vec2(half_w, height));
    let right_rect = egui::Rect::from_min_size(
        accent_rect.min + egui::vec2(half_w, 0.0),
        egui::vec2(half_w, height),
    );

    // Left half: Transparent -> Cyan
    let left_mesh = egui::Mesh {
        indices: vec![0, 1, 2, 0, 2, 3],
        vertices: vec![
            egui::epaint::Vertex::untextured(left_rect.left_top(), Color32::TRANSPARENT),
            egui::epaint::Vertex::untextured(left_rect.right_top(), apply_alpha(c_start)),
            egui::epaint::Vertex::untextured(left_rect.right_bottom(), apply_alpha(c_start)),
            egui::epaint::Vertex::untextured(left_rect.left_bottom(), Color32::TRANSPARENT),
        ],
        texture_id: egui::TextureId::default(),
    };

    // Right half: Cyan -> Indigo/Transparent
    let right_mesh = egui::Mesh {
        indices: vec![0, 1, 2, 0, 2, 3],
        vertices: vec![
            egui::epaint::Vertex::untextured(right_rect.left_top(), apply_alpha(c_mid)),
            egui::epaint::Vertex::untextured(right_rect.right_top(), Color32::TRANSPARENT),
            egui::epaint::Vertex::untextured(right_rect.right_bottom(), Color32::TRANSPARENT),
            egui::epaint::Vertex::untextured(right_rect.left_bottom(), apply_alpha(c_mid)),
        ],
        texture_id: egui::TextureId::default(),
    };

    painter.add(left_mesh);
    painter.add(right_mesh);
}

/// Selection background fill for egui visuals.
/// Text and widget selection background fill for egui visuals.
#[must_use]
pub(crate) const fn selection_fill(is_dark: bool) -> Color32 {
    themed_platform_color(
        is_dark,
        (
            Color32::from_rgb(24, 92, 178),
            Color32::from_rgb(0, 90, 165),
            Color32::from_rgb(28, 92, 168),
        ),
        (
            Color32::from_rgb(179, 215, 255),
            Color32::from_rgb(176, 216, 252),
            Color32::from_rgb(180, 214, 248),
        ),
    )
}

/// Background fill for slider rails, kept distinct from card and button fills so the
/// draggable track stays visible in both themes.
#[must_use]
pub(crate) const fn slider_rail_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(72, 72, 78)
    } else {
        Color32::from_rgb(226, 226, 231)
    }
}

/// Styles the current `Ui` so a slider shows a visible rail, a contrasting handle, and
/// an accent trailing fill from the rail start to the handle.
pub(crate) fn style_slider(ui: &mut egui::Ui, is_dark: bool) {
    let visuals = ui.visuals_mut();
    visuals.slider_trailing_fill = true;
    visuals.widgets.inactive.bg_fill = slider_rail_fill(is_dark);
    visuals.widgets.inactive.bg_stroke = Stroke::new(
        1.0_f32,
        if is_dark {
            Color32::from_rgb(174, 174, 178)
        } else {
            Color32::from_rgb(142, 142, 147)
        },
    );
    visuals.widgets.inactive.fg_stroke = Stroke::new(
        1.0_f32,
        if is_dark {
            Color32::from_rgb(206, 206, 210)
        } else {
            Color32::from_rgb(110, 110, 115)
        },
    );
}

/// Selection foreground stroke for egui visuals (also used as selected text color in `TextEdit`).
#[must_use]
pub(crate) const fn selection_stroke(is_dark: bool) -> Stroke {
    let color = if is_dark {
        Color32::WHITE
    } else {
        Color32::from_rgb(10, 10, 12)
    };
    Stroke {
        width: 1.5_f32,
        color,
    }
}

/// Lock-free cache for the live OS accent color (`0` = none/unavailable,
/// `0xFF00_0000 | (r << 16) | (g << 8) | b` = cached sRGB accent).
static CACHED_OS_ACCENT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Refreshes the cached live OS accent color from the platform backend.
pub(crate) fn refresh_os_accent_color() {
    let packed = crate::platform::system_accent_color().map_or(0, |(r, g, b)| {
        0xFF00_0000 | (u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)
    });
    CACHED_OS_ACCENT.store(packed, std::sync::atomic::Ordering::Relaxed);
}

#[allow(
    clippy::cast_possible_truncation,
    reason = "each component is masked with & 0xFF, bounding it to 0..=255 before u8 cast"
)]
fn cached_os_accent_rgb() -> Option<(u8, u8, u8)> {
    let packed = CACHED_OS_ACCENT.load(std::sync::atomic::Ordering::Relaxed);
    if packed == 0 {
        None
    } else {
        Some((
            ((packed >> 16) & 0xFF) as u8,
            ((packed >> 8) & 0xFF) as u8,
            (packed & 0xFF) as u8,
        ))
    }
}

/// Adapts a raw OS accent color so it satisfies WCAG AA contrast (`>= 4.5:1`)
/// against our active card/panel surface in both Dark and Light modes.
#[must_use]
fn adapt_os_accent_color(rgb: (u8, u8, u8), is_dark: bool) -> Color32 {
    let raw = Color32::from_rgb(rgb.0, rgb.1, rgb.2);
    let surface = card_fill(is_dark, false);
    ensure_contrast(raw, surface, 4.5_f32)
}

/// Fallback platform-native accent color when the OS does not expose a live accent color.
#[must_use]
const fn default_accent_color(is_dark: bool) -> Color32 {
    themed_platform_color(
        is_dark,
        (
            Color32::from_rgb(10, 132, 255),
            Color32::from_rgb(0, 120, 212),
            Color32::from_rgb(53, 132, 228),
        ),
        (
            Color32::from_rgb(0, 122, 255),
            Color32::from_rgb(0, 103, 184),
            Color32::from_rgb(40, 110, 200),
        ),
    )
}

/// Primary accent color (uses the live OS accent color clamped to WCAG AA contrast when available,
/// falling back to the platform-native default).
#[must_use]
pub(crate) fn accent_color(is_dark: bool) -> Color32 {
    cached_os_accent_rgb().map_or_else(
        || default_accent_color(is_dark),
        |rgb| adapt_os_accent_color(rgb, is_dark),
    )
}

/// Search box background color (Spotlight-style on macOS, Fluent on Windows).
#[must_use]
pub(crate) const fn search_bg(is_dark: bool) -> Color32 {
    themed_platform_color(
        is_dark,
        (
            Color32::from_rgb(34, 34, 36),
            Color32::from_rgb(45, 45, 45),
            Color32::from_rgb(42, 42, 44),
        ),
        (
            Color32::from_rgb(227, 227, 232), // Apple Spotlight light input fill (#E3E3E8)
            Color32::from_rgb(238, 238, 238),
            Color32::from_rgb(234, 234, 238),
        ),
    )
}

/// Search box border stroke.
#[must_use]
pub(crate) fn search_stroke(is_dark: bool, is_focused: bool) -> Stroke {
    if is_focused {
        Stroke::new(1.5_f32, accent_color(is_dark))
    } else if is_dark {
        Stroke::new(1.0_f32, Color32::from_rgb(72, 72, 78))
    } else {
        Stroke::new(1.0_f32, Color32::from_rgb(195, 195, 205))
    }
}

/// Shared search box container frame (callers supply their own inner margin).
pub(crate) fn search_frame(is_dark: bool, is_focused: bool) -> egui::Frame {
    egui::Frame::new()
        .corner_radius(search_rounding())
        .fill(search_bg(is_dark))
        .stroke(search_stroke(is_dark, is_focused))
}

/// Button background when inactive.
#[must_use]
pub(crate) const fn button_inactive_fill(is_dark: bool) -> Color32 {
    if is_dark {
        platform_select(
            Color32::from_rgb(46, 46, 50),
            Color32::from_rgb(45, 45, 45),
            Color32::from_rgb(48, 48, 50),
        )
    } else {
        Color32::WHITE
    }
}

/// Button background when hovered.
#[must_use]
pub(crate) const fn button_hover_fill(is_dark: bool) -> Color32 {
    if is_dark {
        platform_select(
            Color32::from_rgb(64, 64, 70),
            Color32::from_rgb(56, 56, 56),
            Color32::from_rgb(58, 58, 60),
        )
    } else {
        Color32::from_rgb(240, 240, 244)
    }
}

/// Primary high-contrast text color (WCAG AAA compliant: >= 12.0:1 contrast).
#[must_use]
pub(crate) const fn text_primary(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(245, 245, 248)
    } else {
        Color32::from_rgb(28, 28, 30)
    }
}

/// Secondary metadata, hints, and timestamp text color (WCAG AAA compliant: >= 7.0:1 contrast).
#[must_use]
pub(crate) const fn text_secondary(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(182, 182, 190)
    } else {
        Color32::from_rgb(64, 64, 72)
    }
}

/// Monospace content preview text color (WCAG AAA compliant: >= 11.0:1 contrast).
#[must_use]
#[allow(dead_code)]
pub(crate) const fn text_preview(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(235, 235, 240)
    } else {
        Color32::from_rgb(32, 32, 34)
    }
}

/// High-contrast success message color (WCAG AA compliant: >= 5.0:1 contrast).
#[must_use]
pub(crate) const fn success_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(52, 199, 89)
    } else {
        Color32::from_rgb(20, 125, 55)
    }
}

/// High-contrast warning message color (WCAG AA compliant: >= 5.0:1 contrast).
#[must_use]
pub(crate) const fn warning_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(255, 159, 10)
    } else {
        Color32::from_rgb(160, 65, 0)
    }
}

/// High-contrast error message color for failure toasts.
#[must_use]
pub(crate) const fn error_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(255, 110, 110)
    } else {
        Color32::from_rgb(180, 25, 25)
    }
}

/// Destructive/danger button fill color.
#[must_use]
pub(crate) const fn danger_button_fill() -> Color32 {
    Color32::from_rgb(220, 53, 69)
}

/// Success toast background color.
#[must_use]
pub(crate) const fn toast_success_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_premultiplied(18, 48, 28, 180)
    } else {
        Color32::from_rgba_premultiplied(235, 250, 240, 230)
    }
}

/// Warning toast background color.
#[must_use]
pub(crate) const fn toast_warning_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_premultiplied(48, 38, 18, 180)
    } else {
        Color32::from_rgba_premultiplied(254, 248, 235, 230)
    }
}

/// Error toast background color.
#[must_use]
pub(crate) const fn toast_error_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_premultiplied(48, 18, 20, 180)
    } else {
        Color32::from_rgba_premultiplied(254, 235, 238, 230)
    }
}

/// Password strength indicator: weak.
#[must_use]
pub(crate) const fn strength_weak_color() -> Color32 {
    Color32::from_rgb(220, 68, 55)
}

/// Password strength indicator: fair.
#[must_use]
pub(crate) const fn strength_fair_color() -> Color32 {
    Color32::from_rgb(230, 159, 0)
}

/// Password strength indicator: strong.
#[must_use]
pub(crate) const fn strength_strong_color() -> Color32 {
    Color32::from_rgb(46, 160, 67)
}

/// Password strength indicator: very strong.
#[must_use]
pub(crate) const fn strength_very_strong_color() -> Color32 {
    Color32::from_rgb(16, 185, 129)
}

/// Fill for the stat copy pill.
#[must_use]
pub(crate) fn stat_pill_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_unmultiplied(16, 185, 129, 24)
    } else {
        Color32::from_rgba_unmultiplied(5, 150, 105, 18)
    }
}

/// Border color for the stat copy pill.
#[must_use]
pub(crate) fn stat_pill_stroke(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_unmultiplied(52, 211, 153, 60)
    } else {
        Color32::from_rgba_unmultiplied(5, 150, 105, 55)
    }
}

/// Value text color for the stat copy pill.
#[must_use]
pub(crate) const fn stat_pill_value_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(110, 231, 183)
    } else {
        Color32::from_rgb(4, 120, 87)
    }
}

/// Sunken canvas fill for code snippets and monospace output cards.
#[must_use]
pub(crate) const fn code_card_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(20, 21, 26)
    } else {
        Color32::from_rgb(243, 244, 248)
    }
}

/// Syntax-highlighting canvas background used for contrast clamping.
#[must_use]
pub(crate) const fn code_canvas_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(26, 27, 34)
    } else {
        Color32::from_rgb(244, 244, 247)
    }
}

/// Border stroke for the code card canvas.
#[must_use]
pub(crate) fn code_card_stroke(is_dark: bool) -> Stroke {
    Stroke::new(
        1.0_f32,
        if is_dark {
            Color32::from_rgb(45, 48, 58)
        } else {
            Color32::from_rgb(218, 220, 228)
        },
    )
}

/// Divider color between a code card header and its content.
#[must_use]
pub(crate) const fn code_card_separator_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(38, 40, 48)
    } else {
        Color32::from_rgb(228, 230, 236)
    }
}

/// Decorative window-control dot color: close.
#[must_use]
pub(crate) const fn window_control_close_color() -> Color32 {
    Color32::from_rgb(255, 95, 86)
}

/// Decorative window-control dot color: minimize.
#[must_use]
pub(crate) const fn window_control_minimize_color() -> Color32 {
    Color32::from_rgb(255, 189, 46)
}

/// Decorative window-control dot color: zoom.
#[must_use]
pub(crate) const fn window_control_zoom_color() -> Color32 {
    Color32::from_rgb(39, 201, 63)
}

/// Background for the Quick Look code preview.
#[must_use]
pub(crate) const fn quick_look_code_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(24, 25, 32)
    } else {
        Color32::from_rgb(244, 244, 248)
    }
}

/// Header row background for the Quick Look table preview.
#[must_use]
pub(crate) const fn quick_look_table_header_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(34, 42, 54)
    } else {
        Color32::from_rgb(232, 238, 248)
    }
}

/// Body background for the Quick Look table preview.
#[must_use]
pub(crate) const fn quick_look_table_bg(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(26, 27, 32)
    } else {
        Color32::WHITE
    }
}

/// Foreground/background palette for invisible-character markers in previews.
/// Returns `(subtle_fg, warn_text, warn_fill)`.
#[must_use]
pub(crate) const fn invisible_chars_palette(is_dark: bool) -> (Color32, Color32, Color32) {
    if is_dark {
        (
            Color32::from_rgb(138, 152, 174),
            Color32::from_rgb(255, 196, 92),
            Color32::from_rgb(66, 48, 18),
        )
    } else {
        (
            Color32::from_rgb(96, 108, 126),
            Color32::from_rgb(148, 66, 0),
            Color32::from_rgb(255, 238, 204),
        )
    }
}

/// Base fill for the color-swatch transparency checkerboard.
#[must_use]
pub(crate) const fn color_swatch_checker_base() -> Color32 {
    Color32::from_gray(245)
}

/// Cell accent for the color-swatch transparency checkerboard.
#[must_use]
pub(crate) const fn color_swatch_checker_cell() -> Color32 {
    Color32::from_gray(190)
}

/// Fill for the empty-state icon halo.
#[must_use]
pub(crate) const fn empty_state_halo_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgba_premultiplied(35, 45, 65, 120)
    } else {
        Color32::from_rgba_premultiplied(225, 238, 255, 200)
    }
}

/// Background fill for the settings sidebar.
#[must_use]
pub(crate) const fn sidebar_background(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(26, 26, 29)
    } else {
        Color32::from_rgb(235, 235, 242)
    }
}

/// Off-state fill for toggle switches.
#[must_use]
pub(crate) const fn toggle_off_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(66, 66, 72)
    } else {
        Color32::from_rgb(198, 198, 206)
    }
}

/// Fill for keyboard shortcut keycap pills.
#[must_use]
pub(crate) const fn keycap_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(56, 56, 62)
    } else {
        Color32::from_rgb(236, 236, 241)
    }
}

/// Foreground text color drawn on top of the brand accent fill.
#[must_use]
pub(crate) const fn on_accent_text(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(12, 16, 22)
    } else {
        Color32::WHITE
    }
}

/// Sunken background fill for the workbench image preview stage.
#[must_use]
pub(crate) const fn preview_stage_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(20, 20, 24)
    } else {
        Color32::from_rgb(238, 240, 245)
    }
}

/// Syntax palette for in-tree DAX / Power Query highlighting.
#[derive(Clone, Copy)]
pub(crate) struct PowerBiSyntaxColors {
    pub(crate) plain: Color32,
    pub(crate) comment: Color32,
    pub(crate) string: Color32,
    pub(crate) keyword: Color32,
    pub(crate) function: Color32,
    pub(crate) reference: Color32,
    pub(crate) number: Color32,
}

/// Returns the DAX / Power Query syntax palette for the active theme.
#[must_use]
pub(crate) const fn powerbi_syntax_colors(is_dark: bool) -> PowerBiSyntaxColors {
    if is_dark {
        PowerBiSyntaxColors {
            plain: Color32::from_rgb(220, 224, 234),
            comment: Color32::from_rgb(132, 144, 162),
            string: Color32::from_rgb(152, 209, 128),
            keyword: Color32::from_rgb(198, 134, 232),
            function: Color32::from_rgb(112, 184, 255),
            reference: Color32::from_rgb(240, 198, 116),
            number: Color32::from_rgb(242, 160, 110),
        }
    } else {
        PowerBiSyntaxColors {
            plain: Color32::from_rgb(36, 41, 47),
            comment: Color32::from_rgb(92, 102, 114),
            string: Color32::from_rgb(18, 112, 54),
            keyword: Color32::from_rgb(138, 42, 178),
            function: Color32::from_rgb(10, 92, 186),
            reference: Color32::from_rgb(156, 86, 8),
            number: Color32::from_rgb(174, 72, 18),
        }
    }
}

/// High-contrast interactive URL link color (WCAG AA compliant: >= 5.5:1 contrast).
#[must_use]
pub(crate) const fn link_color(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(100, 181, 246)
    } else {
        Color32::from_rgb(0, 102, 204)
    }
}

/// High-contrast `(foreground, background)` pair for highlighting search matches in history cards
/// (WCAG AAA compliant: >= 7.0:1 contrast in both Dark and Light modes).
#[must_use]
pub(crate) const fn search_highlight_colors(is_dark: bool) -> (Color32, Color32) {
    if is_dark {
        (
            Color32::from_rgb(20, 20, 24),
            Color32::from_rgb(235, 194, 82),
        )
    } else {
        (
            Color32::from_rgb(24, 24, 28),
            Color32::from_rgb(255, 232, 130),
        )
    }
}

/// Stroke color for bottom status bar.
#[must_use]
pub(crate) const fn bottom_panel_stroke(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(58, 58, 62)
    } else {
        Color32::from_rgb(218, 218, 224)
    }
}

/// Computes the sRGB relative luminance of a color according to WCAG 2.1 specifications.
#[must_use]
pub(crate) fn relative_luminance(c: Color32) -> f32 {
    let channel = |v: u8| -> f32 {
        let s = f32::from(v) / 255.0_f32;
        if s <= 0.04045_f32 {
            s / 12.92_f32
        } else {
            ((s + 0.055_f32) / 1.055_f32).powf(2.4_f32)
        }
    };
    0.2126_f32.mul_add(
        channel(c.r()),
        0.7152_f32.mul_add(channel(c.g()), 0.0722_f32 * channel(c.b())),
    )
}

/// Computes the WCAG 2.1 contrast ratio between two colors (ranging from 1.0 to 21.0).
#[must_use]
pub(crate) fn contrast_ratio(c1: Color32, c2: Color32) -> f32 {
    let l1 = relative_luminance(c1);
    let l2 = relative_luminance(c2);
    let (lighter, darker) = if l1 >= l2 { (l1, l2) } else { (l2, l1) };
    (lighter + 0.05_f32) / (darker + 0.05_f32)
}

/// Clamps token colors to guarantee minimum WCAG contrast ratio (>= `min_contrast`) against background.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::suboptimal_flops
)]
pub(crate) fn ensure_contrast(mut fg: Color32, bg: Color32, min_contrast: f32) -> Color32 {
    let mut ratio = contrast_ratio(fg, bg);
    if ratio >= min_contrast {
        return fg;
    }

    let bg_lum = relative_luminance(bg);
    let is_bg_light = bg_lum > 0.5_f32;

    for _ in 0..20 {
        if ratio >= min_contrast {
            break;
        }
        if is_bg_light {
            fg = Color32::from_rgb(
                (f32::from(fg.r()) * 0.88_f32) as u8,
                (f32::from(fg.g()) * 0.88_f32) as u8,
                (f32::from(fg.b()) * 0.88_f32) as u8,
            );
        } else {
            fg = Color32::from_rgb(
                ((f32::from(fg.r()) * 1.12_f32 + 10.0_f32).min(255.0_f32)) as u8,
                ((f32::from(fg.g()) * 1.12_f32 + 10.0_f32).min(255.0_f32)) as u8,
                ((f32::from(fg.b()) * 1.12_f32 + 10.0_f32).min(255.0_f32)) as u8,
            );
        }
        ratio = contrast_ratio(fg, bg);
    }
    fg
}

// ---------------------------------------------------------------------------
// Platform-Adaptive Geometry & Rounding
// ---------------------------------------------------------------------------

/// Corner rounding for clipboard item cards.
#[must_use]
pub(crate) const fn card_rounding() -> CornerRadius {
    CornerRadius::same(platform_select(10, 6, 8))
}

/// Corner rounding for search bars.
#[must_use]
pub(crate) const fn search_rounding() -> CornerRadius {
    CornerRadius::same(platform_select(8, 4, 6))
}

/// Corner rounding for standard buttons.
#[must_use]
pub(crate) const fn button_rounding() -> CornerRadius {
    CornerRadius::same(platform_select(6, 4, 6))
}

/// Corner rounding for pills and badges.
#[must_use]
pub(crate) const fn pill_rounding() -> CornerRadius {
    CornerRadius::same(platform_select(12, 4, 8))
}

/// Left padding for the top header row on macOS to avoid traffic lights.
#[must_use]
pub(crate) const fn header_left_padding() -> f32 {
    platform_select(68.0_f32, 0.0_f32, 0.0_f32)
}

/// Whether the in-app header should render a compact icon-only title (Windows already
/// displays the app name in the native window title bar).
#[must_use]
pub(crate) const fn use_compact_header_icon() -> bool {
    platform_select(false, true, false)
}

/// Top space for the main header panel.
#[must_use]
pub(crate) const fn top_padding() -> f32 {
    platform_select(10.0_f32, 6.0_f32, 6.0_f32)
}

// ---------------------------------------------------------------------------
// Pill & Badge UI Components
// ---------------------------------------------------------------------------

/// Emerald pill palette for tabular / spreadsheet `Text` cards (`Table` badge).
#[must_use]
pub(crate) const fn table_pill_colors(is_dark: bool) -> (Color32, Color32, Color32) {
    if is_dark {
        (
            Color32::from_rgb(104, 224, 152),
            Color32::from_rgb(18, 52, 34),
            Color32::from_rgb(38, 112, 72),
        )
    } else {
        (
            Color32::from_rgb(16, 110, 58),
            Color32::from_rgb(228, 247, 236),
            Color32::from_rgb(156, 214, 180),
        )
    }
}

/// Computes distinct (`text_color`, `bg_tint`, `border_color`) for each category badge.
#[must_use]
pub(crate) const fn category_pill_colors(
    is_dark: bool,
    kind: crate::db::ItemKind,
) -> (Color32, Color32, Color32) {
    let (dark, light) = match kind {
        crate::db::ItemKind::Text => (
            (
                Color32::from_rgb(220, 220, 225),
                Color32::from_rgb(45, 45, 48),
                Color32::from_rgb(70, 70, 74),
            ),
            (
                Color32::from_rgb(50, 50, 54),
                Color32::from_rgb(235, 235, 238),
                Color32::from_rgb(205, 205, 212),
            ),
        ),
        crate::db::ItemKind::Url => (
            (
                Color32::from_rgb(100, 190, 255),
                Color32::from_rgb(18, 44, 75),
                Color32::from_rgb(30, 90, 160),
            ),
            (
                Color32::from_rgb(0, 85, 180),
                Color32::from_rgb(225, 240, 255),
                Color32::from_rgb(170, 210, 255),
            ),
        ),
        crate::db::ItemKind::Code => (
            (
                Color32::from_rgb(255, 130, 120),
                Color32::from_rgb(58, 26, 26),
                Color32::from_rgb(130, 48, 48),
            ),
            (
                Color32::from_rgb(180, 25, 25),
                Color32::from_rgb(255, 235, 235),
                Color32::from_rgb(250, 185, 180),
            ),
        ),
        crate::db::ItemKind::Color => (
            (
                Color32::from_rgb(220, 150, 255),
                Color32::from_rgb(46, 24, 58),
                Color32::from_rgb(110, 50, 140),
            ),
            (
                Color32::from_rgb(125, 35, 155),
                Color32::from_rgb(245, 235, 250),
                Color32::from_rgb(220, 185, 240),
            ),
        ),
        crate::db::ItemKind::Image => (
            (
                Color32::from_rgb(110, 230, 145),
                Color32::from_rgb(20, 48, 30),
                Color32::from_rgb(40, 110, 65),
            ),
            (
                Color32::from_rgb(18, 115, 45),
                Color32::from_rgb(230, 248, 235),
                Color32::from_rgb(170, 230, 190),
            ),
        ),
        crate::db::ItemKind::Files => (
            (
                Color32::from_rgb(95, 220, 225),
                Color32::from_rgb(18, 48, 52),
                Color32::from_rgb(35, 110, 120),
            ),
            (
                Color32::from_rgb(10, 108, 116),
                Color32::from_rgb(226, 247, 249),
                Color32::from_rgb(165, 222, 228),
            ),
        ),
        crate::db::ItemKind::Secret => (
            (
                Color32::from_rgb(255, 200, 95),
                Color32::from_rgb(56, 38, 12),
                Color32::from_rgb(130, 88, 24),
            ),
            (
                Color32::from_rgb(145, 80, 0),
                Color32::from_rgb(255, 244, 224),
                Color32::from_rgb(235, 195, 130),
            ),
        ),
    };

    if is_dark {
        dark
    } else {
        light
    }
}

/// High-contrast `(text, background, stroke)` palette for Paste Stack badges, header chip,
/// and directional hover buttons (`is_fifo == false` → LIFO blue, `is_fifo == true` → FIFO green).
#[must_use]
pub(crate) const fn paste_stack_pill_colors(
    is_dark: bool,
    is_fifo: bool,
) -> (Color32, Color32, Color32) {
    if is_fifo {
        if is_dark {
            (
                Color32::from_rgb(95, 228, 138),
                Color32::from_rgb(16, 52, 30),
                Color32::from_rgb(45, 145, 80),
            )
        } else {
            (
                Color32::from_rgb(12, 110, 48),
                Color32::from_rgb(220, 248, 228),
                Color32::from_rgb(120, 200, 145),
            )
        }
    } else if is_dark {
        (
            Color32::from_rgb(110, 195, 255),
            Color32::from_rgb(18, 44, 75),
            Color32::from_rgb(40, 110, 190),
        )
    } else {
        (
            Color32::from_rgb(0, 82, 175),
            Color32::from_rgb(225, 240, 255),
            Color32::from_rgb(145, 195, 250),
        )
    }
}

/// Computes (`text_color`, `bg_fill`, `stroke_color`) for shortcut pills (Cmd+1..9).
#[must_use]
pub(crate) const fn shortcut_badge_colors(
    is_dark: bool,
    is_selected: bool,
) -> (Color32, Color32, Color32) {
    if is_selected {
        (
            Color32::WHITE,
            if is_dark {
                Color32::from_rgb(0, 100, 220)
            } else {
                Color32::from_rgb(0, 95, 200)
            },
            if is_dark {
                Color32::from_rgb(10, 132, 255)
            } else {
                Color32::from_rgb(0, 102, 204)
            },
        )
    } else if is_dark {
        (
            Color32::from_rgb(215, 215, 220),
            Color32::from_rgb(46, 46, 50),
            Color32::from_rgb(72, 72, 78),
        )
    } else {
        (
            Color32::from_rgb(60, 60, 64),
            Color32::from_rgb(235, 235, 240),
            Color32::from_rgb(205, 205, 212),
        )
    }
}

/// Renders a category pill tag with high-contrast, pleasing colors and distinct border.
pub(crate) fn render_pill_tag(
    ui: &mut egui::Ui,
    icon: &str,
    text: &str,
    text_color: Color32,
    bg_tint: Color32,
    border_color: Color32,
) {
    egui::Frame::new()
        .corner_radius(pill_rounding())
        .fill(bg_tint)
        .stroke(Stroke::new(1.0_f32, border_color))
        .inner_margin(egui::Margin::symmetric(7, 2))
        .show(ui, |ui| {
            ui.label(crate::icons::label_job(
                icon, false, text, 10.0_f32, text_color,
            ));
        });
}

/// Renders an interactive segmented control pill tab.
pub(crate) fn render_segmented_tab(
    ui: &mut egui::Ui,
    is_dark: bool,
    selected: bool,
    icon: &str,
    label: &str,
    count: usize,
) -> egui::Response {
    let (fill, stroke, text_color) = if selected {
        (
            if is_dark {
                Color32::from_rgb(0, 100, 220)
            } else {
                Color32::from_rgb(0, 95, 200)
            },
            Stroke::new(
                1.0_f32,
                if is_dark {
                    Color32::from_rgb(10, 132, 255)
                } else {
                    Color32::from_rgb(0, 102, 204)
                },
            ),
            Color32::WHITE,
        )
    } else if is_dark {
        (
            Color32::from_rgb(38, 38, 42),
            Stroke::new(1.0_f32, Color32::from_rgb(62, 62, 68)),
            Color32::from_rgb(215, 215, 222),
        )
    } else {
        (
            Color32::WHITE,
            Stroke::new(1.0_f32, Color32::from_rgb(205, 205, 212)),
            Color32::from_rgb(50, 50, 54),
        )
    };

    let text = format!("{label} ({count})");
    let button = egui::Button::new(crate::icons::label_job(
        icon, selected, &text, 10.0_f32, text_color,
    ))
    .fill(fill)
    .stroke(stroke)
    .corner_radius(pill_rounding())
    .wrap_mode(egui::TextWrapMode::Extend);

    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::vec2(6.5, 3.0);
        ui.add(button)
    })
    .inner
}

/// Subtle elevated fill for an unselected card when hovered by the pointer.
#[must_use]
pub(crate) const fn card_hover_fill(is_dark: bool) -> Color32 {
    if is_dark {
        platform_select(
            Color32::from_rgb(47, 47, 52),
            Color32::from_rgb(50, 50, 52),
            Color32::from_rgb(53, 53, 57),
        )
    } else {
        Color32::from_rgb(249, 250, 253)
    }
}

/// Subtle highlighted border stroke for an unselected card when hovered.
#[must_use]
pub(crate) fn card_hover_stroke(is_dark: bool) -> Stroke {
    Stroke::new(
        1.0_f32,
        themed_platform_color(
            is_dark,
            (
                Color32::from_rgb(92, 92, 102),
                Color32::from_rgb(86, 86, 94),
                Color32::from_rgb(92, 92, 102),
            ),
            (
                Color32::from_rgb(184, 190, 204),
                Color32::from_rgb(190, 194, 202),
                Color32::from_rgb(184, 190, 204),
            ),
        ),
    )
}

/// Surface fill for the floating hover/selected card action bar.
#[must_use]
pub(crate) const fn card_action_bar_fill(is_dark: bool, is_selected: bool) -> Color32 {
    if is_selected {
        if is_dark {
            Color32::from_rgb(24, 46, 76)
        } else {
            Color32::from_rgb(218, 234, 255)
        }
    } else if is_dark {
        Color32::from_rgb(36, 36, 40)
    } else {
        Color32::from_rgb(241, 243, 248)
    }
}

/// Border stroke for the floating hover/selected card action bar.
#[must_use]
pub(crate) fn card_action_bar_stroke(is_dark: bool, is_selected: bool) -> Stroke {
    if is_selected {
        Stroke::new(1.0_f32, accent_color(is_dark).gamma_multiply(0.45))
    } else {
        card_stroke(is_dark, false)
    }
}

/// Background fill for the top segmented navigation track.
#[must_use]
pub(crate) const fn nav_bar_track_fill(is_dark: bool) -> Color32 {
    if is_dark {
        Color32::from_rgb(24, 24, 27)
    } else {
        Color32::from_rgb(230, 231, 238)
    }
}

/// Border stroke for the top segmented navigation track.
#[must_use]
pub(crate) fn nav_bar_track_stroke(is_dark: bool) -> Stroke {
    Stroke::new(
        1.0_f32,
        if is_dark {
            Color32::from_rgb(56, 56, 62)
        } else {
            Color32::from_rgb(208, 210, 218)
        },
    )
}

/// Renders one stable top-level view tab inside the header navigation bar.
///
/// When `label` is `Some(text)`, renders icon + text; when `None` (narrow window),
/// compacts to an icon-only tab while keeping the tooltip for discoverability.
pub(crate) fn render_nav_tab(
    ui: &mut egui::Ui,
    is_dark: bool,
    selected: bool,
    icon: &str,
    label: Option<&str>,
    tooltip: &str,
) -> egui::Response {
    let accent = accent_color(is_dark);
    let (fill, stroke, text_color) = if selected {
        (
            if is_dark {
                accent.gamma_multiply(0.24)
            } else {
                Color32::WHITE
            },
            Stroke::new(
                1.0_f32,
                if is_dark {
                    accent.gamma_multiply(0.65)
                } else {
                    accent.gamma_multiply(0.50)
                },
            ),
            if is_dark { Color32::WHITE } else { accent },
        )
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, text_secondary(is_dark))
    };

    let button = label
        .map_or_else(
            || {
                egui::Button::new(
                    egui::RichText::new(icon)
                        .size(13.0_f32)
                        .color(text_color)
                        .family(if selected {
                            FontFamily::Name("material-icons".into())
                        } else {
                            FontFamily::Name("material-icons-outlined".into())
                        }),
                )
            },
            |text| {
                egui::Button::new(crate::icons::label_job(
                    icon, selected, text, 11.0_f32, text_color,
                ))
            },
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(pill_rounding())
        .wrap_mode(egui::TextWrapMode::Extend);

    ui.scope(|ui| {
        ui.spacing_mut().button_padding = if label.is_some() {
            egui::vec2(7.0, 2.5)
        } else {
            egui::vec2(5.5, 2.5)
        };
        ui.add(button)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tooltip)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ItemKind;

    #[test]
    fn test_slider_rail_stays_visible_on_cards_and_panels() {
        for is_dark in [true, false] {
            let rail = slider_rail_fill(is_dark);
            assert_ne!(rail, card_fill(is_dark, false));
            assert_ne!(rail, panel_background(is_dark));
        }
    }

    #[test]
    fn test_theme_palette_colors_dark_and_light() {
        for is_dark in [true, false] {
            let bg = panel_background(is_dark);
            assert_ne!(bg, Color32::TRANSPARENT);

            let card_unsel = card_fill(is_dark, false);
            let card_sel = card_fill(is_dark, true);
            assert_ne!(card_unsel, card_sel);

            let accent = accent_color(is_dark);
            assert_ne!(accent, Color32::TRANSPARENT);

            let txt_pri = text_primary(is_dark);
            let txt_sec = text_secondary(is_dark);
            assert_ne!(txt_pri, txt_sec);

            for kind in [
                ItemKind::Text,
                ItemKind::Url,
                ItemKind::Code,
                ItemKind::Color,
                ItemKind::Image,
            ] {
                let (text_c, bg_c, stroke_c) = category_pill_colors(is_dark, kind);
                assert_ne!(text_c, Color32::TRANSPARENT);
                assert_ne!(bg_c, Color32::TRANSPARENT);
                assert_ne!(stroke_c, Color32::TRANSPARENT);
            }

            let (sh_txt, sh_bg, sh_stroke) = shortcut_badge_colors(is_dark, false);
            assert_ne!(sh_txt, Color32::TRANSPARENT);
            assert_ne!(sh_bg, Color32::TRANSPARENT);
            assert_ne!(sh_stroke, Color32::TRANSPARENT);
        }
    }

    #[test]
    #[allow(
        clippy::too_many_lines,
        clippy::similar_names,
        reason = "WCAG contrast audit test is intentionally long to test many color combinations; similar names (sh_txt, sh_bg) are intentional for readability"
    )]
    fn test_wcag_contrast_audit() {
        for is_dark in [true, false] {
            let mode = if is_dark { "DARK" } else { "LIGHT" };
            let panel = panel_background(is_dark);
            let card_unsel = card_fill(is_dark, false);
            let card_sel = card_fill(is_dark, true);
            let pri = text_primary(is_dark);
            let sec = text_secondary(is_dark);
            let prev = text_preview(is_dark);

            println!("\n=== {mode} MODE CONTRAST AUDIT ===");
            // WCAG AA requires >= 4.5:1 for normal text; WCAG AAA requires >= 7.0:1
            let pri_panel_cr = contrast_ratio(pri, panel);
            let pri_card_cr = contrast_ratio(pri, card_unsel);
            let pri_sel_cr = contrast_ratio(pri, card_sel);
            println!("Primary on Panel: {pri_panel_cr:.2}:1");
            println!("Primary on Card Unsel: {pri_card_cr:.2}:1");
            println!("Primary on Card Sel: {pri_sel_cr:.2}:1");
            assert!(
                pri_panel_cr >= 7.0,
                "Primary text on panel must meet WCAG AAA"
            );
            assert!(
                pri_card_cr >= 7.0,
                "Primary text on card must meet WCAG AAA"
            );
            assert!(
                pri_sel_cr >= 7.0,
                "Primary text on selected card must meet WCAG AAA"
            );

            let sec_panel_cr = contrast_ratio(sec, panel);
            let sec_card_cr = contrast_ratio(sec, card_unsel);
            let sec_sel_cr = contrast_ratio(sec, card_sel);
            println!("Secondary on Panel: {sec_panel_cr:.2}:1");
            println!("Secondary on Card Unsel: {sec_card_cr:.2}:1");
            println!("Secondary on Card Sel: {sec_sel_cr:.2}:1");
            assert!(
                sec_panel_cr >= 4.5,
                "Secondary text on panel must meet WCAG AA"
            );
            assert!(
                sec_card_cr >= 4.5,
                "Secondary text on card must meet WCAG AA"
            );
            assert!(
                sec_sel_cr >= 4.5,
                "Secondary text on selected card must meet WCAG AA"
            );

            let prev_card_cr = contrast_ratio(prev, card_unsel);
            let prev_sel_cr = contrast_ratio(prev, card_sel);
            println!("Preview on Card Unsel: {prev_card_cr:.2}:1");
            println!("Preview on Card Sel: {prev_sel_cr:.2}:1");
            assert!(
                prev_card_cr >= 7.0,
                "Preview text on card must meet WCAG AAA"
            );
            assert!(
                prev_sel_cr >= 7.0,
                "Preview text on selected card must meet WCAG AAA"
            );

            let s_bg = search_bg(is_dark);
            let pri_search_cr = contrast_ratio(pri, s_bg);
            let sec_search_cr = contrast_ratio(sec, s_bg);
            println!("Primary on Search Bg: {pri_search_cr:.2}:1");
            println!("Secondary on Search Bg: {sec_search_cr:.2}:1");
            assert!(pri_search_cr >= 7.0, "Primary on search must meet WCAG AAA");
            assert!(
                sec_search_cr >= 4.5,
                "Secondary on search must meet WCAG AA"
            );

            let sel_bg = selection_fill(is_dark);
            let sel_fg = selection_stroke(is_dark).color;
            let sel_cr = contrast_ratio(sel_fg, sel_bg);
            println!("Selected text on Selection Bg: {sel_cr:.2}:1");
            assert!(
                sel_cr >= 4.5,
                "Selected text on selection fill must meet WCAG AA (>= 4.5:1)"
            );

            let ctx = egui::Context::default();
            setup_theme(&ctx, is_dark);
            let style = ctx.global_style();

            let code_job = crate::code::highlight_code(
                &ctx,
                &style,
                "fn main() { let x = 42; // comment\n}",
                crate::code::CodeLanguage::Rust,
            );
            let canvas_fill = if is_dark {
                Color32::from_rgb(26, 27, 34)
            } else {
                Color32::from_rgb(244, 244, 247)
            };
            for (i, sec_fmt) in code_job.sections.iter().enumerate() {
                let range = sec_fmt.byte_range.start.0..sec_fmt.byte_range.end.0;
                let txt = &code_job.text[range];
                let c = sec_fmt.format.color;
                let cr = contrast_ratio(c, canvas_fill);
                println!("Code token [{i}] {txt:?}: color {c:?}, on canvas: {cr:.2}:1");
                assert!(
                    cr >= 4.5,
                    "Code token {txt:?} must meet WCAG AA contrast (>= 4.5:1)"
                );
            }

            for kind in [
                ItemKind::Text,
                ItemKind::Url,
                ItemKind::Code,
                ItemKind::Color,
                ItemKind::Image,
            ] {
                let (txt, bg, stroke) = category_pill_colors(is_dark, kind);
                let txt_bg_cr = contrast_ratio(txt, bg);
                let txt_card_cr = contrast_ratio(txt, card_unsel);
                println!("Pill {kind:?} text on bg_tint: {txt_bg_cr:.2}:1, on card: {txt_card_cr:.2}:1, border on card: {:.2}:1",
                    contrast_ratio(stroke, card_unsel));
                assert!(
                    txt_bg_cr >= 4.5,
                    "Pill {kind:?} text on tint must meet WCAG AA"
                );
                assert!(
                    txt_card_cr >= 4.5,
                    "Pill {kind:?} text on card must meet WCAG AA"
                );
            }

            let (sh_txt, sh_bg, _) = shortcut_badge_colors(is_dark, false);
            let sh_unsel_cr = contrast_ratio(sh_txt, sh_bg);
            println!("Shortcut unselected text on badge bg: {sh_unsel_cr:.2}:1");
            assert!(
                sh_unsel_cr >= 4.5,
                "Shortcut badge unselected text must meet WCAG AA"
            );

            let (sh_sel_txt, sh_sel_bg, _) = shortcut_badge_colors(is_dark, true);
            let sh_sel_cr = contrast_ratio(sh_sel_txt, sh_sel_bg);
            println!("Shortcut selected text on badge bg: {sh_sel_cr:.2}:1");
            assert!(
                sh_sel_cr >= 4.5,
                "Shortcut badge selected text must meet WCAG AA"
            );

            let toast = success_color(is_dark);
            let toast_cr = contrast_ratio(toast, panel);
            println!("Toast green on Panel: {toast_cr:.2}:1");
            assert!(
                toast_cr >= 4.5,
                "Toast success color on panel must meet WCAG AA"
            );

            let warning = warning_color(is_dark);
            let warn_panel_cr = contrast_ratio(warning, panel);
            let warn_card_cr = contrast_ratio(warning, card_unsel);
            println!("Warning orange on Panel: {warn_panel_cr:.2}:1");
            println!("Warning orange on Card Unsel: {warn_card_cr:.2}:1");
            assert!(
                warn_panel_cr >= 4.5,
                "Warning color on panel must meet WCAG AA"
            );
            assert!(
                warn_card_cr >= 4.5,
                "Warning color on card must meet WCAG AA"
            );

            let link = link_color(is_dark);
            let link_card_cr = contrast_ratio(link, card_unsel);
            let link_sel_cr = contrast_ratio(link, card_sel);
            println!("Link blue on Card Unsel: {link_card_cr:.2}:1");
            println!("Link blue on Card Sel: {link_sel_cr:.2}:1");
            assert!(link_card_cr >= 4.5, "Link blue on card must meet WCAG AA");
            assert!(
                link_sel_cr >= 4.5,
                "Link blue on selected card must meet WCAG AA"
            );

            let (hl_fg, hl_bg) = search_highlight_colors(is_dark);
            let hl_cr = contrast_ratio(hl_fg, hl_bg);
            println!("Search highlight text on bg: {hl_cr:.2}:1");
            assert!(
                hl_cr >= 7.0,
                "Search highlight text on background must meet WCAG AAA"
            );
        }
    }

    #[test]
    fn test_windows_font_candidates_respects_windir() {
        let custom = crate::platform::windows_font_candidates(Some(r"D:\WinOS"));
        assert_eq!(custom.len(), 3);
        assert!(custom[0].to_string_lossy().starts_with(r"D:\WinOS"));
        assert!(custom[0].ends_with("segoeui.ttf"));
        assert!(custom[1].ends_with("seguisb.ttf"));

        let fallback = crate::platform::windows_font_candidates(None);
        assert!(fallback[0].to_string_lossy().starts_with(r"C:\Windows"));
        assert!(fallback[2].ends_with("arial.ttf"));

        let semibold = crate::platform::windows_font_candidates_for_weight(Some(r"D:\WinOS"), true);
        assert!(semibold[0].ends_with("seguisb.ttf"));
        assert!(semibold[1].ends_with("segoeui.ttf"));

        let symbols = crate::platform::windows_symbol_font_candidates(Some(r"D:\WinOS"));
        assert_eq!(symbols.len(), 2);
        assert!(symbols[0].ends_with("seguisym.ttf"));
        assert!(symbols[1].ends_with("seguiemj.ttf"));
    }

    #[test]
    fn test_bundled_inter_medium_font_registers_and_renders() {
        let mut fonts = FontDefinitions::default();
        let summary = setup_fonts(
            &mut fonts,
            crate::settings::AppFontFamily::InterMedium,
            false,
        );
        assert_eq!(
            summary.primary,
            Some(std::path::PathBuf::from("bundled:Inter-Medium.otf"))
        );
        assert!(fonts.font_data.contains_key("inter_medium"));
        assert_eq!(
            fonts
                .families
                .get(&FontFamily::Proportional)
                .and_then(|f| f.first())
                .map(String::as_str),
            Some("inter_medium")
        );

        let ctx = egui::Context::default();
        let _ = reload_fonts(&ctx, crate::settings::AppFontFamily::System, false);
        // Frame 1: lay out text and trigger a mid-frame live font switch (the exact path
        // taken when changing Font family / Font weight in Settings).
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label("Initial System font");
                let _ = reload_fonts(ui.ctx(), crate::settings::AppFontFamily::InterMedium, false);
            });
        });
        out1.textures_delta.clear();

        // Frame 2: verify both Inter Medium and Material Symbols icon fonts are active.
        let mut has_outlined = false;
        let mut has_filled = false;
        let mut has_inter = false;
        let mut out2 = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.fonts(|f| {
                let defs = f.definitions();
                has_inter = defs.font_data.contains_key("inter_medium");
                has_outlined = defs
                    .font_data
                    .contains_key(crate::icons::FONT_FAMILY_OUTLINED);
                has_filled = defs.font_data.contains_key(crate::icons::FONT_FAMILY);
            });
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label("CipherClipboard — 1 250,50 € · Σ 2 000 · Épinglés · ⌘⇧V");
                ui.label(crate::icons::outlined(crate::icons::COPY));
            });
        });
        out2.textures_delta.clear();
        assert!(
            has_inter,
            "Inter Medium must be active after mid-frame reload"
        );
        assert!(
            has_outlined && has_filled,
            "Material Symbols icon fonts must remain registered after mid-frame reload"
        );
        assert_ne!(out2.shapes.len(), 0);
    }

    #[test]
    fn test_card_shadow_and_brand_accent() {
        for is_dark in [true, false] {
            let unsel_shadow = card_shadow(is_dark, false);
            assert_eq!(unsel_shadow, Shadow::NONE);

            let sel_shadow = card_shadow(is_dark, true);
            assert_ne!(sel_shadow, Shadow::NONE);
            assert!(sel_shadow.blur > 0);
            assert_ne!(sel_shadow.color, Color32::TRANSPARENT);

            let stops = brand_accent_stops(is_dark);
            for stop in stops {
                assert_ne!(stop, Color32::TRANSPARENT);
                assert!(relative_luminance(stop) > 0.0);
            }
        }
    }

    #[test]
    fn test_native_mono_fonts_dwm_colors_and_os_accent_contrast() {
        let mono = crate::platform::windows_mono_font_candidates(Some(r"D:\WinOS"));
        assert_eq!(mono.len(), 4);
        assert!(mono[0].to_string_lossy().starts_with(r"D:\WinOS"));
        assert!(mono[0].ends_with("CascadiaMono.ttf"));
        assert!(mono[2].ends_with("consola.ttf"));

        // Windows DWM AccentColor is little-endian ABGR (0xAABBGGRR)
        assert_eq!(
            crate::platform::parse_dwm_accent_abgr(0xFF_D4_78_00),
            (0x00, 0x78, 0xD4)
        );
        // Win32 COLORREF is 0x00BBGGRR
        assert_eq!(
            crate::platform::rgb_to_win32_colorref(32, 32, 32),
            0x0020_2020
        );
        assert_eq!(
            crate::platform::rgb_to_win32_colorref(0x12, 0x34, 0x56),
            0x0056_3412
        );

        // Extreme OS accent colors must still satisfy WCAG AA (>= 4.5:1) on both dark and light cards
        for raw in [
            (0, 122, 255),   // macOS blue
            (142, 142, 147), // macOS graphite
            (255, 230, 50),  // bright yellow
            (20, 20, 40),    // very dark navy
            (220, 38, 38),   // vivid red
        ] {
            for is_dark in [true, false] {
                let adapted = adapt_os_accent_color(raw, is_dark);
                let ratio = contrast_ratio(adapted, card_fill(is_dark, false));
                assert!(
                    ratio >= 4.5,
                    "Adapted OS accent {raw:?} (is_dark={is_dark}) had contrast {ratio:.2} < 4.5"
                );
            }
        }
    }
}
