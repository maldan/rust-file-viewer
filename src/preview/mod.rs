//! Preview payloads derived from archive entry kind + bytes.

mod image;
mod text;

pub use image::{decode_image, RgbaImage};
pub use text::{looks_like_text_kind, try_decode_text};

pub const PREVIEW_TEX_SLOT: u32 = 3;
pub const TEXT_PREVIEW_MAX: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum Preview {
    None,
    Unsupported { kind: String },
    Text { body: String },
    Image { rgba: RgbaImage },
    Error(String),
}

pub fn build_preview(kind: &str, data: &[u8]) -> Preview {
    let kind_l = kind.to_ascii_lowercase();

    if looks_like_text_kind(&kind_l) {
        return match try_decode_text(data, TEXT_PREVIEW_MAX) {
            Ok(body) => Preview::Text { body },
            Err(e) => Preview::Error(e),
        };
    }

    if looks_like_image_kind(&kind_l) || image::sniff_image(data) {
        return match decode_image(data) {
            Ok(rgba) => Preview::Image { rgba },
            Err(e) => Preview::Error(e),
        };
    }

    Preview::Unsupported {
        kind: kind.to_string(),
    }
}

fn looks_like_image_kind(kind: &str) -> bool {
    matches!(
        kind,
        "texture"
            | "image"
            | "png"
            | "jpeg"
            | "jpg"
            | "gif"
            | "webp"
            | "bmp"
            | "tga"
            | "dds"
    )
}
