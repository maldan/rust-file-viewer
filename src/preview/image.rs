use image::GenericImageView;

/// Max edge length for preview textures (panel is far smaller than full photo).
const PREVIEW_MAX_EDGE: u32 = 1600;

#[derive(Debug, Clone)]
pub struct DecodedImage {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub src_width: u32,
    pub src_height: u32,
}

pub fn sniff_image(data: &[u8]) -> bool {
    if data.len() >= 8 && data.starts_with(&[0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n']) {
        return true;
    }
    if data.len() >= 3 && data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        return true;
    }
    if data.len() >= 6 && (data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")) {
        return true;
    }
    if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        return true;
    }
    if data.len() >= 2 && data.starts_with(b"BM") {
        return true;
    }
    false
}

pub fn decode_image(data: &[u8]) -> Result<DecodedImage, String> {
    let img = image::load_from_memory(data).map_err(|e| e.to_string())?;
    let (src_width, src_height) = img.dimensions();
    let img = if src_width > PREVIEW_MAX_EDGE || src_height > PREVIEW_MAX_EDGE {
        // Fast box-filter shrink — preview panel never needs full sensor resolution.
        img.thumbnail(PREVIEW_MAX_EDGE, PREVIEW_MAX_EDGE)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(DecodedImage {
        pixels: rgba.into_raw(),
        width,
        height,
        src_width,
        src_height,
    })
}
