//! Pictures placed on top of a clip, such as a logo or a watermark, and the named presets that
//! remember them. Positions and sizes are fractions of the exported frame, so the same preset
//! fits any resolution and the vertical 9:16 crop.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Largest side kept when an image is imported. Bigger pictures are scaled down.
const MAX_SIDE: u32 = 2048;
pub const MIN_SIZE: f32 = 0.03;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageOverlay {
    /// What the editor calls it: the preset's name, or the picture's file name.
    pub label: String,
    /// MimiClip's own PNG copy, in the data folder's `overlays` folder.
    pub image: PathBuf,
    /// Width ÷ height of the picture.
    pub aspect: f32,
    /// Centre of the picture, as a fraction of the frame's width and height.
    pub x: f32,
    pub y: f32,
    /// Width of the picture, as a fraction of the frame's width.
    pub size: f32,
    pub opacity: f32,
}

impl Default for ImageOverlay {
    fn default() -> Self {
        ImageOverlay { label: String::new(), image: PathBuf::new(), aspect: 1.0, x: 0.88, y: 0.14, size: 0.16, opacity: 1.0 }
    }
}

/// A saved picture with its placement, under a name the user picks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayPreset {
    pub name: String,
    pub overlay: ImageOverlay,
    /// Put it on every clip opened in the editor.
    pub auto_add: bool,
}

/// Where a picture lands in a frame of `w`×`h` pixels: left, top, width and height, with
/// even sizes for the encoders. The picture may hang partly over the edge.
pub fn placement(o: &ImageOverlay, w: f32, h: f32) -> (f32, f32, f32, f32) {
    let ow = (o.size.clamp(MIN_SIZE, 1.0) * w).max(2.0);
    let oh = (ow / o.aspect.max(0.01)).max(2.0);
    (o.x.clamp(0.0, 1.0) * w - ow / 2.0, o.y.clamp(0.0, 1.0) * h - oh / 2.0, ow, oh)
}

pub fn folder() -> PathBuf {
    crate::config::data_dir().join("overlays")
}

/// Copies a picture into MimiClip's data folder as a PNG, so presets keep working after the
/// original is moved or deleted. The same picture imported twice is stored once.
pub fn import(source: &Path) -> Result<ImageOverlay, String> {
    import_into(source, &folder())
}

fn import_into(source: &Path, dir: &Path) -> Result<ImageOverlay, String> {
    let picture = image::open(source).map_err(|e| format!("Couldn't open that picture: {e}"))?;
    let picture = if picture.width().max(picture.height()) > MAX_SIDE {
        picture.resize(MAX_SIDE, MAX_SIDE, image::imageops::FilterType::Lanczos3)
    } else {
        picture
    };
    let rgba = picture.to_rgba8();
    let (w, h) = rgba.dimensions();
    if w < 2 || h < 2 {
        return Err("That picture is too small to use.".into());
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in w.to_le_bytes().iter().chain(&h.to_le_bytes()).chain(rgba.as_raw()) {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create the overlays folder: {e}"))?;
    let image = dir.join(format!("{hash:016x}.png"));
    if !image.exists() {
        let partial = dir.join(format!(".{hash:016x}.{}.partial", std::process::id()));
        rgba.save_with_format(&partial, image::ImageFormat::Png).map_err(|e| format!("Couldn't save the picture: {e}"))?;
        std::fs::rename(&partial, &image).map_err(|e| format!("Couldn't save the picture: {e}"))?;
    }
    let label = source.file_stem().map_or_else(|| "Picture".into(), |s| s.to_string_lossy().into_owned());
    Ok(ImageOverlay { label, image, aspect: w as f32 / h as f32, ..Default::default() })
}

/// Deletes a stored picture once nothing refers to it any more.
pub fn forget(image: &Path, still_used: &[&Path]) {
    if still_used.contains(&image) || image.parent() != Some(folder().as_path()) {
        return;
    }
    let _ = std::fs::remove_file(image);
}

/// A name that isn't taken yet: "Logo", "Logo 2", "Logo 3" …
pub fn free_name(wanted: &str, presets: &[OverlayPreset], skip: Option<usize>) -> String {
    let base = wanted.trim();
    let base = if base.is_empty() { "Picture" } else { base };
    let taken = |name: &str| presets.iter().enumerate().any(|(i, p)| Some(i) != skip && p.name.eq_ignore_ascii_case(name));
    (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|name| !taken(name)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_is_relative_to_the_frame() {
        let o = ImageOverlay { aspect: 2.0, x: 0.5, y: 0.5, size: 0.25, ..Default::default() };
        assert_eq!(placement(&o, 1920.0, 1080.0), (720.0, 420.0, 480.0, 240.0));
        assert_eq!(placement(&o, 1080.0, 1920.0), (405.0, 892.5, 270.0, 135.0));
        let tiny = ImageOverlay { size: 0.0, x: 2.0, y: -1.0, ..Default::default() };
        let (x, y, w, _) = placement(&tiny, 1000.0, 1000.0);
        assert_eq!((w, x + w / 2.0, y + w / 2.0), (30.0, 1000.0, 0.0), "size and centre are clamped");
    }

    #[test]
    fn names_never_clash() {
        let named = |n: &str| OverlayPreset { name: n.into(), ..Default::default() };
        let presets = vec![named("Logo"), named("logo 2")];
        assert_eq!(free_name("Logo", &presets, None), "Logo 3");
        assert_eq!(free_name("  ", &presets, None), "Picture");
        assert_eq!(free_name("Logo", &presets, Some(0)), "Logo", "renaming a preset to its own name is fine");
    }

    #[test]
    fn import_stores_one_png_copy() {
        let dir = std::env::temp_dir().join(format!("mimiclip-overlays-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("My Logo.jpg");
        image::RgbImage::from_pixel(300, 100, image::Rgb([255, 0, 0])).save(&source).unwrap();
        let store = dir.join("store");
        let a = import_into(&source, &store).unwrap();
        let b = import_into(&source, &store).unwrap();
        assert_eq!(a.image, b.image);
        assert_eq!(a.label, "My Logo");
        assert!((a.aspect - 3.0).abs() < 1e-6);
        assert_eq!(a.image.extension().unwrap(), "png");
        std::fs::remove_file(&source).unwrap();
        assert!(image::open(&a.image).is_ok(), "the copy outlives the original");
        assert_eq!(std::fs::read_dir(&store).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
