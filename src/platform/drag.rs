//! Platform module: drag.

use super::platform_select;

// ---------------------------------------------------------------------------
// Outbound native drag-and-drop (macOS & Windows in v1; Linux graceful no-op)
// ---------------------------------------------------------------------------

/// Whether this platform supports native outbound drag-and-drop in v1.
#[must_use]
pub(crate) const fn native_drag_supported() -> bool {
    cfg!(any(target_os = "macos", target_os = "windows"))
}

/// Returns `true` if a clipboard history entry of `kind` may be dragged out.
///
/// `ItemKind::Secret` and `ItemKind::Files` are not draggable in v1.
#[must_use]
pub(crate) const fn is_item_draggable(kind: crate::db::ItemKind) -> bool {
    !matches!(
        kind,
        crate::db::ItemKind::Secret | crate::db::ItemKind::Files
    )
}

/// High-level payload category for an outbound drag session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DragPayloadKind {
    Text,
    Url,
    Image,
}

/// Platform-neutral payload for an outbound native drag-and-drop session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DragPayload {
    pub(crate) kind: DragPayloadKind,
    pub(crate) suggested_filename: String,
    pub(crate) file_bytes: Vec<u8>,
    pub(crate) text: Option<String>,
    pub(crate) url: Option<String>,
    pub(crate) png_bytes: Option<Vec<u8>>,
    /// Stored RTF/HTML representations to advertise alongside plain text drags.
    pub(crate) formats: super::ClipboardFormats,
}

/// Outcome returned by [`start_native_drag`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DragOutcome {
    Completed,
    Cancelled,
    Unsupported,
}

/// Error returned when preparing or starting an outbound native drag session.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(dead_code)]
pub(crate) enum DragError {
    SecretBlocked,
    UnsupportedKind,
    MissingImageData,
    InvalidUrl,
    WindowUnavailable,
    Platform(String),
}

impl std::fmt::Display for DragError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SecretBlocked => write!(f, "Secret entries cannot be dragged"),
            Self::UnsupportedKind => write!(f, "This entry type cannot be dragged"),
            Self::MissingImageData => write!(f, "Image data is unavailable for dragging"),
            Self::InvalidUrl => write!(f, "URL is not a valid http/https address"),
            Self::WindowUnavailable => write!(f, "Application window is unavailable for dragging"),
            Self::Platform(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for DragError {}

/// Returns the native OS bookmark file extension for URL drops on the current platform.
#[must_use]
const fn native_url_bookmark_extension() -> &'static str {
    platform_select("webloc", "url", "txt")
}

/// Generates a deterministic, content-free timestamped filename for a dragged entry.
///
/// Never derives filenames from clipboard text, URL paths, or annotations.
#[must_use]
pub(crate) fn suggested_drag_filename(
    kind: crate::db::ItemKind,
    code_lang: Option<crate::code::CodeLanguage>,
    has_valid_url: bool,
    now: jiff::civil::DateTime,
    url_bookmark_ext: &str,
) -> String {
    let ts = format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        now.month(),
        now.day(),
        now.hour(),
        now.minute(),
        now.second(),
    );
    match kind {
        crate::db::ItemKind::Code => {
            let ext = code_lang.map_or("txt", crate::code::CodeLanguage::file_extension);
            format!("clipboard-snippet-{ts}.{ext}")
        }
        crate::db::ItemKind::Url => {
            let ext = if has_valid_url {
                url_bookmark_ext
            } else {
                "txt"
            };
            format!("clipboard-link-{ts}.{ext}")
        }
        crate::db::ItemKind::Color => format!("clipboard-color-{ts}.txt"),
        crate::db::ItemKind::Image => format!("clipboard-image-{ts}.png"),
        crate::db::ItemKind::Text | crate::db::ItemKind::Secret | crate::db::ItemKind::Files => {
            format!("clipboard-text-{ts}.txt")
        }
    }
}

/// Validates that `url` is an `http`/`https` URL with a non-empty host and no control chars.
fn validate_bookmark_url(url: &url::Url) -> Result<&str, DragError> {
    if !matches!(url.scheme(), "http" | "https") || !url.has_host() {
        return Err(DragError::InvalidUrl);
    }
    let raw = url.as_str();
    if raw.contains(['\r', '\n', '\0']) {
        return Err(DragError::InvalidUrl);
    }
    Ok(raw)
}

/// Builds a macOS `.webloc` XML property list bookmark for a validated `http`/`https` URL.
///
/// # Errors
/// Returns [`DragError::InvalidUrl`] if `url` is not a valid `http`/`https` URL with a host.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn build_macos_webloc(url: &url::Url) -> Result<Vec<u8>, DragError> {
    let raw = validate_bookmark_url(url)?;
    let mut escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
         \t<key>URL</key>\n\
         \t<string>{escaped}</string>\n\
         </dict>\n\
         </plist>\n"
    );
    Ok(xml.into_bytes())
}

/// Builds a Windows `.url` Internet Shortcut INI file for a validated `http`/`https` URL.
///
/// # Errors
/// Returns [`DragError::InvalidUrl`] if `url` is not a valid `http`/`https` URL with a host.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn build_windows_url_shortcut(url: &url::Url) -> Result<Vec<u8>, DragError> {
    let raw = validate_bookmark_url(url)?;
    let ini = format!("[InternetShortcut]\r\nURL={raw}\r\n");
    Ok(ini.into_bytes())
}

/// Builds a platform-native [`DragPayload`] for a clipboard history item.
///
/// # Errors
/// Returns [`DragError::SecretBlocked`] for `ItemKind::Secret`, or
/// [`DragError::MissingImageData`] when `ItemKind::Image` has no PNG bytes.
pub(crate) fn build_drag_payload(
    item: &crate::db::ClipboardItem,
    image_png: Option<Vec<u8>>,
    formats: super::ClipboardFormats,
    now: jiff::civil::DateTime,
) -> Result<DragPayload, DragError> {
    match item.kind {
        crate::db::ItemKind::Secret => return Err(DragError::SecretBlocked),
        crate::db::ItemKind::Files => return Err(DragError::UnsupportedKind),
        _ => {}
    }
    // Secrets never reach this point; still sanitize defensively so malformed or
    // oversized blobs are never advertised to drag targets.
    let formats = super::sanitize_formats(formats);

    let code_lang = if item.kind == crate::db::ItemKind::Code {
        item.code_language()
    } else {
        None
    };
    let parsed_url = if item.kind == crate::db::ItemKind::Url {
        item.parsed_url()
    } else {
        None
    };

    let suggested_filename = suggested_drag_filename(
        item.kind,
        code_lang,
        parsed_url.is_some(),
        now,
        native_url_bookmark_extension(),
    );

    match item.kind {
        crate::db::ItemKind::Image => {
            let png = image_png
                .filter(|b| !b.is_empty())
                .ok_or(DragError::MissingImageData)?;
            Ok(DragPayload {
                kind: DragPayloadKind::Image,
                suggested_filename,
                file_bytes: png.clone(),
                text: None,
                url: None,
                png_bytes: Some(png),
                formats: super::ClipboardFormats::default(),
            })
        }
        crate::db::ItemKind::Url => {
            if let Some(ref url) = parsed_url {
                let file_bytes = {
                    #[cfg(target_os = "macos")]
                    {
                        build_macos_webloc(url)?
                    }
                    #[cfg(target_os = "windows")]
                    {
                        build_windows_url_shortcut(url)?
                    }
                    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                    {
                        url.as_str().as_bytes().to_vec()
                    }
                };
                Ok(DragPayload {
                    kind: DragPayloadKind::Url,
                    suggested_filename,
                    file_bytes,
                    text: Some(item.content.clone()),
                    url: Some(url.as_str().to_string()),
                    png_bytes: None,
                    formats,
                })
            } else {
                Ok(DragPayload {
                    kind: DragPayloadKind::Text,
                    suggested_filename,
                    file_bytes: item.content.as_bytes().to_vec(),
                    text: Some(item.content.clone()),
                    url: None,
                    png_bytes: None,
                    formats,
                })
            }
        }
        crate::db::ItemKind::Text | crate::db::ItemKind::Code | crate::db::ItemKind::Color => {
            Ok(DragPayload {
                kind: DragPayloadKind::Text,
                suggested_filename,
                file_bytes: item.content.as_bytes().to_vec(),
                text: Some(item.content.clone()),
                url: None,
                png_bytes: None,
                formats,
            })
        }
        crate::db::ItemKind::Secret => Err(DragError::SecretBlocked),
        crate::db::ItemKind::Files => Err(DragError::UnsupportedKind),
    }
}

/// Converts raw RGBA pixels into a 32-bit bottom-up Windows `CF_DIB` (`BITMAPINFOHEADER` + BGRA).
///
/// Kept in `src/platform/mod.rs` so Windows DIB encoding is unit-tested on all CI platforms.
///
/// # Errors
/// Returns [`DragError::Platform`] if dimensions exceed [`crate::media::MAX_IMAGE_PIXELS`] or
/// the RGBA buffer length does not match `width * height * 4`.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn rgba_to_cf_dib(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<Vec<u8>, DragError> {
    let (width_i32, height_i32, image_size_u32, expected_len) =
        checked_rgba_dib_dimensions(width, height, rgba)?;

    // Standard 40-byte BITMAPINFOHEADER followed by bottom-up 32-bit BGRA scanlines.
    let mut dib = Vec::with_capacity(40 + expected_len);
    dib.extend_from_slice(&40_u32.to_le_bytes()); // biSize
    dib.extend_from_slice(&width_i32.to_le_bytes()); // biWidth
    dib.extend_from_slice(&height_i32.to_le_bytes()); // biHeight (positive = bottom-up)
    dib.extend_from_slice(&1_u16.to_le_bytes()); // biPlanes
    dib.extend_from_slice(&32_u16.to_le_bytes()); // biBitCount
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biCompression (BI_RGB)
    dib.extend_from_slice(&image_size_u32.to_le_bytes()); // biSizeImage
    dib.extend_from_slice(&0_i32.to_le_bytes()); // biXPelsPerMeter
    dib.extend_from_slice(&0_i32.to_le_bytes()); // biYPelsPerMeter
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrUsed
    dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrImportant

    append_bottom_up_bgra_pixels(&mut dib, width, height, rgba);
    Ok(dib)
}

/// Converts RGBA pixels into a 32-bit bottom-up Windows `CF_DIBV5`, with explicit
/// BGRA channel masks so consumers that do not accept PNG retain alpha correctly.
///
/// The byte layout is unit-tested on all CI platforms.
///
/// # Errors
/// Returns [`DragError::Platform`] if dimensions exceed [`crate::media::MAX_IMAGE_PIXELS`] or
/// the RGBA buffer length does not match `width * height * 4`.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
pub(crate) fn rgba_to_cf_dibv5(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<Vec<u8>, DragError> {
    const HEADER_SIZE: usize = 124;
    const BI_BITFIELDS: u32 = 3;
    const LCS_SRGB: u32 = 0x7352_4742;
    const LCS_GM_IMAGES: u32 = 4;

    let (width_i32, height_i32, image_size_u32, expected_len) =
        checked_rgba_dib_dimensions(width, height, rgba)?;

    // BITMAPV5HEADER: BITMAPINFOHEADER, explicit RGBA masks, sRGB color space,
    // zeroed endpoints/gamma/profile fields, and the image rendering intent.
    let mut dib = Vec::with_capacity(HEADER_SIZE + expected_len);
    dib.extend_from_slice(
        &u32::try_from(HEADER_SIZE)
            .map_err(|_| DragError::Platform("DIBV5 header size overflow".to_string()))?
            .to_le_bytes(),
    );
    dib.extend_from_slice(&width_i32.to_le_bytes());
    dib.extend_from_slice(&height_i32.to_le_bytes());
    dib.extend_from_slice(&1_u16.to_le_bytes()); // bV5Planes
    dib.extend_from_slice(&32_u16.to_le_bytes()); // bV5BitCount
    dib.extend_from_slice(&BI_BITFIELDS.to_le_bytes()); // bV5Compression
    dib.extend_from_slice(&image_size_u32.to_le_bytes()); // bV5SizeImage
    dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5XPelsPerMeter
    dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5YPelsPerMeter
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ClrUsed
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ClrImportant
    dib.extend_from_slice(&0x00ff_0000_u32.to_le_bytes()); // bV5RedMask
    dib.extend_from_slice(&0x0000_ff00_u32.to_le_bytes()); // bV5GreenMask
    dib.extend_from_slice(&0x0000_00ff_u32.to_le_bytes()); // bV5BlueMask
    dib.extend_from_slice(&0xff00_0000_u32.to_le_bytes()); // bV5AlphaMask
    dib.extend_from_slice(&LCS_SRGB.to_le_bytes()); // bV5CSType
    for _ in 0..9 {
        dib.extend_from_slice(&0_i32.to_le_bytes()); // bV5Endpoints
    }
    for _ in 0..3 {
        dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5GammaRed/Green/Blue
    }
    dib.extend_from_slice(&LCS_GM_IMAGES.to_le_bytes()); // bV5Intent
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ProfileData
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5ProfileSize
    dib.extend_from_slice(&0_u32.to_le_bytes()); // bV5Reserved
    debug_assert_eq!(dib.len(), HEADER_SIZE);

    append_bottom_up_bgra_pixels(&mut dib, width, height, rgba);
    Ok(dib)
}

fn checked_rgba_dib_dimensions(
    width: usize,
    height: usize,
    rgba: &[u8],
) -> Result<(i32, i32, u32, usize), DragError> {
    if width == 0 || height == 0 || width.saturating_mul(height) > crate::media::MAX_IMAGE_PIXELS {
        return Err(DragError::Platform(
            "Image dimensions exceed safe DIB bounds".to_string(),
        ));
    }
    let expected_len = width
        .checked_mul(height)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| DragError::Platform("Image byte size overflow".to_string()))?;
    if rgba.len() != expected_len {
        return Err(DragError::Platform(
            "RGBA pixel buffer length mismatch".to_string(),
        ));
    }
    let width_i32 = i32::try_from(width)
        .map_err(|_| DragError::Platform("Image width overflow".to_string()))?;
    let height_i32 = i32::try_from(height)
        .map_err(|_| DragError::Platform("Image height overflow".to_string()))?;
    let image_size_u32 = u32::try_from(expected_len)
        .map_err(|_| DragError::Platform("Image size overflow".to_string()))?;
    Ok((width_i32, height_i32, image_size_u32, expected_len))
}

fn append_bottom_up_bgra_pixels(dib: &mut Vec<u8>, width: usize, height: usize, rgba: &[u8]) {
    let row_bytes = width * 4;
    for y in (0..height).rev() {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        let (pixels, _) = row.as_chunks::<4>();
        for px in pixels {
            dib.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
    }
}

/// Returns `true` while an outbound native OS drag session is in progress.
#[must_use]
pub(crate) fn is_native_drag_active() -> bool {
    super::backend::is_native_drag_active()
}

/// Consumes and returns `true` once after a native outbound drag session ends
/// (needed on macOS where `beginDraggingSessionWithItems` is non-blocking so
/// `hide_on_blur` grace timers refresh when the drag actually finishes).
#[must_use]
pub(crate) fn take_native_drag_ended() -> bool {
    super::backend::take_native_drag_ended()
}

/// Starts a native OS outbound drag-and-drop session for `payload`.
///
/// # Errors
/// Returns [`DragError`] if the platform drag session cannot be started.
pub(crate) fn start_native_drag(
    payload: DragPayload,
    pointer_pos: eframe::egui::Pos2,
) -> Result<DragOutcome, DragError> {
    super::backend::start_native_drag(payload, pointer_pos)
}
