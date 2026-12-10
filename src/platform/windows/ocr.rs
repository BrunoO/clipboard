//! Windows Runtime (`Windows.Media.Ocr`) offline image text extraction.

#![deny(unsafe_code)]

use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

static OCR_SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

pub(in crate::platform) fn supports_image_ocr() -> bool {
    *OCR_SUPPORTED.get_or_init(|| OcrEngine::TryCreateFromUserProfileLanguages().is_ok())
}

pub(in crate::platform) fn extract_text_from_png(png_bytes: &[u8]) -> Result<String, String> {
    if png_bytes.is_empty() {
        return Err("Image payload is empty".to_string());
    }

    let (width, height, rgba) =
        crate::media::png_to_rgba(png_bytes).map_err(|e| format!("Failed to decode PNG: {e}"))?;
    let (width, height, mut bgra) = crate::media::prepare_rgba_for_ocr(width, height, rgba);

    let (chunks, _) = bgra.as_chunks_mut::<4>();
    for pixel in chunks {
        pixel.swap(0, 2);
    }

    let width_i32 =
        i32::try_from(width).map_err(|_| "Image width exceeds integer limit".to_string())?;
    let height_i32 =
        i32::try_from(height).map_err(|_| "Image height exceeds integer limit".to_string())?;

    let writer =
        DataWriter::new().map_err(|e| format!("Failed to create Windows DataWriter: {e}"))?;
    writer
        .WriteBytes(&bgra)
        .map_err(|e| format!("Failed to write image buffer: {e}"))?;
    let buffer = writer
        .DetachBuffer()
        .map_err(|e| format!("Failed to detach image buffer: {e}"))?;

    let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        width_i32,
        height_i32,
        BitmapAlphaMode::Premultiplied,
    )
    .map_err(|e| format!("Failed to create SoftwareBitmap: {e}"))?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| format!("No OCR language pack installed for user profile: {e}"))?;

    let op = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| format!("Failed to start OCR operation: {e}"))?;

    let result = op
        .join()
        .map_err(|e| format!("OCR recognition failed: {e}"))?;

    // Preserve line breaks via `result.Lines()` instead of `result.Text()` (which joins lines with spaces).
    let lines_text = result.Lines().ok().and_then(|lines| {
        let mut out = Vec::new();
        for line in lines {
            let line_str = line.Text().ok()?.to_string_lossy();
            let trimmed = line_str.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
        (!out.is_empty()).then(|| out.join("\n"))
    });

    if let Some(joined) = lines_text {
        return Ok(joined);
    }

    let text = result
        .Text()
        .map_err(|e| format!("Failed to retrieve OCR text: {e}"))?
        .to_string_lossy();

    Ok(text.replace("\r\n", "\n"))
}
