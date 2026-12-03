//! Flare's icon (assets/icon.svg, rendered to assets/icon.png), built into the exe so the tray and
//! windows never need an image file next to it. The exe's own icon comes from assets/flare.ico (build.rs).
use std::sync::OnceLock;

const PNG: &[u8] = include_bytes!("../assets/icon.png");

fn source() -> &'static image::RgbaImage {
    static IMG: OnceLock<image::RgbaImage> = OnceLock::new();
    IMG.get_or_init(|| image::load_from_memory(PNG).map(|i| i.to_rgba8()).unwrap_or_else(|_| image::RgbaImage::new(1, 1)))
}

/// RGBA pixels, `size`×`size`.
pub fn rgba(size: u32) -> Vec<u8> {
    let img = source();
    if img.width() == size {
        return img.as_raw().clone();
    }
    image::imageops::resize(img, size, size, image::imageops::FilterType::Lanczos3).into_raw()
}

pub fn hicon(size: u32) -> isize {
    crate::service::rgba_icon(&rgba(size), size)
}
