//! Picture decoding and scaling, and the background loader that every
//! preview goes through (pictures, highlighted text, archive listings …).
//!
//! Decoders, tried in order:
//!   1. the image crate          (PNG, JPEG, GIF, WebP, BMP, TIFF, ICO, PNM, TGA)
//!   2. ImageMagick (magick/convert), for everything else (HEIC, AVIF, JXL …)

use std::collections::VecDeque;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};

use image::{DynamicImage, GenericImageView, ImageDecoder, ImageReader};

use crate::ui::Line;

pub const IMAGE_EXTS: &[&str] = &[".png", ".jpg", ".jpeg", ".jpe", ".gif", ".bmp", ".webp", ".tif", ".tiff", ".ppm",
    ".pgm", ".pnm", ".ico", ".heic", ".heif", ".avif", ".tga", ".jxl"];
pub const BACKGROUND: (u8, u8, u8) = (24, 24, 24); // transparent pixels are blended onto this

pub fn is_image(name: &str) -> bool {
    let (_, ext) = crate::fs::split_ext(name);
    IMAGE_EXTS.contains(&ext.to_lowercase().as_str())
}

/// How big a decoded picture should be.
///   px_aspect: target pixel height / width (2.0 for a quadrant-block
///              pixel, about 1.0 for half blocks and real pixels)
///   integer:   enlarge smoothly up to 2x, then only by whole factors
///   sharpen:   a light sharpen after shrinking (helps block renderers)
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub max_w: u32,
    pub max_h: u32,
    pub px_aspect: f64,
    pub integer: bool,
    pub sharpen: bool,
}

impl Target {
    pub fn new(max_w: u32, max_h: u32) -> Target {
        Target { max_w: max_w.max(1), max_h: max_h.max(1), px_aspect: 1.0, integer: false, sharpen: false }
    }

    pub fn size(&self, w: u32, h: u32) -> (u32, u32) {
        if w == 0 || h == 0 {
            return (1, 1);
        }
        let eff_h = h as f64 / self.px_aspect;
        let mut scale = (self.max_w as f64 / w as f64).min(self.max_h as f64 / eff_h);
        if scale >= 2.0 && self.integer {
            scale = scale.floor(); // big enlargements: whole steps keep pixel art crisp
        }
        (
            ((w as f64 * scale) as u32).clamp(1, self.max_w),
            ((eff_h * scale) as u32).clamp(1, self.max_h),
        )
    }
}

pub struct Decoded {
    pub rgb: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub orig: (u32, u32),
    pub format: String,
    pub backend: &'static str,
}

fn flatten(img: DynamicImage) -> image::RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    let (br, bg, bb) = BACKGROUND;
    let mut out = image::RgbImage::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3] as u32;
        let mix = |c: u8, back: u8| ((c as u32 * a + back as u32 * (255 - a)) / 255) as u8;
        out.put_pixel(x, y, image::Rgb([mix(p[0], br), mix(p[1], bg), mix(p[2], bb)]));
    }
    out
}

fn resize(img: image::RgbImage, target: &Target) -> (image::RgbImage, u32, u32) {
    let (w, h) = img.dimensions();
    let (tw, th) = target.size(w, h);
    if (tw, th) == (w, h) {
        return (img, w, h);
    }
    let shrinking = tw < w;
    let mut dynimg = DynamicImage::ImageRgb8(img);
    if shrinking && (w > tw * 3 || h > th * 3) {
        // a fast box-filtered step first: Lanczos on huge pictures is slow
        dynimg = dynimg.thumbnail(tw * 2, th * 2);
    }
    let filter = if shrinking { image::imageops::FilterType::Lanczos3 } else { image::imageops::FilterType::Nearest };
    let mut out = dynimg.resize_exact(tw, th, filter).into_rgb8();
    if target.sharpen && shrinking {
        out = image::imageops::unsharpen(&out, 0.8, 2);
    }
    (out, tw, th)
}

fn decode_crate(path: &str, target: &Target) -> Result<Decoded, String> {
    let reader = ImageReader::open(path).map_err(|e| crate::util::strerror(&e))?.with_guessed_format().map_err(|e| e.to_string())?;
    let format = reader.format().map(|f| format!("{f:?}").to_uppercase()).ok_or("unsupported format")?;
    let mut decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let orig = img.dimensions();
    let (out, w, h) = resize(flatten(img), target);
    Ok(Decoded { rgb: out.into_raw(), w, h, orig, format, backend: "image" })
}

fn magick() -> Option<Vec<String>> {
    if crate::util::which("magick").is_some() {
        Some(vec!["magick".into()])
    } else if crate::util::which("convert").is_some() {
        Some(vec!["convert".into()])
    } else {
        None
    }
}

fn decode_magick(path: &str, target: &Target) -> Result<Decoded, String> {
    let cmd = magick().ok_or("ImageMagick not installed")?;
    let out = Command::new(&cmd[0])
        .args(&cmd[1..])
        .arg(format!("{path}[0]"))
        .args(["-auto-orient", "-background", "#181818", "-flatten", "-depth", "8", "ppm:-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| crate::util::strerror(&e))?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err("ImageMagick could not read it".into());
    }
    let img = image::load_from_memory_with_format(&out.stdout, image::ImageFormat::Pnm).map_err(|e| e.to_string())?;
    let orig = img.dimensions();
    let (_, ext) = crate::fs::split_ext(path);
    let (out, w, h) = resize(img.into_rgb8(), target);
    Ok(Decoded { rgb: out.into_raw(), w, h, orig, format: ext.trim_start_matches('.').to_uppercase(), backend: "ImageMagick" })
}

/// Decode and resize a picture for target.
pub fn decode(path: &str, target: &Target) -> Result<Decoded, String> {
    match decode_crate(path, target) {
        Ok(d) => Ok(d),
        Err(first) => match decode_magick(path, target) {
            Ok(d) => Ok(d),
            Err(_) if magick().is_none() => {
                Err(if first.contains("nsupported") || first.contains("format") {
                    "unsupported format (install ImageMagick for this format)".into()
                } else {
                    first
                })
            }
            Err(e) => Err(e),
        },
    }
}

/// The picture's size without decoding all of it.
pub fn dimensions(path: &str) -> Option<(u32, u32, String)> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let fmt = reader.format().map(|f| format!("{f:?}").to_uppercase())?;
    let (w, h) = reader.into_dimensions().ok()?;
    Some((w, h, fmt))
}

// ---------------------------------------------------------------------------
// the background loader
// ---------------------------------------------------------------------------

/// What a background job produced for a preview.
#[derive(Default, Clone)]
pub struct Loaded {
    pub lines: Vec<Line>,
    pub picture: Option<crate::graphics::Picture>,
    pub media: Option<crate::media::MediaInfo>,
    pub info: String,
    pub error: Option<String>,
}

impl Loaded {
    pub fn lines(lines: Vec<Line>) -> Loaded {
        Loaded { lines, ..Default::default() }
    }
    pub fn error(e: impl Into<String>) -> Loaded {
        Loaded { error: Some(e.into()), ..Default::default() }
    }
}

pub type Build = Box<dyn FnOnce() -> Loaded + Send>;

struct Shared {
    cache: VecDeque<(String, Arc<Loaded>)>,
    wanted: Option<(String, Option<Build>)>,
    /// low priority: built only when nothing is wanted (the next files' previews)
    ahead: VecDeque<(String, Build)>,
    version: u64,
}

/// Runs one job at a time on a worker thread; the newest request wins.
pub struct Loader {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    capacity: usize,
    started: bool,
    waker: Option<crate::term::Waker>,
}

impl Loader {
    pub fn new(waker: Option<crate::term::Waker>) -> Loader {
        Loader {
            shared: Arc::new((Mutex::new(Shared { cache: VecDeque::new(), wanted: None, ahead: VecDeque::new(), version: 0 }), Condvar::new())),
            capacity: 24,
            started: false,
            waker,
        }
    }

    pub fn busy(&self) -> bool {
        self.shared.0.lock().unwrap().wanted.is_some()
    }

    pub fn version(&self) -> u64 {
        self.shared.0.lock().unwrap().version
    }

    /// The cached result for key, or None after queueing build().
    pub fn request(&mut self, key: &str, build: impl FnOnce() -> Loaded + Send + 'static) -> Option<Arc<Loaded>> {
        {
            let mut s = self.shared.0.lock().unwrap();
            if let Some(pos) = s.cache.iter().position(|(k, _)| k == key) {
                let item = s.cache.remove(pos).unwrap();
                let result = item.1.clone();
                s.cache.push_back(item);
                return Some(result);
            }
            let same = s.wanted.as_ref().is_some_and(|(k, _)| k == key);
            if !same {
                s.wanted = Some((key.to_string(), Some(Box::new(build))));
            }
        }
        self.start();
        self.shared.1.notify_one();
        None
    }

    /// Replace the low-priority queue: build these when idle, so moving to
    /// them shows a finished preview. Already-cached keys are skipped.
    pub fn prefetch(&mut self, jobs: Vec<(String, Build)>) {
        {
            let mut s = self.shared.0.lock().unwrap();
            s.ahead.clear();
            for (key, build) in jobs {
                let cached = s.cache.iter().any(|(k, _)| *k == key);
                let wanted = s.wanted.as_ref().is_some_and(|(k, _)| *k == key);
                if !cached && !wanted {
                    s.ahead.push_back((key, build));
                }
            }
            if s.ahead.is_empty() {
                return;
            }
        }
        self.start();
        self.shared.1.notify_one();
    }

    fn start(&mut self) {
        if !self.started {
            self.started = true;
            let shared = self.shared.clone();
            let capacity = self.capacity;
            let waker = self.waker;
            std::thread::spawn(move || worker(shared, capacity, waker));
        }
    }

    /// The cached result for key, without queueing anything.
    pub fn peek(&self, key: &str) -> Option<Arc<Loaded>> {
        let s = self.shared.0.lock().unwrap();
        s.cache.iter().find(|(k, _)| k == key).map(|(_, r)| r.clone())
    }

}

fn worker(shared: Arc<(Mutex<Shared>, Condvar)>, capacity: usize, waker: Option<crate::term::Waker>) {
    loop {
        let (key, build, ahead) = {
            let mut s = shared.0.lock().unwrap();
            loop {
                if let Some((k, b)) = s.wanted.as_mut() {
                    if let Some(build) = b.take() {
                        break (k.clone(), build, false);
                    }
                }
                if s.wanted.is_none() {
                    if let Some((k, build)) = s.ahead.pop_front() {
                        if !s.cache.iter().any(|(c, _)| *c == k) {
                            break (k, build, true);
                        }
                        continue;
                    }
                }
                s = shared.1.wait(s).unwrap();
            }
        };
        // never let a bad file kill the worker
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build))
            .unwrap_or_else(|_| Loaded::error("cannot preview (internal error)"));
        let show = {
            let mut s = shared.0.lock().unwrap();
            // a prefetched result needs no redraw, unless the screen asked for
            // it while it was being built (then it is also not built twice)
            let wanted_now = s.wanted.as_ref().is_some_and(|(k, _)| *k == key);
            let show = !ahead || wanted_now;
            if show {
                s.version += 1;
            }
            s.cache.retain(|(k, _)| *k != key);
            s.cache.push_back((key.clone(), Arc::new(result)));
            while s.cache.len() > capacity {
                s.cache.pop_front();
            }
            if wanted_now {
                s.wanted = None;
            }
            show
        };
        if let (Some(w), true) = (waker, show) {
            w.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_shapes() {
        let t = Target::new(80, 40);
        assert_eq!(t.size(800, 400), (80, 40));
        assert_eq!(t.size(100, 400), (10, 40));
        let mut t2 = Target::new(100, 100);
        t2.integer = true;
        assert_eq!(t2.size(30, 30), (90, 90));
    }

    #[test]
    fn decodes_png_with_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.png");
        let mut img = image::RgbaImage::new(8, 6);
        for px in img.pixels_mut() {
            *px = image::Rgba([200, 30, 40, 255]);
        }
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        img.save(&p).unwrap();
        let d = decode(p.to_str().unwrap(), &Target::new(8, 6)).unwrap();
        assert_eq!((d.w, d.h, d.orig), (8, 6, (8, 6)));
        assert_eq!(&d.rgb[..3], &[24, 24, 24]);
        assert_eq!(&d.rgb[3..6], &[200, 30, 40]);
        assert_eq!(d.format, "PNG");
    }
}
