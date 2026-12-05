//! Images inside cards: parsing `[img:..]` / `[sound:..]` tokens and a small texture cache.
//! Images are decoded with the `image` crate (PNG, JPEG, GIF first frame, WebP) and downscaled
//! to at most 2048 px per side so a huge photo can never exhaust GPU texture limits.

use crate::htmltext::safe_media_name;
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

const MAX_IMAGE_FILE_BYTES: u64 = 40 << 20;
const MAX_TEXTURE_SIDE: u32 = 2048;
const MAX_CACHED: usize = 48;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seg<'a> {
    Text(&'a str),
    Image(&'a str),
    Sound(&'a str),
}

/// Split card text into text / image / sound segments (unterminated tokens stay plain text).
pub fn split_media(text: &str) -> Vec<Seg<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    loop {
        let img = rest.find("[img:");
        let snd = rest.find("[sound:");
        let (p, prefix, is_img) = match (img, snd) {
            (None, None) => break,
            (Some(a), None) => (a, "[img:", true),
            (None, Some(b)) => (b, "[sound:", false),
            (Some(a), Some(b)) => {
                if a <= b {
                    (a, "[img:", true)
                } else {
                    (b, "[sound:", false)
                }
            }
        };
        let after = &rest[p + prefix.len()..];
        match after.find(']') {
            Some(e) if e > 0 && !after[..e].contains('\n') => {
                if p > 0 {
                    out.push(Seg::Text(&rest[..p]));
                }
                let name = &after[..e];
                out.push(if is_img { Seg::Image(name) } else { Seg::Sound(name) });
                rest = &after[e + 1..];
            }
            _ => {
                out.push(Seg::Text(&rest[..p + prefix.len()]));
                rest = after;
            }
        }
    }
    if !rest.is_empty() {
        out.push(Seg::Text(rest));
    }
    out
}

#[derive(Default)]
pub struct MediaCache {
    textures: HashMap<PathBuf, Option<egui::TextureHandle>>,
}

impl MediaCache {
    pub fn clear(&mut self) {
        self.textures.clear();
    }

    /// Texture for `dir/name`, or `None` if the file is missing, unsafe or not a decodable image.
    pub fn texture(&mut self, ctx: &egui::Context, dir: &Path, name: &str) -> Option<&egui::TextureHandle> {
        if safe_media_name(name) != name {
            return None; // never follow names that could leave the media folder
        }
        let path = dir.join(name);
        if !self.textures.contains_key(&path) {
            if self.textures.len() >= MAX_CACHED {
                self.textures.clear();
            }
            let tex = load(ctx, &path);
            self.textures.insert(path.clone(), tex);
        }
        self.textures.get(&path).and_then(|t| t.as_ref())
    }
}

fn load(ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_IMAGE_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let mut img = image::load_from_memory(&bytes).ok()?;
    if img.width().max(img.height()) > MAX_TEXTURE_SIDE {
        img = img.resize(MAX_TEXTURE_SIDE, MAX_TEXTURE_SIDE, image::imageops::FilterType::Triangle);
    }
    let rgba = img.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ctx.load_texture(
        path.to_string_lossy(),
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_text_images_and_sounds() {
        let v = split_media("hello [img:a.png] world [sound:b.mp3]!");
        assert_eq!(
            v,
            vec![Seg::Text("hello "), Seg::Image("a.png"), Seg::Text(" world "), Seg::Sound("b.mp3"), Seg::Text("!")]
        );
    }

    #[test]
    fn plain_and_malformed_text_survive() {
        assert_eq!(split_media("no media"), vec![Seg::Text("no media")]);
        assert_eq!(split_media(""), Vec::<Seg>::new());
        let joined: String = split_media("a [img:oops").iter().map(|s| if let Seg::Text(t) = s { *t } else { "" }).collect();
        assert_eq!(joined, "a [img:oops");
        assert_eq!(split_media("[img:]"), vec![Seg::Text("[img:"), Seg::Text("]")]);
    }

    #[test]
    fn image_only_card() {
        assert_eq!(split_media("[img:x y.jpg]"), vec![Seg::Image("x y.jpg")]);
    }
}
