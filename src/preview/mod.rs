//! Preview payloads derived from archive entry kind + bytes.

mod image;
mod mesh;
mod text;

pub use image::{decode_image, DecodedImage};
pub use mesh::{decode_mesh, looks_like_mesh_kind, sniff_mesh, MeshPreview};
pub use text::{looks_like_text_kind, try_decode_text};

pub const PREVIEW_TEX_SLOT: u32 = 3;
pub const TEXT_PREVIEW_MAX: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum Preview {
    None,
    /// Decode / prepare running on a worker thread.
    Loading,
    Unsupported { kind: String },
    Text,
    Image {
        /// Texture / display size (may be downscaled).
        width: u32,
        height: u32,
        /// Original pixel size before preview downscale.
        src_width: u32,
        src_height: u32,
    },
    Mesh {
        vertices: usize,
        triangles: usize,
    },
    Error(String),
}

/// Result of building a preview off the UI thread.
pub enum PreviewReady {
    Unsupported { kind: String },
    Text { body: String },
    Image(DecodedImage),
    Mesh(mega_render::Mesh),
    Error(String),
}

pub fn build_preview_ready(kind: &str, data: &[u8]) -> PreviewReady {
    let kind_l = kind.to_ascii_lowercase();

    if looks_like_mesh_kind(&kind_l) || sniff_mesh(data) {
        return match decode_mesh(data) {
            Ok(mesh) => PreviewReady::Mesh(mesh),
            Err(e) => PreviewReady::Error(e),
        };
    }

    // Images: prefer MIME `image/*`, then legacy bare types / sniff.
    if looks_like_image_kind(&kind_l) || image::sniff_image(data) {
        return match decode_image(data) {
            Ok(img) => PreviewReady::Image(img),
            Err(e) => PreviewReady::Error(e),
        };
    }

    if looks_like_text_kind(&kind_l) {
        return match try_decode_text(data, TEXT_PREVIEW_MAX) {
            Ok(body) => PreviewReady::Text { body },
            Err(e) => PreviewReady::Error(e),
        };
    }

    PreviewReady::Unsupported {
        kind: kind.to_string(),
    }
}

fn looks_like_image_kind(kind: &str) -> bool {
    if kind.starts_with("image/") {
        return true;
    }
    // Legacy bare kinds still used in older archives.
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
            | "ico"
            | "tiff"
            | "tif"
    )
}
