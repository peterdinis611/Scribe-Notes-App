//! Explicit raster conversion between PNG, JPEG, WebP, GIF and BMP.

use image::codecs::bmp::BmpEncoder;
use image::codecs::gif::GifEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::{CompressionType, FilterType as PngFilterType, PngEncoder};
use image::codecs::webp::WebPEncoder;
use image::{DynamicImage, ExtendedColorType, ImageEncoder, Rgb, RgbImage};
use std::io::Cursor;

use crate::{downscale, looks_like_svg, normalize_ext, DEFAULT_JPEG_QUALITY, MAX_INPUT_BYTES};

/// Optional conversion controls. `max_edge == 0` keeps the original size.
#[derive(Debug, Clone, Copy)]
pub struct ConvertOptions {
    pub jpeg_quality: u8,
    pub max_edge: u32,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            jpeg_quality: DEFAULT_JPEG_QUALITY,
            max_edge: 0,
        }
    }
}

/// Raster targets the converter can write.
pub const CONVERT_TARGET_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp"];

#[derive(Debug, Clone)]
pub struct ConvertedImage {
    pub bytes: Vec<u8>,
    pub extension: String,
}

fn flatten_rgb(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    let mut rgb = RgbImage::new(rgba.width(), rgba.height());
    for (x, y, pixel) in rgba.enumerate_pixels() {
        let [r, g, b, a] = pixel.0;
        let alpha = a as u16;
        let blend =
            |channel: u8| -> u8 { (((channel as u16) * alpha + 255 * (255 - alpha)) / 255) as u8 };
        rgb.put_pixel(x, y, Rgb([blend(r), blend(g), blend(b)]));
    }
    rgb
}

fn encode_target(img: &DynamicImage, target: &str, jpeg_quality: u8) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    match target {
        "jpg" => {
            let rgb = flatten_rgb(img);
            let mut encoder = JpegEncoder::new_with_quality(&mut out, jpeg_quality.clamp(40, 95));
            encoder
                .encode(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .map_err(|e| format!("JPEG encode: {e}"))?;
        }
        "png" => {
            let rgba = img.to_rgba8();
            let encoder = PngEncoder::new_with_quality(
                &mut out,
                CompressionType::Best,
                PngFilterType::Adaptive,
            );
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| format!("PNG encode: {e}"))?;
        }
        "webp" => {
            let rgba = img.to_rgba8();
            let encoder = WebPEncoder::new_lossless(&mut out);
            encoder
                .write_image(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| format!("WebP encode: {e}"))?;
        }
        "gif" => {
            let rgba = img.to_rgba8();
            let mut encoder = GifEncoder::new(&mut out);
            encoder
                .encode(
                    rgba.as_raw(),
                    rgba.width(),
                    rgba.height(),
                    ExtendedColorType::Rgba8,
                )
                .map_err(|e| format!("GIF encode: {e}"))?;
        }
        "bmp" => {
            let rgb = flatten_rgb(img);
            let encoder = BmpEncoder::new(&mut out);
            encoder
                .write_image(
                    rgb.as_raw(),
                    rgb.width(),
                    rgb.height(),
                    ExtendedColorType::Rgb8,
                )
                .map_err(|e| format!("BMP encode: {e}"))?;
        }
        other => return Err(format!("Nepodporovaný cieľový formát: {other}")),
    }
    Ok(out.into_inner())
}

/// Decode a raster (first frame if animated) and write `target_ext`.
pub fn convert_image_bytes(bytes: &[u8], target_ext: &str) -> Result<ConvertedImage, String> {
    convert_image_bytes_with(bytes, target_ext, ConvertOptions::default())
}

/// Decode a raster and write `target_ext`, optionally resizing and setting JPEG quality.
pub fn convert_image_bytes_with(
    bytes: &[u8],
    target_ext: &str,
    options: ConvertOptions,
) -> Result<ConvertedImage, String> {
    if bytes.is_empty() {
        return Err("Prázdny obrázok".into());
    }
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(format!(
            "Obrázok je príliš veľký (max {} MB)",
            MAX_INPUT_BYTES / (1024 * 1024)
        ));
    }

    let target = normalize_ext(target_ext);
    if !matches!(target.as_str(), "png" | "jpg" | "webp" | "gif" | "bmp") {
        return Err(format!(
            "Cieľový formát musí byť PNG, JPEG, WebP, GIF alebo BMP (nie {target_ext})."
        ));
    }

    if looks_like_svg(bytes) {
        return Err("SVG sa v tomto konvertore nemení. Uložte ho ako PNG alebo JPEG inde.".into());
    }

    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("Nepodarilo sa načítať obrázok: {e}"))?;
    let img = downscale(img, options.max_edge);
    let encoded = encode_target(&img, &target, options.jpeg_quality)?;
    if encoded.is_empty() {
        return Err("Konverzia vrátila prázdny súbor.".into());
    }
    Ok(ConvertedImage {
        bytes: encoded,
        extension: target,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, ImageFormat, Rgba};

    fn alpha_png() -> Vec<u8> {
        let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(24, 16, |x, _| {
            Rgba([20, 80, 200, if x < 12 { 255 } else { 90 }])
        });
        let mut out = Cursor::new(Vec::new());
        DynamicImage::ImageRgba8(img)
            .write_to(&mut out, ImageFormat::Png)
            .unwrap();
        out.into_inner()
    }

    #[test]
    fn converts_png_to_jpeg_webp_gif_and_bmp() {
        let raw = alpha_png();
        for target in ["jpg", "webp", "gif", "bmp", "png"] {
            let converted = convert_image_bytes(&raw, target).unwrap();
            assert_eq!(converted.extension, target);
            let decoded = image::load_from_memory(&converted.bytes).unwrap();
            assert_eq!(decoded.width(), 24);
            assert_eq!(decoded.height(), 16);
        }
    }

    #[test]
    fn jpeg_alias_and_svg_reject() {
        let raw = alpha_png();
        let jpeg = convert_image_bytes(&raw, "jpeg").unwrap();
        assert_eq!(jpeg.extension, "jpg");
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"></svg>"#;
        assert!(convert_image_bytes(svg, "png").is_err());
    }

    #[test]
    fn rejects_unknown_target() {
        let raw = alpha_png();
        assert!(convert_image_bytes(&raw, "tiff").is_err());
    }

    #[test]
    fn max_edge_downscales_long_side() {
        let raw = alpha_png();
        let converted = convert_image_bytes_with(
            &raw,
            "png",
            ConvertOptions {
                jpeg_quality: 80,
                max_edge: 12,
            },
        )
        .unwrap();
        let decoded = image::load_from_memory(&converted.bytes).unwrap();
        assert_eq!(decoded.width(), 12);
        assert_eq!(decoded.height(), 8);
    }
}
