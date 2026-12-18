//! Pure, bounded RGBA image transformations shared by Rhai image scripts and built-in actions.
//!
//! All operations remain 100% safe Rust and guard output dimensions against `MAX_IMAGE_PIXELS`
//! so user scripts and built-in presets cannot allocate unbounded image buffers.

use crate::media;
use image::RgbaImage;

/// RGBA image handle used by both the Rhai `Image` type and built-in image transformations.
#[derive(Debug, Clone)]
pub(crate) struct TransformImage {
    inner: RgbaImage,
}

impl TransformImage {
    pub(crate) fn from_png(png_bytes: &[u8]) -> Result<Self, String> {
        let (width, height, rgba) =
            media::png_to_rgba(png_bytes).map_err(|e| format!("Failed to decode image: {e}"))?;
        let w = u32::try_from(width).map_err(|_| "Image width exceeds u32".to_string())?;
        let h = u32::try_from(height).map_err(|_| "Image height exceeds u32".to_string())?;
        let inner = image::ImageBuffer::from_raw(w, h, rgba)
            .ok_or_else(|| "Invalid RGBA buffer dimensions".to_string())?;
        Ok(Self { inner })
    }

    pub(crate) fn into_rgba_parts(self) -> (usize, usize, Vec<u8>) {
        let width = self.inner.width() as usize;
        let height = self.inner.height() as usize;
        (width, height, self.inner.into_raw())
    }

    pub(crate) fn width(&self) -> u32 {
        self.inner.width()
    }

    pub(crate) fn height(&self) -> u32 {
        self.inner.height()
    }

    pub(crate) fn get_pixel(&self, x: i64, y: i64) -> Result<[u8; 4], String> {
        let ux = u32::try_from(x)
            .ok()
            .filter(|&v| v < self.inner.width())
            .ok_or_else(|| "get_pixel x is out of bounds".to_string())?;
        let uy = u32::try_from(y)
            .ok()
            .filter(|&v| v < self.inner.height())
            .ok_or_else(|| "get_pixel y is out of bounds".to_string())?;
        let px = self.inner.get_pixel(ux, uy);
        Ok([px[0], px[1], px[2], px[3]])
    }

    pub(crate) fn grayscale(&mut self) {
        apply_grayscale(&mut self.inner);
    }

    pub(crate) fn threshold(&mut self, level: i64) {
        apply_threshold(&mut self.inner, level);
    }

    pub(crate) fn invert(&mut self) {
        for px in self.inner.pixels_mut() {
            px[0] = 255 - px[0];
            px[1] = 255 - px[1];
            px[2] = 255 - px[2];
        }
    }

    pub(crate) fn brighten(&mut self, value: i64) {
        let clamped = i32::try_from(value.clamp(-255, 255)).unwrap_or(0);
        self.inner = image::imageops::brighten(&self.inner, clamped);
    }

    pub(crate) fn contrast(&mut self, value: f64) {
        #[allow(
            clippy::cast_possible_truncation,
            reason = "value is clamped to [-100.0, 100.0] before casting to f32"
        )]
        let clamped = value.clamp(-100.0, 100.0) as f32;
        self.inner = image::imageops::contrast(&self.inner, clamped);
    }

    pub(crate) fn hue_rotate(&mut self, degrees: i64) {
        let deg = i32::try_from(degrees.rem_euclid(360)).unwrap_or(0);
        self.inner = image::imageops::huerotate(&self.inner, deg);
    }

    pub(crate) fn flatten(&mut self, r: i64, g: i64, b: i64) {
        apply_flatten(
            &mut self.inner,
            clamp_i64_u8(r),
            clamp_i64_u8(g),
            clamp_i64_u8(b),
        );
    }

    pub(crate) fn color_matrix(&mut self, matrix: &[f64]) -> Result<(), String> {
        if matrix.len() != 9 && matrix.len() != 12 {
            return Err("color_matrix expects an array of 9 (3x3) or 12 (3x4) numbers".to_string());
        }
        if matrix.iter().any(|value| !value.is_finite()) {
            return Err("color_matrix elements must be finite numbers".to_string());
        }
        let m = matrix;
        let (r_row, g_row, b_row) = if m.len() == 9 {
            (
                [m[0], m[1], m[2], 0.0],
                [m[3], m[4], m[5], 0.0],
                [m[6], m[7], m[8], 0.0],
            )
        } else {
            (
                [m[0], m[1], m[2], m[3]],
                [m[4], m[5], m[6], m[7]],
                [m[8], m[9], m[10], m[11]],
            )
        };
        for px in self.inner.pixels_mut() {
            let r = f64::from(px[0]);
            let g = f64::from(px[1]);
            let b = f64::from(px[2]);
            px[0] = dot_channel(r_row, r, g, b);
            px[1] = dot_channel(g_row, r, g, b);
            px[2] = dot_channel(b_row, r, g, b);
        }
        Ok(())
    }

    pub(crate) fn flip_horizontal(&mut self) {
        self.inner = image::imageops::flip_horizontal(&self.inner);
    }

    pub(crate) fn flip_vertical(&mut self) {
        self.inner = image::imageops::flip_vertical(&self.inner);
    }

    pub(crate) fn rotate90(&mut self) {
        self.inner = image::imageops::rotate90(&self.inner);
    }

    pub(crate) fn rotate180(&mut self) {
        self.inner = image::imageops::rotate180(&self.inner);
    }

    pub(crate) fn rotate270(&mut self) {
        self.inner = image::imageops::rotate270(&self.inner);
    }

    pub(crate) fn resize(&mut self, width: i64, height: i64) -> Result<(), String> {
        let (w, h) = validate_target_dimensions(width, height)?;
        self.inner =
            image::imageops::resize(&self.inner, w, h, image::imageops::FilterType::Triangle);
        Ok(())
    }

    pub(crate) fn scale(&mut self, factor: f64) -> Result<(), String> {
        if !factor.is_finite() || factor <= 0.0 {
            return Err("scale factor must be a positive finite number".to_string());
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "factor is validated positive/finite and resulting dimensions are checked against MAX_IMAGE_PIXELS"
        )]
        let target_w = (f64::from(self.inner.width()) * factor).round().max(1.0) as i64;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "factor is validated positive/finite and resulting dimensions are checked against MAX_IMAGE_PIXELS"
        )]
        let target_h = (f64::from(self.inner.height()) * factor).round().max(1.0) as i64;
        let (w, h) = validate_target_dimensions(target_w, target_h)?;
        self.inner =
            image::imageops::resize(&self.inner, w, h, image::imageops::FilterType::Triangle);
        Ok(())
    }

    pub(crate) fn crop(&mut self, x: i64, y: i64, width: i64, height: i64) -> Result<(), String> {
        let ux = u32::try_from(x).map_err(|_| "crop x must be non-negative".to_string())?;
        let uy = u32::try_from(y).map_err(|_| "crop y must be non-negative".to_string())?;
        let (uw, uh) = validate_target_dimensions(width, height)?;
        if ux >= self.inner.width() || uy >= self.inner.height() {
            return Err("crop origin is outside image bounds".to_string());
        }
        let clamped_w = uw.min(self.inner.width() - ux);
        let clamped_h = uh.min(self.inner.height() - uy);
        self.inner =
            image::imageops::crop_imm(&self.inner, ux, uy, clamped_w, clamped_h).to_image();
        Ok(())
    }

    pub(crate) fn resize_to_fit(&mut self, max_width: i64, max_height: i64) -> Result<(), String> {
        let (max_w, max_h) = validate_target_dimensions(max_width, max_height)?;
        let src_w = self.inner.width();
        let src_h = self.inner.height();
        if src_w <= max_w && src_h <= max_h {
            return Ok(());
        }
        let ratio = (f64::from(max_w) / f64::from(src_w)).min(f64::from(max_h) / f64::from(src_h));
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "ratio is strictly positive and <= 1.0, and output is clamped to [1, max]"
        )]
        let target_w = (f64::from(src_w) * ratio)
            .round()
            .clamp(1.0, f64::from(max_w)) as u32;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "ratio is strictly positive and <= 1.0, and output is clamped to [1, max]"
        )]
        let target_h = (f64::from(src_h) * ratio)
            .round()
            .clamp(1.0, f64::from(max_h)) as u32;
        self.inner = image::imageops::resize(
            &self.inner,
            target_w,
            target_h,
            image::imageops::FilterType::Triangle,
        );
        Ok(())
    }

    pub(crate) fn pad(&mut self, px: i64, r: i64, g: i64, b: i64, a: i64) -> Result<(), String> {
        let pad_px = u32::try_from(px).map_err(|_| "pad size must be non-negative".to_string())?;
        if pad_px == 0 {
            return Ok(());
        }
        let delta = i64::from(pad_px)
            .checked_mul(2)
            .ok_or_else(|| "pad size overflows dimensions".to_string())?;
        let new_w = i64::from(self.inner.width())
            .checked_add(delta)
            .ok_or_else(|| "pad width overflows dimensions".to_string())?;
        let new_h = i64::from(self.inner.height())
            .checked_add(delta)
            .ok_or_else(|| "pad height overflows dimensions".to_string())?;
        let (tw, th) = validate_target_dimensions(new_w, new_h)?;
        let bg = image::Rgba([
            clamp_i64_u8(r),
            clamp_i64_u8(g),
            clamp_i64_u8(b),
            clamp_i64_u8(a),
        ]);
        let mut canvas = RgbaImage::from_pixel(tw, th, bg);
        image::imageops::replace(
            &mut canvas,
            &self.inner,
            i64::from(pad_px),
            i64::from(pad_px),
        );
        self.inner = canvas;
        Ok(())
    }

    pub(crate) fn auto_crop(&mut self, tolerance: i64) {
        apply_auto_crop(&mut self.inner, clamp_i64_u8(tolerance));
    }

    pub(crate) fn round_corners(&mut self, radius: i64) {
        if let Ok(r) = u32::try_from(radius) {
            apply_round_corners(&mut self.inner, r);
        }
    }

    pub(crate) fn blur(&mut self, sigma: f64) -> Result<(), String> {
        if !sigma.is_finite() || sigma < 0.0 {
            return Err("blur sigma must be a non-negative finite number".to_string());
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "sigma is clamped to [0.0, 25.0] before casting to f32"
        )]
        let clamped = sigma.clamp(0.0, 25.0) as f32;
        self.inner = image::imageops::fast_blur(&self.inner, clamped);
        Ok(())
    }

    pub(crate) fn sharpen(&mut self, sigma: f64, threshold: i64) -> Result<(), String> {
        if !sigma.is_finite() || sigma < 0.0 {
            return Err("sharpen sigma must be a non-negative finite number".to_string());
        }
        #[allow(
            clippy::cast_possible_truncation,
            reason = "sigma is clamped to [0.0, 25.0] before casting to f32"
        )]
        let clamped_sigma = sigma.clamp(0.0, 25.0) as f32;
        let clamped_threshold = i32::try_from(threshold.clamp(0, 255)).unwrap_or(0);
        self.inner = image::imageops::unsharpen(&self.inner, clamped_sigma, clamped_threshold);
        Ok(())
    }

    pub(crate) fn pixelate(&mut self, block_size: i64) {
        let block = u32::try_from(block_size.clamp(2, 256)).unwrap_or(8);
        let (w, h) = (self.inner.width(), self.inner.height());
        apply_pixelate_region(&mut self.inner, 0, 0, w, h, block);
    }

    pub(crate) fn pixelate_rect(
        &mut self,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
        block_size: i64,
    ) {
        let block = u32::try_from(block_size.clamp(2, 256)).unwrap_or(8);
        if let Some((x0, y0, x1, y1)) =
            clamp_image_rect(self.inner.width(), self.inner.height(), x, y, width, height)
        {
            apply_pixelate_region(&mut self.inner, x0, y0, x1, y1, block);
        }
    }

    #[allow(
        clippy::too_many_arguments,
        reason = "Rhai fill_rect mirrors x, y, width, height, and RGBA components"
    )]
    pub(crate) fn fill_rect(
        &mut self,
        x: i64,
        y: i64,
        width: i64,
        height: i64,
        red: i64,
        green: i64,
        blue: i64,
        alpha: i64,
    ) {
        let color = image::Rgba([
            clamp_i64_u8(red),
            clamp_i64_u8(green),
            clamp_i64_u8(blue),
            clamp_i64_u8(alpha),
        ]);
        if let Some((x0, y0, x1, y1)) =
            clamp_image_rect(self.inner.width(), self.inner.height(), x, y, width, height)
        {
            for py in y0..y1 {
                for px in x0..x1 {
                    self.inner.put_pixel(px, py, color);
                }
            }
        }
    }
}

fn validate_target_dimensions(width: i64, height: i64) -> Result<(u32, u32), String> {
    let w = u32::try_from(width)
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(|| "image width must be positive".to_string())?;
    let h = u32::try_from(height)
        .ok()
        .filter(|&v| v > 0)
        .ok_or_else(|| "image height must be positive".to_string())?;
    if (w as usize).saturating_mul(h as usize) > media::MAX_IMAGE_PIXELS {
        return Err(format!(
            "target image dimensions ({w}x{h}) exceed maximum safe limit"
        ));
    }
    Ok((w, h))
}

fn apply_grayscale(img: &mut RgbaImage) {
    for px in img.pixels_mut() {
        let r = u32::from(px[0]);
        let g = u32::from(px[1]);
        let b = u32::from(px[2]);
        // ITU-R BT.709 luminance preserving alpha.
        let luma = (2126 * r + 7152 * g + 722 * b + 5000) / 10_000;
        let y = u8::try_from(luma).unwrap_or(255);
        px[0] = y;
        px[1] = y;
        px[2] = y;
    }
}

fn apply_threshold(img: &mut RgbaImage, level: i64) {
    let threshold = u8::try_from(level.clamp(0, 255)).unwrap_or(128);
    for px in img.pixels_mut() {
        let r = u32::from(px[0]);
        let g = u32::from(px[1]);
        let b = u32::from(px[2]);
        let luma = u8::try_from((2126 * r + 7152 * g + 722 * b + 5000) / 10_000).unwrap_or(255);
        let v = if luma >= threshold { 255 } else { 0 };
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
}

const fn dot_channel(row: [f64; 4], r: f64, g: f64, b: f64) -> u8 {
    let v = row[2].mul_add(b, row[1].mul_add(g, row[0].mul_add(r, row[3])));
    clamp_u8(v)
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "value is rounded and clamped to [0.0, 255.0]"
)]
const fn clamp_u8(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

fn clamp_i64_u8(v: i64) -> u8 {
    u8::try_from(v.clamp(0, 255)).unwrap_or(0)
}

fn clamp_image_rect(
    img_w: u32,
    img_h: u32,
    x: i64,
    y: i64,
    width: i64,
    height: i64,
) -> Option<(u32, u32, u32, u32)> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let max_x = i64::from(img_w);
    let max_y = i64::from(img_h);
    let x0 = x.clamp(0, max_x);
    let y0 = y.clamp(0, max_y);
    let x1 = x.saturating_add(width).clamp(0, max_x);
    let y1 = y.saturating_add(height).clamp(0, max_y);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    Some((
        u32::try_from(x0).ok()?,
        u32::try_from(y0).ok()?,
        u32::try_from(x1).ok()?,
        u32::try_from(y1).ok()?,
    ))
}

fn apply_flatten(img: &mut RgbaImage, bg_r: u8, bg_g: u8, bg_b: u8) {
    let br = u16::from(bg_r);
    let bg = u16::from(bg_g);
    let bb = u16::from(bg_b);
    for px in img.pixels_mut() {
        let a = u16::from(px[3]);
        let inv = 255 - a;
        px[0] = u8::try_from((u16::from(px[0]) * a + br * inv + 127) / 255).unwrap_or(255);
        px[1] = u8::try_from((u16::from(px[1]) * a + bg * inv + 127) / 255).unwrap_or(255);
        px[2] = u8::try_from((u16::from(px[2]) * a + bb * inv + 127) / 255).unwrap_or(255);
        px[3] = 255;
    }
}

fn pixel_within_tolerance(px: image::Rgba<u8>, bg: image::Rgba<u8>, tol: u8) -> bool {
    px[0].abs_diff(bg[0]) <= tol
        && px[1].abs_diff(bg[1]) <= tol
        && px[2].abs_diff(bg[2]) <= tol
        && px[3].abs_diff(bg[3]) <= tol
}

fn apply_auto_crop(img: &mut RgbaImage, tol: u8) {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return;
    }
    let bg = *img.get_pixel(0, 0);
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0_u32;
    let mut max_y = 0_u32;
    for y in 0..h {
        for x in 0..w {
            if !pixel_within_tolerance(*img.get_pixel(x, y), bg, tol) {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }
    if min_x > max_x || min_y > max_y {
        return;
    }
    let crop_w = max_x - min_x + 1;
    let crop_h = max_y - min_y + 1;
    *img = image::imageops::crop_imm(img, min_x, min_y, crop_w, crop_h).to_image();
}

fn apply_round_corners(img: &mut RgbaImage, radius: u32) {
    let (w, h) = (img.width(), img.height());
    let max_r = w.min(h) / 2;
    let r = radius.min(max_r);
    if r == 0 {
        return;
    }
    let rf = f64::from(r);
    for y in 0..h {
        let dy = if y < r {
            rf - (f64::from(y) + 0.5)
        } else if y >= h - r {
            (f64::from(y) + 0.5) - f64::from(h - r)
        } else {
            continue;
        };
        for x in 0..w {
            let dx = if x < r {
                rf - (f64::from(x) + 0.5)
            } else if x >= w - r {
                (f64::from(x) + 0.5) - f64::from(w - r)
            } else {
                continue;
            };
            let dist = dx.hypot(dy);
            if dist > rf - 0.5 {
                let coverage = (rf + 0.5 - dist).clamp(0.0, 1.0);
                let px = img.get_pixel_mut(x, y);
                px[3] = clamp_u8(f64::from(px[3]) * coverage);
            }
        }
    }
}

fn apply_pixelate_region(img: &mut RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32, block: u32) {
    let mut by = y0;
    while by < y1 {
        let y_end = by.saturating_add(block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let x_end = bx.saturating_add(block).min(x1);
            let mut sum = [0_u64; 4];
            let mut count = 0_u64;
            for y in by..y_end {
                for x in bx..x_end {
                    let px = img.get_pixel(x, y);
                    sum[0] += u64::from(px[0]);
                    sum[1] += u64::from(px[1]);
                    sum[2] += u64::from(px[2]);
                    sum[3] += u64::from(px[3]);
                    count += 1;
                }
            }
            if let (Some(r), Some(g), Some(b), Some(a)) = (
                sum[0].checked_div(count),
                sum[1].checked_div(count),
                sum[2].checked_div(count),
                sum[3].checked_div(count),
            ) {
                let avg = image::Rgba([
                    u8::try_from(r).unwrap_or(255),
                    u8::try_from(g).unwrap_or(255),
                    u8::try_from(b).unwrap_or(255),
                    u8::try_from(a).unwrap_or(255),
                ]);
                for y in by..y_end {
                    for x in bx..x_end {
                        img.put_pixel(x, y, avg);
                    }
                }
            }
            bx = x_end;
        }
        by = y_end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_transform_image_dimensions_and_get_pixel() {
        let png = media::rgba_to_png(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let img = TransformImage::from_png(&png).unwrap();
        assert_eq!((img.width(), img.height()), (2, 1));
        assert_eq!(img.get_pixel(1, 0), Ok([5, 6, 7, 8]));
        assert!(img.get_pixel(2, 0).is_err());
    }
}
