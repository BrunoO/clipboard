use image::{DynamicImage, ImageBuffer, RgbaImage};
use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::io::Cursor;

pub(crate) const MAX_IMAGE_PIXELS: usize = 40_000_000; // Guard against decompression bombs (~40 MP)
const MAX_QR_CODES_PER_IMAGE: usize = 8;

/// Computes a fast, deterministic fingerprint for an RGBA image buffer.
/// Shared by the clipboard monitor and Paste Next writer for feedback-loop suppression.
#[must_use]
pub(crate) fn image_fingerprint(width: usize, height: usize, rgba: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write_usize(width);
    hasher.write_usize(height);
    hasher.write_usize(rgba.len());
    if rgba.len() <= 65536 {
        hasher.write(rgba);
    } else {
        hasher.write(&rgba[..16384]);
        let mid = rgba.len() / 2;
        hasher.write(&rgba[mid..mid + 16384]);
        hasher.write(&rgba[rgba.len() - 16384..]);
    }
    hasher.finish()
}

/// Domain error type for media encoding and decoding operations.
#[derive(Debug)]
pub(crate) enum MediaError {
    /// Dimension value exceeds the host system integer limits.
    DimensionOverflow,
    /// Image dimensions exceed the maximum safe decompression guard (~40 MP) or are zero.
    ExcessiveDimensions { width: usize, height: usize },
    /// Buffer length does not match width * height * 4 for RGBA format.
    InvalidBufferLength,
    /// Underling image codec error.
    Image(image::ImageError),
}

impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DimensionOverflow => write!(f, "Image dimensions exceed integer limits"),
            Self::ExcessiveDimensions { width, height } => {
                write!(
                    f,
                    "Image dimensions ({width}x{height}) exceed maximum safe limit of {MAX_IMAGE_PIXELS} pixels"
                )
            }
            Self::InvalidBufferLength => write!(f, "Invalid image dimensions or byte length"),
            Self::Image(err) => write!(f, "Image processing error: {err}"),
        }
    }
}

impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Image(err) => Some(err),
            _ => None,
        }
    }
}

impl From<image::ImageError> for MediaError {
    fn from(err: image::ImageError) -> Self {
        Self::Image(err)
    }
}

impl From<std::num::TryFromIntError> for MediaError {
    fn from(_: std::num::TryFromIntError) -> Self {
        Self::DimensionOverflow
    }
}

/// Encodes raw RGBA bytes into PNG format.
///
/// # Errors
/// Returns [`MediaError`] if the dimensions or buffer length are invalid, the image
/// exceeds the allocation guard, or PNG encoding fails.
pub(crate) fn rgba_to_png(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, MediaError> {
    if width.saturating_mul(height) > MAX_IMAGE_PIXELS {
        return Err(MediaError::ExcessiveDimensions { width, height });
    }
    let width_u32 = u32::try_from(width)?;
    let height_u32 = u32::try_from(height)?;

    let img: RgbaImage = ImageBuffer::from_raw(width_u32, height_u32, rgba.to_vec())
        .ok_or(MediaError::InvalidBufferLength)?;

    let mut png_bytes = Vec::new();
    img.write_to(&mut Cursor::new(&mut png_bytes), image::ImageFormat::Png)?;
    Ok(png_bytes)
}

/// Inspects only the PNG header and returns `Some((width, height))` iff the image has non-zero
/// dimensions within [`MAX_IMAGE_PIXELS`], without allocating a pixel buffer.
#[must_use]
pub(crate) fn png_dimensions_within_bounds(png_bytes: &[u8]) -> Option<(u32, u32)> {
    let (header_w, header_h) =
        image::ImageReader::with_format(Cursor::new(png_bytes), image::ImageFormat::Png)
            .into_dimensions()
            .ok()?;
    let width = usize::try_from(header_w).ok()?;
    let height = usize::try_from(header_h).ok()?;
    if width > 0 && height > 0 && width.saturating_mul(height) <= MAX_IMAGE_PIXELS {
        Some((header_w, header_h))
    } else {
        None
    }
}

/// Inspects only the PNG header and returns `true` iff the image has non-zero dimensions
/// within [`MAX_IMAGE_PIXELS`], without allocating a pixel buffer.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
#[must_use]
pub(crate) fn png_header_within_bounds(png_bytes: &[u8]) -> bool {
    png_dimensions_within_bounds(png_bytes).is_some()
}

/// Decodes a raw Windows DIB (`CF_DIB` / `CF_DIBV5`, i.e. a BMP without its 14-byte
/// `BITMAPFILEHEADER`) into `(width, height, png_bytes)`, enforcing [`MAX_IMAGE_PIXELS`]
/// before allocating any pixel buffer.
///
/// # Errors
/// Returns [`MediaError`] if the DIB header is truncated/malformed, dimensions exceed
/// [`MAX_IMAGE_PIXELS`], or BMP decoding / PNG encoding fails.
pub(crate) fn dib_to_png(dib_bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), MediaError> {
    const BMP_FILE_HEADER_LEN: usize = 14;
    const MAX_DIB_BYTES: usize = MAX_IMAGE_PIXELS * 4 + 65_536;

    if dib_bytes.len() < 12 || dib_bytes.len() > MAX_DIB_BYTES {
        return Err(MediaError::InvalidBufferLength);
    }

    let header_size = u32::from_le_bytes([dib_bytes[0], dib_bytes[1], dib_bytes[2], dib_bytes[3]]);
    let (width_u32, height_u32, color_table_bytes) = if header_size == 12 {
        let w = u32::from(u16::from_le_bytes([dib_bytes[4], dib_bytes[5]]));
        let h = u32::from(u16::from_le_bytes([dib_bytes[6], dib_bytes[7]]));
        let bit_count = u16::from_le_bytes([dib_bytes[10], dib_bytes[11]]);
        let palette = if bit_count <= 8 {
            (1_u32 << u32::from(bit_count)).saturating_mul(3)
        } else {
            0
        };
        (w, h, palette)
    } else if header_size >= 40 && dib_bytes.len() >= 40 {
        let raw_w = i32::from_le_bytes([dib_bytes[4], dib_bytes[5], dib_bytes[6], dib_bytes[7]]);
        let raw_h = i32::from_le_bytes([dib_bytes[8], dib_bytes[9], dib_bytes[10], dib_bytes[11]]);
        if raw_w <= 0 || raw_h == 0 {
            return Err(MediaError::InvalidBufferLength);
        }
        let w = raw_w.unsigned_abs();
        let h = raw_h.unsigned_abs();
        let bit_count = u16::from_le_bytes([dib_bytes[14], dib_bytes[15]]);
        let compression =
            u32::from_le_bytes([dib_bytes[16], dib_bytes[17], dib_bytes[18], dib_bytes[19]]);
        let clr_used =
            u32::from_le_bytes([dib_bytes[32], dib_bytes[33], dib_bytes[34], dib_bytes[35]]);
        let palette = if clr_used > 0 {
            clr_used.saturating_mul(4)
        } else if bit_count <= 8 {
            (1_u32 << u32::from(bit_count)).saturating_mul(4)
        } else if header_size == 40 && compression == 3 {
            // BI_BITFIELDS: 3 DWORD channel masks follow the 40-byte BITMAPINFOHEADER
            12
        } else if header_size == 40 && compression == 6 {
            // BI_ALPHABITFIELDS: 4 DWORD channel masks follow the 40-byte BITMAPINFOHEADER
            16
        } else {
            0
        };
        (w, h, palette)
    } else {
        return Err(MediaError::InvalidBufferLength);
    };

    let width = usize::try_from(width_u32)?;
    let height = usize::try_from(height_u32)?;
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_IMAGE_PIXELS {
        return Err(MediaError::ExcessiveDimensions { width, height });
    }

    let total_len = BMP_FILE_HEADER_LEN
        .checked_add(dib_bytes.len())
        .ok_or(MediaError::DimensionOverflow)?;
    let file_size_u32 = u32::try_from(total_len)?;
    let pixel_offset_u32 = u32::try_from(BMP_FILE_HEADER_LEN)?
        .checked_add(header_size)
        .and_then(|v| v.checked_add(color_table_bytes))
        .ok_or(MediaError::DimensionOverflow)?;

    let mut bmp = Vec::with_capacity(total_len);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&file_size_u32.to_le_bytes());
    bmp.extend_from_slice(&0_u32.to_le_bytes());
    bmp.extend_from_slice(&pixel_offset_u32.to_le_bytes());
    bmp.extend_from_slice(dib_bytes);

    let decoded = image::ImageReader::with_format(Cursor::new(bmp), image::ImageFormat::Bmp)
        .decode()?
        .to_rgba8();
    let decoded_w = decoded.width();
    let decoded_h = decoded.height();
    let png_bytes = rgba_to_png(
        usize::try_from(decoded_w)?,
        usize::try_from(decoded_h)?,
        decoded.as_raw(),
    )?;
    Ok((decoded_w, decoded_h, png_bytes))
}

/// Samples up to ~2,048 evenly spaced pixels and returns `true` when the image has a dark
/// background (mean relative luminance < 90 / 255), such as dark-mode IDE or terminal captures.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
#[must_use]
fn is_dark_rgba_image(rgba: &[u8]) -> bool {
    let pixel_count = rgba.len() / 4;
    if pixel_count == 0 {
        return false;
    }
    let stride = (pixel_count / 2048).max(1);
    let mut lum_sum: u64 = 0;
    let mut sampled: u64 = 0;
    let mut idx = 0_usize;
    while idx < pixel_count {
        let base = idx * 4;
        let r = u64::from(rgba[base]);
        let g = u64::from(rgba[base + 1]);
        let b = u64::from(rgba[base + 2]);
        lum_sum += (299 * r + 587 * g + 114 * b) / 1000;
        sampled += 1;
        idx += stride;
    }
    sampled > 0 && (lum_sum / sampled) < 90
}

/// Pre-processes an RGBA image buffer for offline OCR engines (notably `Windows.Media.Ocr`):
/// - Inverts RGB channels on dark-mode screenshots so OCR sees dark text on a light background.
/// - Upscales small/low-DPI captures (`< 1200 px` on both axes, capped at `8 MP`) by 2× using
///   bicubic (`CatmullRom`) filtering to improve small UI font legibility.
#[cfg_attr(not(any(target_os = "windows", test)), allow(dead_code))]
#[must_use]
pub(crate) fn prepare_rgba_for_ocr(
    width: usize,
    height: usize,
    mut rgba: Vec<u8>,
) -> (usize, usize, Vec<u8>) {
    const UPSCALE_MAX_AXIS: usize = 1200;
    const UPSCALE_MAX_PIXELS: usize = 8_000_000;

    let expected_len = width.checked_mul(height).and_then(|px| px.checked_mul(4));
    if expected_len != Some(rgba.len()) || width == 0 || height == 0 {
        return (width, height, rgba);
    }

    if is_dark_rgba_image(&rgba) {
        let (chunks, _) = rgba.as_chunks_mut::<4>();
        for px in chunks {
            px[0] = 255 - px[0];
            px[1] = 255 - px[1];
            px[2] = 255 - px[2];
            px[3] = 255;
        }
    }

    let upscaled_w = width.saturating_mul(2);
    let upscaled_h = height.saturating_mul(2);
    let upscaled_pixels = upscaled_w.saturating_mul(upscaled_h);
    if width < UPSCALE_MAX_AXIS
        && height < UPSCALE_MAX_AXIS
        && upscaled_pixels <= UPSCALE_MAX_PIXELS
    {
        if let (Ok(w_u32), Ok(h_u32), Ok(up_w_u32), Ok(up_h_u32)) = (
            u32::try_from(width),
            u32::try_from(height),
            u32::try_from(upscaled_w),
            u32::try_from(upscaled_h),
        ) {
            if let Some(img) = RgbaImage::from_raw(w_u32, h_u32, rgba.clone()) {
                let resized = image::imageops::resize(
                    &img,
                    up_w_u32,
                    up_h_u32,
                    image::imageops::FilterType::CatmullRom,
                );
                return (upscaled_w, upscaled_h, resized.into_raw());
            }
        }
    }

    (width, height, rgba)
}

/// Downscales an RGBA image buffer proportionally so neither axis exceeds `max_side`
/// (keeping both axes `>= 1 px`).
///
/// Used before uploading decoded images to GPU preview textures so ultra-wide or
/// ultra-tall captures (e.g., `32766×100` Excel/Power BI visuals) never exceed
/// `wgpu`'s `max_texture_dimension_2d` limit, while the lossless original PNG in
/// `SQLCipher` remains untouched.
#[must_use]
pub(crate) fn downscale_rgba_for_texture(
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    max_side: usize,
) -> (usize, usize, Vec<u8>) {
    let expected_len = width.checked_mul(height).and_then(|px| px.checked_mul(4));
    if max_side == 0
        || width == 0
        || height == 0
        || (width <= max_side && height <= max_side)
        || expected_len != Some(rgba.len())
    {
        return (width, height, rgba);
    }

    let (new_w, new_h) = if width >= height {
        let scaled_h =
            ((height as u128) * (max_side as u128) + (width as u128 / 2)) / (width as u128);
        let new_h = usize::try_from(scaled_h)
            .unwrap_or(max_side)
            .clamp(1, max_side);
        (max_side, new_h)
    } else {
        let scaled_w =
            ((width as u128) * (max_side as u128) + (height as u128 / 2)) / (height as u128);
        let new_w = usize::try_from(scaled_w)
            .unwrap_or(max_side)
            .clamp(1, max_side);
        (new_w, max_side)
    };

    if let (Ok(w_u32), Ok(h_u32), Ok(new_w_u32), Ok(new_h_u32)) = (
        u32::try_from(width),
        u32::try_from(height),
        u32::try_from(new_w),
        u32::try_from(new_h),
    ) {
        if let Some(img) = RgbaImage::from_raw(w_u32, h_u32, rgba) {
            let resized = image::imageops::resize(
                &img,
                new_w_u32,
                new_h_u32,
                image::imageops::FilterType::Triangle,
            );
            return (new_w, new_h, resized.into_raw());
        }
        return (width, height, Vec::new());
    }

    (width, height, rgba)
}

/// Decodes PNG bytes into (width, height, raw RGBA bytes), validating header dimensions
/// and applying decoder memory limits *before* allocating the pixel buffer.
///
/// # Errors
/// Returns [`MediaError`] if the PNG header is invalid, the image exceeds the allocation
/// guard, or decoding to RGBA fails.
pub(crate) fn png_to_rgba(png_bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), MediaError> {
    let (width, height, img) = decode_png(png_bytes)?;
    let rgba = img.to_rgba8();
    Ok((width, height, rgba.into_raw()))
}

/// Decodes QR payloads from a bounded PNG image.
///
/// QR detection runs on a grayscale image and is intentionally limited to the first
/// [`MAX_QR_CODES_PER_IMAGE`] detected grids to keep work bounded for noisy images.
///
/// # Errors
/// Returns [`MediaError`] if the PNG is invalid, exceeds the allocation guard, or cannot
/// be decoded.
pub(crate) fn decode_qr_codes_from_png(png_bytes: &[u8]) -> Result<Vec<String>, MediaError> {
    let (_, _, image) = decode_png(png_bytes)?;
    let grayscale = image.to_luma8();
    let mut prepared = rqrr::PreparedImage::prepare(grayscale);
    let grids = prepared.detect_grids();

    Ok(grids
        .iter()
        .take(MAX_QR_CODES_PER_IMAGE)
        .filter_map(|grid| grid.decode().ok().map(|(_, payload)| payload))
        .collect())
}

fn decode_png(png_bytes: &[u8]) -> Result<(usize, usize, DynamicImage), MediaError> {
    let (header_w, header_h) =
        image::ImageReader::with_format(Cursor::new(png_bytes), image::ImageFormat::Png)
            .into_dimensions()?;
    let width = usize::try_from(header_w)?;
    let height = usize::try_from(header_h)?;
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_IMAGE_PIXELS {
        return Err(MediaError::ExcessiveDimensions { width, height });
    }

    let mut reader =
        image::ImageReader::with_format(Cursor::new(png_bytes), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(
        u64::try_from(MAX_IMAGE_PIXELS)
            .unwrap_or(40_000_000)
            .saturating_mul(4),
    );
    reader.limits(limits);

    Ok((width, height, reader.decode()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_png_roundtrip() {
        // Create 2x2 RGBA image (Red, Green, Blue, White)
        let width = 2;
        let height = 2;
        let raw_rgba: Vec<u8> = vec![
            255, 0, 0, 255, // Red
            0, 255, 0, 255, // Green
            0, 0, 255, 255, // Blue
            255, 255, 255, 255, // White
        ];

        let png = rgba_to_png(width, height, &raw_rgba).expect("Encoding PNG failed");
        assert_eq!(&png[0..4], &[137, 80, 78, 71]);

        let (decoded_w, decoded_h, decoded_rgba) = png_to_rgba(&png).expect("Decoding PNG failed");
        assert_eq!(decoded_w, width);
        assert_eq!(decoded_h, height);
        assert_eq!(decoded_rgba, raw_rgba);
    }

    #[test]
    fn test_decode_qr_codes_from_png_finds_payload() {
        let payloads =
            decode_qr_codes_from_png(include_bytes!("../tests/fixtures/qr_hello_world.png"))
                .unwrap();
        assert_eq!(payloads.len(), 2, "unexpected QR payloads: {payloads:?}");
        assert!(payloads.iter().any(|payload| payload == "Hello"));
        assert!(payloads.iter().any(|payload| payload == "World"));
    }

    #[test]
    fn test_decode_qr_codes_from_png_returns_empty_when_no_qr_is_present() {
        let rgba = vec![255; 32 * 32 * 4];
        let png = rgba_to_png(32, 32, &rgba).unwrap();
        assert_eq!(
            decode_qr_codes_from_png(&png).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn test_oversized_image_rejected() {
        let err = rgba_to_png(10_000, 10_000, &[]).unwrap_err();
        assert!(matches!(
            err,
            MediaError::ExcessiveDimensions {
                width: 10_000,
                height: 10_000
            }
        ));
        assert!(err.to_string().contains("exceed maximum safe limit"));
    }

    #[test]
    fn test_invalid_buffer_length_rejected() {
        let err = rgba_to_png(2, 2, &[255, 0, 0]).unwrap_err();
        assert!(matches!(err, MediaError::InvalidBufferLength));
        assert_eq!(err.to_string(), "Invalid image dimensions or byte length");
    }

    #[test]
    fn test_png_decode_rejects_oversized_header_before_allocation() {
        // Minimal PNG signature + IHDR chunk declaring 10_000 x 10_000 (100 MP > 40 MP limit)
        // with no IDAT pixel data; must be rejected from header dimensions alone.
        let mut crafted = vec![
            137, 80, 78, 71, 13, 10, 26, 10, // PNG signature
            0, 0, 0, 13, // IHDR length = 13
            b'I', b'H', b'D', b'R',
        ];
        crafted.extend_from_slice(&10_000_u32.to_be_bytes());
        crafted.extend_from_slice(&10_000_u32.to_be_bytes());
        crafted.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
        crafted.extend_from_slice(&0xba4e_6227_u32.to_be_bytes()); // valid IHDR CRC-32
        crafted.extend_from_slice(&[0, 0, 0, 0, b'I', b'D', b'A', b'T', 0x35, 0xaf, 0x06, 0x1e]);
        crafted.extend_from_slice(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]);

        let err = png_to_rgba(&crafted).unwrap_err();
        assert!(matches!(
            err,
            MediaError::ExcessiveDimensions {
                width: 10_000,
                height: 10_000
            }
        ));
        assert!(
            err.to_string().contains("exceed maximum safe limit"),
            "Unexpected error: {err}"
        );
    }

    #[test]
    fn test_prepare_rgba_for_ocr_inverts_dark_and_upscales_small() {
        // Dark 10x10 image (RGB 20, 20, 25) should invert to bright (~235) and upscale 2x -> 20x20
        let dark_rgba = [20_u8, 20, 25, 255].repeat(10 * 10);
        let (w, h, out) = prepare_rgba_for_ocr(10, 10, dark_rgba);
        assert_eq!((w, h), (20, 20));
        assert_eq!(out.len(), 20 * 20 * 4);
        assert!(out[0] > 200 && out[1] > 200 && out[2] > 200);

        // Light 10x10 image (RGB 245, 245, 245) should stay bright (not inverted) and upscale 2x
        let light_rgba = [245_u8, 245, 245, 255].repeat(10 * 10);
        let (w, h, out) = prepare_rgba_for_ocr(10, 10, light_rgba);
        assert_eq!((w, h), (20, 20));
        assert!(out[0] > 200);

        // Large 1400x100 light image (>= 1200px wide) should NOT be upscaled
        let large_rgba = [240_u8, 240, 240, 255].repeat(1400 * 100);
        let (w, h, out) = prepare_rgba_for_ocr(1400, 100, large_rgba);
        assert_eq!((w, h), (1400, 100));
        assert_eq!(out.len(), 1400 * 100 * 4);
    }

    #[test]
    fn test_downscale_rgba_for_texture_clamps_oversized_axes() {
        // Ultra-wide image exceeding GPU max_texture_dimension_2d (e.g. 32766x20 -> 2048x1)
        let wide_rgba = [120_u8, 130, 140, 255].repeat(32_766 * 20);
        let (w, h, out) = downscale_rgba_for_texture(32_766, 20, wide_rgba, 2048);
        assert_eq!(w, 2048);
        assert!((1..=2048).contains(&h));
        assert_eq!(out.len(), w * h * 4);

        // Ultra-tall image (16x10000 -> clamped to height 2048, width >= 1)
        let tall_rgba = [60_u8, 70, 80, 255].repeat(16 * 10_000);
        let (w, h, out) = downscale_rgba_for_texture(16, 10_000, tall_rgba, 2048);
        assert_eq!(h, 2048);
        assert!((1..=2048).contains(&w));
        assert_eq!(out.len(), w * h * 4);

        // Already within bounds -> untouched
        let small_rgba = [10_u8, 20, 30, 255].repeat(320 * 240);
        let (w, h, out) = downscale_rgba_for_texture(320, 240, small_rgba, 2048);
        assert_eq!((w, h), (320, 240));
        assert_eq!(out.len(), 320 * 240 * 4);
    }

    fn build_uncompressed_dib(
        width: i32,
        height: i32,
        bit_count: u16,
        compression: u32,
    ) -> Vec<u8> {
        let mut dib = Vec::new();
        dib.extend_from_slice(&40_u32.to_le_bytes()); // biSize
        dib.extend_from_slice(&width.to_le_bytes());
        dib.extend_from_slice(&height.to_le_bytes());
        dib.extend_from_slice(&1_u16.to_le_bytes()); // biPlanes
        dib.extend_from_slice(&bit_count.to_le_bytes());
        dib.extend_from_slice(&compression.to_le_bytes());
        dib.extend_from_slice(&0_u32.to_le_bytes()); // biSizeImage
        dib.extend_from_slice(&0_i32.to_le_bytes()); // biXPelsPerMeter
        dib.extend_from_slice(&0_i32.to_le_bytes()); // biYPelsPerMeter
        dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrUsed
        dib.extend_from_slice(&0_u32.to_le_bytes()); // biClrImportant
        if compression == 3 {
            // BI_BITFIELDS masks: R, G, B
            dib.extend_from_slice(&0x00FF_0000_u32.to_le_bytes());
            dib.extend_from_slice(&0x0000_FF00_u32.to_le_bytes());
            dib.extend_from_slice(&0x0000_00FF_u32.to_le_bytes());
        }
        let w = width.unsigned_abs() as usize;
        let h = height.unsigned_abs() as usize;
        let bpp = usize::from(bit_count) / 8;
        let row_stride = (w * bpp).div_ceil(4) * 4;
        dib.resize(dib.len() + row_stride * h, 0x7F);
        dib
    }

    #[test]
    fn test_dib_to_png_valid_variants() {
        // 24-bit bottom-up 2x2
        let dib24 = build_uncompressed_dib(2, 2, 24, 0);
        let (w, h, png24) = dib_to_png(&dib24).expect("24-bit dib");
        assert_eq!((w, h), (2, 2));
        assert_eq!(png_dimensions_within_bounds(&png24), Some((2, 2)));

        // 32-bit top-down (negative height) 2x2
        let dib32_td = build_uncompressed_dib(2, -2, 32, 0);
        let (w, h, png32) = dib_to_png(&dib32_td).expect("32-bit top-down dib");
        assert_eq!((w, h), (2, 2));
        assert_eq!(png_dimensions_within_bounds(&png32), Some((2, 2)));

        // 32-bit BI_BITFIELDS (compression 3)
        let dib_bf = build_uncompressed_dib(2, 2, 32, 3);
        let (w, h, _) = dib_to_png(&dib_bf).expect("bitfields dib");
        assert_eq!((w, h), (2, 2));
    }

    #[test]
    fn test_dib_to_png_rejects_invalid_and_oversized() {
        assert!(matches!(
            dib_to_png(&[0_u8; 8]),
            Err(MediaError::InvalidBufferLength)
        ));
        // header_size = 40 but buffer truncated to 20 bytes
        let mut trunc = vec![0_u8; 20];
        trunc[0..4].copy_from_slice(&40_u32.to_le_bytes());
        assert!(matches!(
            dib_to_png(&trunc),
            Err(MediaError::InvalidBufferLength)
        ));

        // Zero width
        let zero_w = build_uncompressed_dib(0, 2, 24, 0);
        assert!(matches!(
            dib_to_png(&zero_w),
            Err(MediaError::InvalidBufferLength)
        ));

        // Dimension bomb: 20_000 x 20_000 = 400_000_000 > MAX_IMAGE_PIXELS
        let mut bomb = vec![0_u8; 40];
        bomb[0..4].copy_from_slice(&40_u32.to_le_bytes());
        bomb[4..8].copy_from_slice(&20_000_i32.to_le_bytes());
        bomb[8..12].copy_from_slice(&20_000_i32.to_le_bytes());
        bomb[12..14].copy_from_slice(&1_u16.to_le_bytes());
        bomb[14..16].copy_from_slice(&32_u16.to_le_bytes());
        assert!(matches!(
            dib_to_png(&bomb),
            Err(MediaError::ExcessiveDimensions {
                width: 20_000,
                height: 20_000
            })
        ));
    }

    #[test]
    fn test_png_dimensions_within_bounds() {
        assert_eq!(png_dimensions_within_bounds(b"invalid"), None);
        let png = rgba_to_png(3, 4, &[255_u8; 3 * 4 * 4]).expect("encode");
        assert_eq!(png_dimensions_within_bounds(&png), Some((3, 4)));

        // Mutate IHDR width to 100_000 (100_000 * 4 <= MAX_IMAGE_PIXELS, so test 100_000 x 1_000)
        let mut oversized = png;
        oversized[16..20].copy_from_slice(&100_000_u32.to_be_bytes());
        oversized[20..24].copy_from_slice(&1_000_u32.to_be_bytes());
        assert_eq!(png_dimensions_within_bounds(&oversized), None);
    }
}
