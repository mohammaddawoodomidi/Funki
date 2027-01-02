// SPDX-License-Identifier: MIT
// Copyright (c) 2026 MDO. Part of Funki; see LICENSE and NOTICE.
//! Vector pictures (SVG) are drawn once into an ordinary bitmap, so the rest of the app treats
//! them like any other picture. Nothing outside the file is read or fetched: no linked files, no
//! web addresses, no scripts. Pictures stored inside the file (`data:` links) are drawn. Text is
//! drawn with the program's own fonts plus the fonts installed on the computer.

use eframe::egui::ColorImage;
use resvg::{tiny_skia, usvg};
use std::sync::LazyLock;

/// Chooses fonts for SVG text. The font list is built when the first picture with text needs it:
/// Inter and Vazirmatn (built in, so text always has a face) and then the installed fonts.
static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(|| {
    usvg::FontdbResolver::new(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        for bytes in [super::theme::INTER_REGULAR, super::theme::INTER_BOLD, super::theme::VAZIR_REGULAR, super::theme::VAZIR_BOLD] {
            db.load_font_data(bytes.to_vec());
        }
        // Names an SVG may ask for when the computer lacks them.
        for set in [usvg::fontdb::Database::set_serif_family, usvg::fontdb::Database::set_sans_serif_family, usvg::fontdb::Database::set_monospace_family] {
            set(&mut db, "Inter");
        }
        db
    })
});

pub enum Error {
    TooLarge,
    Unsupported,
}

/// The longest side, in pixels, of the bitmap an SVG is drawn into.
const TARGET_SIDE: f32 = 1600.0;
/// Small vector pictures are drawn at most this many times larger than their stated size.
const MAX_UPSCALE: f32 = 4.0;

/// Whether the file is an SVG: by its name, or by the first bytes for files without a clear name.
pub fn looks_like_svg(name: &std::path::Path, head: &[u8]) -> bool {
    let ext = name.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if ext == "svg" || ext == "svgz" {
        return true;
    }
    let text = String::from_utf8_lossy(&head[..head.len().min(1024)]);
    text.contains("<svg")
}

/// Draws SVG `data` and returns the pixels and the size the picture states for itself.
pub fn render(data: &[u8], max_pixels: u64) -> Result<(ColorImage, [u32; 2]), Error> {
    // Pictures stored inside the file are drawn. The default would also read any file an
    // `<image href>` names, so links to files and web addresses are skipped.
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            resolve_data: usvg::ImageHrefResolver::default_data_resolver(),
            resolve_string: Box::new(|_, _, _| None),
        },
        font: &*FONTS,
    };
    let options = usvg::Options { font_family: "Inter".to_owned(), ..usvg::Options::default() };
    let tree = usvg::Tree::from_data(data, &options, &resolvers).map_err(|_| Error::Unsupported)?;
    let size = tree.size();
    let (w, h) = (size.width(), size.height());
    if !(w.is_finite() && h.is_finite() && w >= 1.0 && h >= 1.0) {
        return Err(Error::Unsupported);
    }
    let scale = (TARGET_SIDE / w.max(h)).clamp(0.01, MAX_UPSCALE);
    let (pw, ph) = ((w * scale).ceil().max(1.0), (h * scale).ceil().max(1.0));
    if (pw as u64) * (ph as u64) > max_pixels {
        return Err(Error::TooLarge);
    }
    let mut pixmap = tiny_skia::Pixmap::new(pw as u32, ph as u32).ok_or(Error::TooLarge)?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let image = ColorImage::from_rgba_premultiplied([pw as usize, ph as usize], pixmap.data());
    Ok((image, [w.round() as u32, h.round() as u32]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED_SQUARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect x="0" y="0" width="20" height="20" fill="#ff0000"/></svg>"##;

    #[test]
    fn draws_shapes_and_reports_the_stated_size() {
        let Ok((image, original)) = render(RED_SQUARE.as_bytes(), 64_000_000) else { panic!("should draw") };
        assert_eq!(original, [40, 20]);
        // Small pictures are drawn at most 4 times larger, keeping the 2:1 shape.
        assert_eq!(image.width(), 160);
        assert_eq!(image.height(), 80);
        let left = image[(10, image.height() / 2)];
        let right = image[(image.width() - 10, image.height() / 2)];
        assert_eq!((left.r(), left.g(), left.b(), left.a()), (255, 0, 0, 255));
        assert_eq!(right.a(), 0, "the empty half stays transparent");
    }

    #[test]
    fn large_pictures_are_drawn_no_larger_than_the_target() {
        let big = r#"<svg xmlns="http://www.w3.org/2000/svg" width="6400" height="3200"/>"#;
        let Ok((image, original)) = render(big.as_bytes(), 64_000_000) else { panic!("should draw") };
        assert_eq!(original, [6400, 3200]);
        assert_eq!((image.width(), image.height()), (1600, 800));
    }

    #[test]
    fn rejects_broken_and_oversized_files() {
        assert!(matches!(render(b"<svg", 1_000), Err(Error::Unsupported)));
        assert!(matches!(render(b"hello", 1_000), Err(Error::Unsupported)));
        assert!(matches!(render(RED_SQUARE.as_bytes(), 100), Err(Error::TooLarge)));
        let empty = r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="0"/>"#;
        assert!(matches!(render(empty.as_bytes(), 1_000_000), Err(Error::Unsupported)));
    }

    #[test]
    fn external_files_are_never_read() {
        let linked = r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image xlink:href="/etc/passwd" width="10" height="10"/></svg>"#;
        let Ok((image, _)) = render(linked.as_bytes(), 64_000_000) else { panic!("should draw") };
        assert!((0..image.height()).all(|y| (0..image.width()).all(|x| image[(x, y)].a() == 0)));
    }

    #[test]
    fn text_is_drawn_with_the_built_in_fonts() {
        let with_text = r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60"><text x="5" y="45" font-size="40" font-family="NoSuchFont" fill="#000">Hg</text></svg>"##;
        let Ok((image, _)) = render(with_text.as_bytes(), 64_000_000) else { panic!("should draw") };
        let inked = (0..image.height()).flat_map(|y| (0..image.width()).map(move |x| (x, y))).filter(|p| image[*p].a() > 128).count();
        assert!(inked > 500, "text should leave ink, got {inked} pixels");
    }

    #[test]
    fn pictures_inside_the_file_are_drawn_but_linked_ones_are_not() {
        // A 1x1 red PNG.
        let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
        let inside = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="10" height="10"><image width="10" height="10" xlink:href="data:image/png;base64,{png}"/></svg>"#);
        let Ok((image, _)) = render(inside.as_bytes(), 64_000_000) else { panic!("should draw") };
        let (w, h) = (image.width(), image.height());
        let middle = image[(w / 2, h / 2)];
        assert!(middle.r() > 200 && middle.g() < 60 && middle.a() == 255, "{middle:?}");
    }

    #[test]
    fn compressed_svg_files_are_drawn() {
        // The red square above, gzip-compressed (.svgz).
        let packed: [u8; 118] = [0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0x55, 0xcc, 0x4b, 0x0e, 0xc2, 0x30, 0x0c, 0x84, 0xe1, 0xab, 0x58, 0xc3, 0xbe, 0xb6, 0x02, 0x2b, 0x14, 0xe7, 0x32, 0xd0, 0x3c, 0xa4, 0xf0, 0x50, 0x6b, 0xe1, 0xf6, 0xf6, 0x04, 0xc4, 0x86, 0xcd, 0x2c, 0x46, 0x9f, 0xfe, 0xb8, 0xbe, 0x0a, 0x6d, 0xb7, 0x7e, 0x5f, 0x15, 0xd5, 0xec, 0x79, 0x66, 0x76, 0xf7, 0xc9, 0x8f, 0xd3, 0x63, 0x29, 0x1c, 0x44, 0x84, 0x87, 0x00, 0x79, 0xbb, 0x5a, 0x55, 0x9c, 0x04, 0x54, 0xe7, 0x56, 0xaa, 0x29, 0x82, 0x20, 0xc5, 0x65, 0xbe, 0x18, 0x6d, 0x8a, 0xf1, 0xef, 0xdf, 0xfd, 0xc1, 0xf0, 0x0f, 0x29, 0xb7, 0xde, 0x15, 0x87, 0x9c, 0x47, 0x51, 0xc0, 0x29, 0x7e, 0xb2, 0xe9, 0x0d, 0x59, 0x89, 0x84, 0x2b, 0x7e, 0x00, 0x00, 0x00];
        let Ok((image, original)) = render(&packed, 64_000_000) else { panic!("should draw") };
        assert_eq!(original, [40, 20]);
        assert_eq!(image[(10, image.height() / 2)].r(), 255);
    }

    #[test]
    fn recognises_svg_by_name_or_content() {
        assert!(looks_like_svg(std::path::Path::new("a.SVG"), b""));
        assert!(looks_like_svg(std::path::Path::new("m1"), b"<?xml version='1.0'?><svg"));
        assert!(!looks_like_svg(std::path::Path::new("m1"), b"\x89PNG"));
    }
}
