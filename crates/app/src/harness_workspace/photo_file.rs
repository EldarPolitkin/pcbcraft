//! Import a user's desktop photograph as a portable connector thumbnail.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader};
use pcbcraft_engine::harness::wiring::{MAX_PHOTO_SIDE, MAX_PICTURE};
use std::{
    io::{Cursor, Read},
    path::Path,
};

/// Read a regular PNG or JPEG with a bounded file size before opening its decoder.
pub(super) fn read_photo(path: &Path) -> Result<String, String> {
    const MAX_FILE: u64 = 32 * 1024 * 1024;
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() || metadata.len() > MAX_FILE {
        return Err("Choose a PNG or JPEG file up to 32 MiB.".into());
    }
    let mut bytes = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_FILE {
        return Err("The photo exceeds 32 MiB.".into());
    }
    normalize(&bytes)
}

/// Apply camera orientation and retain aspect ratio. Reduce resolution until the PNG fits the harness record.
fn normalize(bytes: &[u8]) -> Result<String, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("Choose a PNG or JPEG connector photo.".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 64 * 1024 * 1024 {
        return Err("Choose a photo of up to 64 megapixels.".into());
    }
    let orientation = decoder.orientation().map_err(|e| e.to_string())?;
    let mut source = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    source.apply_orientation(orientation);
    let mut side = MAX_PHOTO_SIDE.min(source.width().max(source.height()));
    loop {
        let small = source.thumbnail(side, side).into_rgba8();
        let mut png = Cursor::new(Vec::new());
        small.write_to(&mut png, ImageFormat::Png).map_err(|e| e.to_string())?;
        let bytes = png.into_inner();
        if bytes.len().div_ceil(3) * 4 <= MAX_PICTURE {
            return Ok(STANDARD.encode(bytes));
        }
        side = (side * 3 / 4).max(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connector_photo_import_accepts_png_and_camera_jpeg() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let mut input = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(1800, 900).write_to(&mut input, format).unwrap();
            let normalized = normalize(input.get_ref()).unwrap();
            assert!(normalized.len() <= MAX_PICTURE);
            let photo = image::load_from_memory_with_format(&STANDARD.decode(normalized).unwrap(), ImageFormat::Png).unwrap();
            assert_eq!((photo.width(), photo.height()), (768, 384));
        }
        assert!(normalize(b"broken photo").is_err());
    }
}
