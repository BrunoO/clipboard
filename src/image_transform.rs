//! Pure, bounded RGBA image transformations shared by Rhai image scripts and built-in actions.
//!
//! All operations remain 100% safe Rust and guard output dimensions against `MAX_IMAGE_PIXELS`
//! so user scripts and built-in presets cannot allocate unbounded image buffers.

use crate::db::{ClipboardItem, ItemKind};
use crate::icons;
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

    pub(crate) fn daltonize(&mut self, simulation: &[f64; 9], correction: &[f64; 9]) {
        apply_daltonize(&mut self.inner, simulation, correction);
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

fn apply_daltonize(img: &mut RgbaImage, simulation: &[f64; 9], correction: &[f64; 9]) {
    for px in img.pixels_mut() {
        let r = f64::from(px[0]);
        let g = f64::from(px[1]);
        let b = f64::from(px[2]);
        let sim_r = simulation[0].mul_add(r, simulation[1].mul_add(g, simulation[2] * b));
        let sim_g = simulation[3].mul_add(r, simulation[4].mul_add(g, simulation[5] * b));
        let sim_b = simulation[6].mul_add(r, simulation[7].mul_add(g, simulation[8] * b));
        let err_r = r - sim_r;
        let err_g = g - sim_g;
        let err_b = b - sim_b;
        let out_r =
            r + correction[0].mul_add(err_r, correction[1].mul_add(err_g, correction[2] * err_b));
        let out_g =
            g + correction[3].mul_add(err_r, correction[4].mul_add(err_g, correction[5] * err_b));
        let out_b =
            b + correction[6].mul_add(err_r, correction[7].mul_add(err_g, correction[8] * err_b));
        px[0] = clamp_u8(out_r);
        px[1] = clamp_u8(out_g);
        px[2] = clamp_u8(out_b);
    }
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

/// Categories for organizing built-in image actions in menus and the Workbench catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageTransformCategory {
    ResizeOptimize,
    CleanupFraming,
    Orientation,
    Accessibility,
    DeveloperExport,
}

impl ImageTransformCategory {
    pub(crate) const ALL: [Self; 5] = [
        Self::ResizeOptimize,
        Self::CleanupFraming,
        Self::Orientation,
        Self::Accessibility,
        Self::DeveloperExport,
    ];

    #[must_use]
    pub(crate) fn label(self) -> &'static str {
        let cats = &crate::i18n::current().image_transform_categories;
        match self {
            Self::ResizeOptimize => &cats.resize_optimize,
            Self::CleanupFraming => &cats.cleanup_framing,
            Self::Orientation => &cats.orientation,
            Self::Accessibility => &cats.accessibility,
            Self::DeveloperExport => &cats.developer_export,
        }
    }
}

/// Result of executing a built-in image action.
pub(crate) enum ImageTransformOutput {
    Image {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    Text(String),
}

macro_rules! define_image_transforms {
    (
        $(
            $variant:ident : $id:literal, $category:ident,
            label($label:ident), tooltip($tooltip:ident)
        ),* $(,)?
    ) => {
        /// Built-in one-click image actions, reusable from the card menu, Workbench, and Quick Look.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum ImageTransform {
            $( $variant, )*
        }

        impl ImageTransform {
            pub(crate) const ALL: &[Self] = &[ $( Self::$variant, )* ];

            /// Unique machine identifier for this action (never localized).
            #[must_use]
            pub(crate) const fn id(self) -> &'static str {
                match self {
                    $( Self::$variant => $id, )*
                }
            }

            /// Resolves a built-in image action from its stable machine identifier.
            #[must_use]
            pub(crate) fn from_id(id: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|t| t.id() == id)
            }

            #[must_use]
            pub(crate) fn label(self) -> &'static str {
                let tr = &crate::i18n::current().image_transforms;
                match self {
                    $( Self::$variant => &tr.$label, )*
                }
            }

            #[must_use]
            pub(crate) const fn category(self) -> ImageTransformCategory {
                match self {
                    $( Self::$variant => ImageTransformCategory::$category, )*
                }
            }

            #[must_use]
            pub(crate) fn tooltip(self) -> &'static str {
                let tt = &crate::i18n::current().image_transform_tooltips;
                match self {
                    $( Self::$variant => &tt.$tooltip, )*
                }
            }
        }
    };
}

define_image_transforms!(
    DownscaleRetina50: "downscale_retina_50", ResizeOptimize,
        label(downscale_retina_50), tooltip(downscale_retina_50),
    FitMax1280: "fit_max_1280", ResizeOptimize,
        label(fit_max_1280), tooltip(fit_max_1280),
    FitMax800: "fit_max_800", ResizeOptimize,
        label(fit_max_800), tooltip(fit_max_800),
    AutoTrimBorders: "auto_trim_borders", CleanupFraming,
        label(auto_trim_borders), tooltip(auto_trim_borders),
    PresentationFrame: "presentation_frame", CleanupFraming,
        label(presentation_frame), tooltip(presentation_frame),
    FlattenWhite: "flatten_white", CleanupFraming,
        label(flatten_white), tooltip(flatten_white),
    FlattenDark: "flatten_dark", CleanupFraming,
        label(flatten_dark), tooltip(flatten_dark),
    Rotate90Cw: "rotate_90_cw", Orientation,
        label(rotate_90_cw), tooltip(rotate_90_cw),
    Rotate90Ccw: "rotate_90_ccw", Orientation,
        label(rotate_90_ccw), tooltip(rotate_90_ccw),
    FlipHorizontal: "flip_horizontal", Orientation,
        label(flip_horizontal), tooltip(flip_horizontal),
    Grayscale: "grayscale", Accessibility,
        label(grayscale), tooltip(grayscale),
    WhiteboardBw: "whiteboard_bw", Accessibility,
        label(whiteboard_bw), tooltip(whiteboard_bw),
    InvertColors: "invert_colors", Accessibility,
        label(invert_colors), tooltip(invert_colors),
    SimulateDeuteranopia: "simulate_deuteranopia", Accessibility,
        label(simulate_deuteranopia), tooltip(simulate_deuteranopia),
    SimulateProtanopia: "simulate_protanopia", Accessibility,
        label(simulate_protanopia), tooltip(simulate_protanopia),
    SimulateTritanopia: "simulate_tritanopia", Accessibility,
        label(simulate_tritanopia), tooltip(simulate_tritanopia),
    DaltonizeDeuteranopia: "daltonize_deuteranopia", Accessibility,
        label(daltonize_deuteranopia), tooltip(daltonize_deuteranopia),
    DaltonizeProtanopia: "daltonize_protanopia", Accessibility,
        label(daltonize_protanopia), tooltip(daltonize_protanopia),
    DaltonizeTritanopia: "daltonize_tritanopia", Accessibility,
        label(daltonize_tritanopia), tooltip(daltonize_tritanopia),
    CopyBase64DataUri: "copy_base64_data_uri", DeveloperExport,
        label(copy_base64_data_uri), tooltip(copy_base64_data_uri),
);

const SIM_DEUTERANOPIA: [f64; 9] = [0.625, 0.375, 0.0, 0.700, 0.300, 0.0, 0.0, 0.300, 0.700];
const SIM_PROTANOPIA: [f64; 9] = [0.567, 0.433, 0.0, 0.558, 0.442, 0.0, 0.0, 0.242, 0.758];
const SIM_TRITANOPIA: [f64; 9] = [0.950, 0.050, 0.0, 0.0, 0.433, 0.567, 0.0, 0.475, 0.525];
const CORRECTION_RED_GREEN: [f64; 9] = [0.0, 0.0, 0.0, 0.7, 1.0, 0.0, 0.7, 0.0, 1.0];
const CORRECTION_BLUE_YELLOW: [f64; 9] = [1.0, 0.7, 0.7, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

impl ImageTransform {
    /// Whether this action is relevant for `item` (only image entries with suitable dimensions).
    #[must_use]
    pub(crate) fn applies_to(self, item: &ClipboardItem) -> bool {
        if item.kind != ItemKind::Image {
            return false;
        }
        let width = item.width.unwrap_or(0);
        let height = item.height.unwrap_or(0);
        match self {
            Self::DownscaleRetina50 => width >= 1200 || height >= 1200,
            Self::FitMax1280 => width > 1280 || height > 1280,
            Self::FitMax800 => width > 800 || height > 800,
            Self::PresentationFrame => {
                let padded_w = width.saturating_add(48);
                let padded_h = height.saturating_add(48);
                padded_w > 0
                    && padded_h > 0
                    && (padded_w as usize).saturating_mul(padded_h as usize)
                        <= media::MAX_IMAGE_PIXELS
            }
            _ => true,
        }
    }

    /// Confirmation toast shown after copying this action's output.
    #[must_use]
    pub(crate) fn toast_success(self) -> String {
        format!(
            "{} {}",
            icons::CHECK,
            crate::i18n::fmt1(
                &crate::i18n::current().toasts.copied_script_result,
                self.label()
            )
        )
    }

    /// Executes this built-in action on PNG bytes without mutating the stored original.
    pub(crate) fn apply(self, png_bytes: &[u8]) -> Result<ImageTransformOutput, String> {
        if self == Self::CopyBase64DataUri {
            let encoded = crate::transform::base64_encode(png_bytes);
            return Ok(ImageTransformOutput::Text(format!(
                "data:image/png;base64,{encoded}"
            )));
        }

        let mut img = TransformImage::from_png(png_bytes)?;
        match self {
            Self::DownscaleRetina50 => {
                img.scale(0.5)?;
                img.sharpen(1.0, 2)?;
            }
            Self::FitMax1280 => img.resize_to_fit(1280, 1280)?,
            Self::FitMax800 => img.resize_to_fit(800, 800)?,
            Self::AutoTrimBorders => img.auto_crop(8),
            Self::PresentationFrame => {
                img.pad(24, 0, 0, 0, 0)?;
                img.round_corners(16);
            }
            Self::FlattenWhite => img.flatten(255, 255, 255),
            Self::FlattenDark => img.flatten(30, 30, 30),
            Self::Rotate90Cw => img.rotate90(),
            Self::Rotate90Ccw => img.rotate270(),
            Self::FlipHorizontal => img.flip_horizontal(),
            Self::Grayscale => img.grayscale(),
            Self::WhiteboardBw => {
                img.contrast(25.0);
                img.threshold(150);
            }
            Self::InvertColors => img.invert(),
            Self::SimulateDeuteranopia => img.color_matrix(&SIM_DEUTERANOPIA)?,
            Self::SimulateProtanopia => img.color_matrix(&SIM_PROTANOPIA)?,
            Self::SimulateTritanopia => img.color_matrix(&SIM_TRITANOPIA)?,
            Self::DaltonizeDeuteranopia => {
                img.daltonize(&SIM_DEUTERANOPIA, &CORRECTION_RED_GREEN);
            }
            Self::DaltonizeProtanopia => {
                img.daltonize(&SIM_PROTANOPIA, &CORRECTION_RED_GREEN);
            }
            Self::DaltonizeTritanopia => {
                img.daltonize(&SIM_TRITANOPIA, &CORRECTION_BLUE_YELLOW);
            }
            Self::CopyBase64DataUri => unreachable!(),
        }
        let (width, height, rgba) = img.into_rgba_parts();
        Ok(ImageTransformOutput::Image {
            width,
            height,
            rgba,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_rgba(width: usize, height: usize, rgba: &[u8]) -> Vec<u8> {
        media::rgba_to_png(width, height, rgba).unwrap()
    }

    fn run_image(transform: ImageTransform, png: &[u8]) -> (usize, usize, Vec<u8>) {
        match transform.apply(png).unwrap() {
            ImageTransformOutput::Image {
                width,
                height,
                rgba,
            } => (width, height, rgba),
            ImageTransformOutput::Text(_) => panic!("expected image output"),
        }
    }

    #[test]
    fn test_transform_image_dimensions_and_get_pixel() {
        let png = media::rgba_to_png(2, 1, &[1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        let img = TransformImage::from_png(&png).unwrap();
        assert_eq!((img.width(), img.height()), (2, 1));
        assert_eq!(img.get_pixel(1, 0), Ok([5, 6, 7, 8]));
        assert!(img.get_pixel(2, 0).is_err());
    }

    #[test]
    fn test_builtin_image_transform_applicability_and_metadata() {
        let small = crate::test_support::image_item(800, 600);
        assert!(!ImageTransform::DownscaleRetina50.applies_to(&small));
        assert!(!ImageTransform::FitMax1280.applies_to(&small));
        assert!(!ImageTransform::FitMax800.applies_to(&small));
        assert!(ImageTransform::PresentationFrame.applies_to(&small));
        assert!(ImageTransform::CopyBase64DataUri.applies_to(&small));

        let hd = crate::test_support::image_item(1280, 1000);
        assert!(ImageTransform::DownscaleRetina50.applies_to(&hd));
        assert!(!ImageTransform::FitMax1280.applies_to(&hd));
        assert!(ImageTransform::FitMax800.applies_to(&hd));

        let wide = crate::test_support::image_item(1281, 900);
        assert!(ImageTransform::FitMax1280.applies_to(&wide));

        let text = crate::test_support::text_item("not an image");
        for transform in ImageTransform::ALL {
            assert!(!transform.applies_to(&text));
            assert_ne!(transform.label(), "");
            assert_ne!(transform.tooltip(), "");
            assert_ne!(transform.category().label(), "");
        }
        for transform in ImageTransform::ALL {
            assert_ne!(transform.id(), "");
            assert_eq!(ImageTransform::from_id(transform.id()), Some(*transform));
        }
        assert_eq!(ImageTransform::from_id("not_a_real_action"), None);
    }

    #[test]
    fn test_builtin_resize_orientation_and_cleanup_actions() {
        let large = png_rgba(1200, 800, &vec![255_u8; 1200 * 800 * 4]);
        let (w, h, _) = run_image(ImageTransform::DownscaleRetina50, &large);
        assert_eq!((w, h), (600, 400));

        let wide = png_rgba(1400, 700, &vec![255_u8; 1400 * 700 * 4]);
        let (w, h, _) = run_image(ImageTransform::FitMax1280, &wide);
        assert_eq!((w, h), (1280, 640));
        let (w, h, _) = run_image(ImageTransform::FitMax800, &wide);
        assert_eq!((w, h), (800, 400));

        // 2x1 horizontal pixels: red left, green right.
        let two = png_rgba(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        let (w, h, cw) = run_image(ImageTransform::Rotate90Cw, &two);
        assert_eq!((w, h), (1, 2));
        assert_eq!(&cw[0..4], &[255, 0, 0, 255]);
        assert_eq!(&cw[4..8], &[0, 255, 0, 255]);
        let (_, _, ccw) = run_image(ImageTransform::Rotate90Ccw, &two);
        assert_eq!(&ccw[0..4], &[0, 255, 0, 255]);
        assert_eq!(&ccw[4..8], &[255, 0, 0, 255]);
        let (w, h, flipped) = run_image(ImageTransform::FlipHorizontal, &two);
        assert_eq!((w, h), (2, 1));
        assert_eq!(&flipped[0..4], &[0, 255, 0, 255]);
        assert_eq!(&flipped[4..8], &[255, 0, 0, 255]);

        // 3x3 white with a red center: auto-trim keeps only the center pixel.
        let mut bordered = vec![255_u8; 3 * 3 * 4];
        bordered[16..20].copy_from_slice(&[255, 0, 0, 255]);
        let bordered_png = png_rgba(3, 3, &bordered);
        let (w, h, cropped) = run_image(ImageTransform::AutoTrimBorders, &bordered_png);
        assert_eq!((w, h), (1, 1));
        assert_eq!(cropped, [255, 0, 0, 255]);

        // Presentation frame adds 24 px transparent padding and rounds corners.
        let opaque = png_rgba(4, 4, &[255, 0, 0, 255].repeat(4 * 4));
        let (w, h, framed) = run_image(ImageTransform::PresentationFrame, &opaque);
        assert_eq!((w, h), (52, 52));
        assert_eq!(framed[3], 0);
        let center = ((26 * 52) + 26) * 4;
        assert_eq!(&framed[center..center + 4], &[255, 0, 0, 255]);

        let semi = png_rgba(1, 1, &[255, 0, 0, 128]);
        let (_, _, white) = run_image(ImageTransform::FlattenWhite, &semi);
        assert_eq!(white, [255, 127, 127, 255]);
        let (_, _, dark) = run_image(ImageTransform::FlattenDark, &semi);
        assert_eq!(dark[3], 255);
        assert_ne!(dark, white);
    }

    #[test]
    fn test_builtin_tone_colorblind_and_data_uri_actions() {
        let pixel = png_rgba(1, 1, &[10, 20, 30, 40]);
        let (_, _, inverted) = run_image(ImageTransform::InvertColors, &pixel);
        assert_eq!(inverted, [245, 235, 225, 40]);
        let (_, _, gray) = run_image(ImageTransform::Grayscale, &pixel);
        assert_eq!(gray[0], gray[1]);
        assert_eq!(gray[1], gray[2]);
        assert_eq!(gray[3], 40);
        let (_, _, bw) = run_image(ImageTransform::WhiteboardBw, &pixel);
        assert!(matches!(bw[0], 0 | 255));
        assert_eq!(bw[0], bw[1]);
        assert_eq!(bw[1], bw[2]);

        let red = png_rgba(1, 1, &[255, 0, 0, 255]);
        let (_, _, sim) = run_image(ImageTransform::SimulateDeuteranopia, &red);
        assert_eq!(sim, [159, 179, 0, 255]);
        let (_, _, daltonized) = run_image(ImageTransform::DaltonizeDeuteranopia, &red);
        assert_eq!(daltonized[3], 255);
        assert_ne!(daltonized, sim);
        assert_ne!(daltonized, red);

        let uri = match ImageTransform::CopyBase64DataUri.apply(b"abc").unwrap() {
            ImageTransformOutput::Text(text) => text,
            ImageTransformOutput::Image { .. } => panic!("expected text output"),
        };
        assert_eq!(uri, "data:image/png;base64,YWJj");
    }
}
