//! Platform module: fonts.

/// Builds candidate font paths under the Windows `Fonts` directory.
#[cfg(test)]
#[must_use]
pub(crate) fn windows_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    windows_font_candidates_for_weight(windir, false)
}

/// Builds candidate font paths under the Windows `Fonts` directory, optionally preferring
/// `Segoe UI Semibold` (`seguisb.ttf`) for sharper stems on standard-DPI displays.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_font_candidates_for_weight(
    windir: Option<&str>,
    prefer_semibold: bool,
) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    let names = if prefer_semibold {
        ["seguisb.ttf", "segoeui.ttf", "arial.ttf"]
    } else {
        ["segoeui.ttf", "seguisb.ttf", "arial.ttf"]
    };
    names.into_iter().map(|name| fonts_dir.join(name)).collect()
}

/// Returns candidate paths for Windows `Tahoma` (`tahoma.ttf`), engineered for crisp
/// 96-DPI screen rendering. Empty on non-Windows platforms.
#[must_use]
pub(crate) fn system_tahoma_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        let base = windir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(r"C:\Windows");
        let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
        vec![fonts_dir.join("tahoma.ttf"), fonts_dir.join("segoeui.ttf")]
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Returns `true` when `Tahoma` is available as a selectable system UI font.
#[must_use]
pub(crate) fn has_tahoma_font() -> bool {
    system_tahoma_font_candidates()
        .first()
        .is_some_and(|p| p.exists())
}

/// Returns `true` when `FontWeight::Auto` should prefer a heavier (Semibold) UI face.
///
/// On standard-DPI Windows monitors (100%–125% scaling, e.g. 27–32" 1440p displays),
/// `Segoe UI Regular` looks noticeably thin under GPU grayscale rasterization compared to
/// `DirectWrite` `ClearType`; automatically choosing `seguisb.ttf` restores crisp legibility.
#[must_use]
pub(crate) fn should_auto_semibold(native_pixels_per_point: f32) -> bool {
    #[cfg(target_os = "windows")]
    {
        native_pixels_per_point <= 1.25
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = native_pixels_per_point;
        false
    }
}

/// Returns `true` when disabling horizontal sub-pixel glyph binning produces crisper text
/// on the current platform (Windows standard-DPI monitors benefit from pixel-snapped stems).
#[must_use]
pub(crate) const fn prefer_pixel_snapped_text() -> bool {
    #[cfg(target_os = "windows")]
    {
        true
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Builds candidate symbol/emoji fallback font paths under the Windows `Fonts` directory.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_symbol_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    ["seguisym.ttf", "seguiemj.ttf"]
        .into_iter()
        .map(|name| fonts_dir.join(name))
        .collect()
}

/// Returns candidate paths for native system UI fonts on the current platform
/// (San Francisco on macOS, Segoe UI on Windows, `DejaVu` Sans on Linux).
#[must_use]
pub(crate) fn system_font_candidates_for_weight(prefer_semibold: bool) -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let _ = prefer_semibold;
        [
            "/System/Library/Fonts/SFNS.ttf",
            "/System/Library/Fonts/SFNSText.ttf",
            "/System/Library/Fonts/SFCompact.ttf",
            "/System/Library/Fonts/HelveticaNeue.ttc",
            "/System/Library/Fonts/Helvetica.ttc",
            "/Library/Fonts/Arial.ttf",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_font_candidates_for_weight(windir.as_deref(), prefer_semibold)
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        let mut candidates = Vec::new();
        if prefer_semibold {
            candidates.extend([
                "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf",
                "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf",
            ]);
        }
        candidates.extend([
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ]);
        candidates
            .into_iter()
            .map(std::path::PathBuf::from)
            .collect()
    }
}

/// Builds candidate monospace font paths under the Windows `Fonts` directory.
#[cfg(any(target_os = "windows", test))]
#[must_use]
pub(crate) fn windows_mono_font_candidates(windir: Option<&str>) -> Vec<std::path::PathBuf> {
    let base = windir
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(r"C:\Windows");
    let fonts_dir = std::path::PathBuf::from(base).join("Fonts");
    [
        "CascadiaMono.ttf",
        "CascadiaCode.ttf",
        "consola.ttf",
        "lucon.ttf",
    ]
    .into_iter()
    .map(|name| fonts_dir.join(name))
    .collect()
}

/// Returns candidate paths for native system monospace fonts on the current platform
/// (`SF Mono`/`Menlo` on macOS, `Cascadia Mono`/`Consolas` on Windows, `JetBrains Mono`/`DejaVu Sans Mono` on Linux).
#[must_use]
pub(crate) fn system_mono_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "macos")]
    {
        [
            "/System/Library/Fonts/SFNSMono.ttf",
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/Monaco.ttf",
            "/System/Library/Fonts/Courier.ttc",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_mono_font_candidates(windir.as_deref())
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        [
            "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
            "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
            "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
        ]
        .into_iter()
        .map(std::path::PathBuf::from)
        .collect()
    }
}

/// Returns secondary symbol/emoji fallback font paths for the current platform.
#[must_use]
pub(crate) fn system_symbol_font_candidates() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let windir = std::env::var("WINDIR")
            .ok()
            .or_else(|| std::env::var("SystemRoot").ok());
        windows_symbol_font_candidates(windir.as_deref())
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Platform-tuned scale factor applied to the primary system UI font.
///
/// On Windows, `egui`'s unhinted `ab_glyph` rasterizer renders `segoeui.ttf` slightly
/// thinner than DirectWrite/ClearType at 100%–125% scaling; a modest 4% optical bump
/// improves legibility without changing the overall layout geometry.
#[must_use]
pub(crate) const fn system_font_scale() -> f32 {
    #[cfg(target_os = "windows")]
    {
        1.04
    }
    #[cfg(not(target_os = "windows"))]
    {
        1.0
    }
}
