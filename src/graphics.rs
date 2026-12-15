//! Picture renderers: kitty graphics, inline images (iTerm2's protocol),
//! sixel, true-colour quadrant blocks and 256-colour half-block cells; and
//! the overlays the UI writes after a refresh.

use std::collections::HashMap;
use std::io::Write;
use std::sync::Arc;

use base64::Engine;

use crate::images::{decode, Target};

pub const KITTY_DELETE_ALL: &[u8] = b"\x1b_Ga=d,d=a,q=2\x1b\\"; // remove placements, keep data
pub const KITTY_FREE_ALL: &[u8] = b"\x1b_Ga=d,d=A,q=2\x1b\\"; // remove placements and data

/// What a picture renderer produced.
pub enum Payload {
    Lines(Vec<Vec<u8>>), // truecolor quadrant rows, written at successive rows
    Sixel(Vec<u8>),
    Iterm(Vec<u8>),      // PNG bytes
    Kitty { w: u32, h: u32, b64: Vec<u8> },
}

/// Rows of character cells as (fg, bg) colour numbers; -1 = the default colour.
pub type Cells = Vec<Vec<(i16, i16)>>;

#[derive(Clone)]
pub struct Picture {
    pub size: (i32, i32), // cells covered
    pub cells: Option<Arc<Cells>>, // 256-colour cells
    pub payload: Option<Arc<Payload>>,
    pub info: String,
}

/// A picture drawn outside the cell buffer at (y, x), covering cols x rows.
pub struct Overlay {
    pub mode: String,
    pub rect: (i32, i32, i32, i32), // y, x, cols, rows
    pub payload: Arc<Payload>,
    pub key: String,
}

impl Overlay {
    pub fn escape(&self, kitty_ids: &mut HashMap<String, u32>) -> Vec<u8> {
        let (y, x, cols, rows) = self.rect;
        let goto = format!("\x1b[{};{}H", y + 1, x + 1).into_bytes();
        let mut out = Vec::new();
        match &*self.payload {
            Payload::Lines(lines) => {
                for (i, line) in lines.iter().enumerate() {
                    out.extend(format!("\x1b[{};{}H", y + 1 + i as i32, x + 1).as_bytes());
                    out.extend(line);
                }
            }
            Payload::Sixel(data) => {
                out.extend(goto);
                out.extend(data);
            }
            Payload::Iterm(png) => {
                out.extend(goto);
                out.extend(inline_image(png, cols, rows));
            }
            Payload::Kitty { w, h, b64 } => {
                // send the picture once, then just place it
                let id = match kitty_ids.get(&self.key) {
                    Some(&id) => id,
                    None => {
                        let id = kitty_ids.len() as u32 + 1;
                        kitty_ids.insert(self.key.clone(), id);
                        out.extend(kitty_transmit(*w, *h, b64, id));
                        id
                    }
                };
                out.extend(goto);
                out.extend(kitty_place(id));
            }
        }
        out
    }
}

/// Render path into a box of cols x rows cells for mode.
pub fn build(path: &str, mode: &str, cols: i32, rows: i32, cell_px: Option<(u32, u32)>, ncolors: i32) -> Result<Picture, String> {
    let (cw, ch) = cell_px.unwrap_or((8, 16));
    let ratio = ch as f64 / cw as f64; // how much taller a cell is than wide (~2)
    let info = |d: &crate::images::Decoded| format!("{}×{} {}  ·  via {}", d.orig.0, d.orig.1, d.format, d.backend);
    if mode == "256" {
        let t = Target { px_aspect: ratio / 2.0, sharpen: true, ..Target::new(cols as u32, (rows * 2) as u32) };
        let d = decode(path, &t)?;
        let cells = to_cells(&d.rgb, d.w, d.h, ncolors);
        return Ok(Picture { size: (d.w as i32, d.h.div_ceil(2) as i32), cells: Some(Arc::new(cells)), payload: None, info: info(&d) });
    }
    if mode == "truecolor" {
        let t = Target { px_aspect: ratio, sharpen: true, ..Target::new((cols * 2) as u32, (rows * 2) as u32) };
        let d = decode(path, &t)?;
        let lines = quadrant_lines(&d.rgb, d.w as usize, d.h as usize);
        return Ok(Picture {
            size: (d.w.div_ceil(2) as i32, d.h.div_ceil(2) as i32),
            cells: None,
            payload: Some(Arc::new(Payload::Lines(lines))),
            info: info(&d),
        });
    }
    // real pixels
    let t = Target { integer: true, ..Target::new(cols as u32 * cw, rows as u32 * ch) };
    let d = decode(path, &t)?;
    let size = (d.w.div_ceil(cw) as i32, d.h.div_ceil(ch) as i32);
    let payload = match mode {
        "iterm" => Payload::Iterm(png_encode(&d.rgb, d.w, d.h)),
        "kitty" => {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
            let _ = z.write_all(&d.rgb);
            let compressed = z.finish().unwrap_or_default();
            Payload::Kitty { w: d.w, h: d.h, b64: base64::engine::general_purpose::STANDARD.encode(compressed).into_bytes() }
        }
        _ => Payload::Sixel(sixel_encode(&d.rgb, d.w as usize, d.h as usize)),
    };
    Ok(Picture { size, cells: None, payload: Some(Arc::new(payload)), info: info(&d) })
}

/// Rows of (fg, bg) colour indices, two pixel rows per cell (-1 below the last row).
pub fn to_cells(rgb: &[u8], w: u32, h: u32, ncolors: i32) -> Vec<Vec<(i16, i16)>> {
    let q = crate::colors::quantizer(ncolors);
    let (w, h) = (w as usize, h as usize);
    let mut cells = Vec::new();
    for y in (0..h).step_by(2) {
        let mut row = Vec::with_capacity(w);
        for x in 0..w {
            let i = (y * w + x) * 3;
            let fg = q(rgb[i], rgb[i + 1], rgb[i + 2]) as i16;
            let bg = if y + 1 < h {
                let k = ((y + 1) * w + x) * 3;
                q(rgb[k], rgb[k + 1], rgb[k + 2]) as i16
            } else {
                -1
            };
            row.push((fg, bg));
        }
        cells.push(row);
    }
    cells
}

// ---------------------------------------------------------------------------
// number formatting without allocation
// ---------------------------------------------------------------------------

#[inline]
fn putu(out: &mut Vec<u8>, v: u32) {
    let mut tmp = [0u8; 10];
    let mut i = tmp.len();
    let mut v = v;
    loop {
        i -= 1;
        tmp[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&tmp[i..]);
}

fn sgr_rgb2(out: &mut Vec<u8>, c: &[u8; 6]) {
    out.extend_from_slice(b"\x1b[38;2;");
    putu(out, c[0] as u32);
    out.push(b';');
    putu(out, c[1] as u32);
    out.push(b';');
    putu(out, c[2] as u32);
    out.extend_from_slice(b";48;2;");
    putu(out, c[3] as u32);
    out.push(b';');
    putu(out, c[4] as u32);
    out.push(b';');
    putu(out, c[5] as u32);
    out.push(b'm');
}

// ---------------------------------------------------------------------------
// half blocks (video in text mode)
// ---------------------------------------------------------------------------

/// Flat RGB -> one line per cell row of '▀' (top pixel = fg, bottom = bg).
pub fn halfblock_lines(rgb: &[u8], w: usize, h: usize, truecolor: bool) -> Vec<Vec<u8>> {
    let rb = w * 3;
    let mut lines = Vec::with_capacity(h / 2);
    let mut cache: HashMap<(u8, u8, u8), u8> = HashMap::new();
    let mut q = |r: u8, g: u8, b: u8| *cache.entry((r, g, b)).or_insert_with(|| crate::colors::rgb_to_256(r, g, b));
    let mut y = 0;
    while y + 1 < h {
        let a = &rgb[y * rb..y * rb + rb];
        let b = &rgb[(y + 1) * rb..(y + 1) * rb + rb];
        let mut out = Vec::with_capacity(w * 8);
        let mut last: Option<[u8; 6]> = None;
        for x in (0..rb).step_by(3) {
            let cur = [a[x], a[x + 1], a[x + 2], b[x], b[x + 1], b[x + 2]];
            if last != Some(cur) {
                if truecolor {
                    sgr_rgb2(&mut out, &cur);
                } else {
                    let (f, g) = (q(cur[0], cur[1], cur[2]), q(cur[3], cur[4], cur[5]));
                    out.extend_from_slice(b"\x1b[38;5;");
                    putu(&mut out, f as u32);
                    out.extend_from_slice(b";48;5;");
                    putu(&mut out, g as u32);
                    out.push(b'm');
                }
                last = Some(cur);
            }
            out.extend_from_slice("▀".as_bytes());
        }
        out.extend_from_slice(b"\x1b[0m");
        lines.push(out);
        y += 2;
    }
    lines
}

// ---------------------------------------------------------------------------
// quadrant blocks (truecolor pictures)
// ---------------------------------------------------------------------------

const QUADS: [&str; 16] = ["", "▗", "▖", "▄", "▝", "▐", "▞", "▟", "▘", "▚", "▌", "▙", "▀", "▜", "▛", "█"];

/// Best two-colour quadrant glyph per 2x2 pixels: one line per cell row.
pub fn quadrant_lines(rgb: &[u8], w: usize, h: usize) -> Vec<Vec<u8>> {
    let mut lines = Vec::new();
    for y in (0..h).step_by(2) {
        let mut out = Vec::new();
        let mut last: Option<(bool, [i32; 6])> = None;
        for x in (0..w).step_by(2) {
            let mut px = [[0i32; 3]; 4];
            for (i, (xx, yy)) in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)].iter().enumerate() {
                let (xx, yy) = ((*xx).min(w - 1), (*yy).min(h - 1)); // repeat the edge for odd sizes
                let p = (yy * w + xx) * 3;
                px[i] = [rgb[p] as i32, rgb[p + 1] as i32, rgb[p + 2] as i32];
            }
            let (mut best_err, mut best_mask, mut bfg, mut bbg) = (-1i64, 0usize, [0i32; 3], [0i32; 3]);
            for mask in 8..=14usize {
                let (mut fs, mut bs, mut nf, mut nb) = ([0i32; 3], [0i32; 3], 0, 0);
                for (i, p) in px.iter().enumerate() {
                    let s = if mask & (8 >> i) != 0 {
                        nf += 1;
                        &mut fs
                    } else {
                        nb += 1;
                        &mut bs
                    };
                    for c in 0..3 {
                        s[c] += p[c];
                    }
                }
                let mut fg = [0i32; 3];
                let mut bg = [0i32; 3];
                for c in 0..3 {
                    fg[c] = fs[c] / nf;
                    bg[c] = if nb > 0 { bs[c] / nb } else { fg[c] };
                }
                let mut err = 0i64;
                for (i, p) in px.iter().enumerate() {
                    let m = if mask & (8 >> i) != 0 { &fg } else { &bg };
                    for c in 0..3 {
                        let d = (p[c] - m[c]) as i64;
                        err += d * d;
                    }
                }
                if best_err < 0 || err < best_err {
                    best_err = err;
                    best_mask = mask;
                    bfg = fg;
                    bbg = bg;
                    if err == 0 {
                        break;
                    }
                }
            }
            let solid = bfg == bbg;
            let cur = [bfg[0], bfg[1], bfg[2], bbg[0], bbg[1], bbg[2]];
            let key = if solid { (true, [cur[0], cur[1], cur[2], 0, 0, 0]) } else { (false, cur) };
            if last != Some(key) {
                if solid {
                    out.extend_from_slice(b"\x1b[48;2;");
                    putu(&mut out, cur[0] as u32);
                    out.push(b';');
                    putu(&mut out, cur[1] as u32);
                    out.push(b';');
                    putu(&mut out, cur[2] as u32);
                    out.push(b'm');
                } else {
                    let c6 = [cur[0] as u8, cur[1] as u8, cur[2] as u8, cur[3] as u8, cur[4] as u8, cur[5] as u8];
                    sgr_rgb2(&mut out, &c6);
                }
                last = Some(key);
            }
            if solid {
                out.push(b' ');
            } else {
                out.extend_from_slice(QUADS[best_mask].as_bytes());
            }
        }
        out.extend_from_slice(b"\x1b[0m");
        lines.push(out);
    }
    lines
}

// ---------------------------------------------------------------------------
// sixel
// ---------------------------------------------------------------------------

/// Reduce to <= 255 colours with Floyd-Steinberg dithering.
pub fn palette_dither(rgb: &[u8], w: usize, h: usize) -> (Vec<u8>, Vec<(u8, u8, u8)>) {
    let n = w * h;
    let mut rgba = Vec::with_capacity(n * 4);
    for p in rgb.as_chunks::<3>().0 {
        rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    let sample = if n > 400_000 { 10 } else if n > 100_000 { 5 } else { 1 };
    let nq = color_quant::NeuQuant::new(sample, 255, &rgba);
    let map = nq.color_map_rgb();
    let palette: Vec<(u8, u8, u8)> = map.as_chunks::<3>().0.iter().map(|c| (c[0], c[1], c[2])).collect();
    let mut err = vec![[0i32; 3]; (w + 2) * 2]; // two rows of error, with a guard column each side
    let mut indices = vec![0u8; n];
    for y in 0..h {
        let (cur, next) = if y % 2 == 0 { (0, w + 2) } else { (w + 2, 0) };
        for e in &mut err[next..next + w + 2] {
            *e = [0; 3];
        }
        for x in 0..w {
            let i = (y * w + x) * 3;
            let e = err[cur + x + 1];
            let c = [
                (rgb[i] as i32 + e[0] / 16).clamp(0, 255),
                (rgb[i + 1] as i32 + e[1] / 16).clamp(0, 255),
                (rgb[i + 2] as i32 + e[2] / 16).clamp(0, 255),
            ];
            let k = nq.index_of(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
            indices[y * w + x] = k as u8;
            let (pr, pg, pb) = palette[k];
            let d = [c[0] - pr as i32, c[1] - pg as i32, c[2] - pb as i32];
            for ch in 0..3 {
                err[cur + x + 2][ch] += d[ch] * 7;
                err[next + x][ch] += d[ch] * 3;
                err[next + x + 1][ch] += d[ch] * 5;
                err[next + x + 2][ch] += d[ch];
            }
        }
    }
    (indices, palette)
}

pub fn sixel_encode(rgb: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (indices, palette) = palette_dither(rgb, w, h);
    sixel_indexed(&indices, &palette, w, h)
}

/// Sixel from palette-indexed pixels (w*h index bytes) and (r, g, b) colours.
pub fn sixel_indexed(idx: &[u8], palette: &[(u8, u8, u8)], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h / 2);
    let mut used = [false; 256];
    for &c in &idx[..w * h] {
        used[c as usize] = true;
    }
    out.extend_from_slice(b"\x1bP0;1;0q\"1;1;");
    putu(&mut out, w as u32);
    out.push(b';');
    putu(&mut out, h as u32);
    for (c, _) in used.iter().enumerate().filter(|(_, u)| **u) {
        let (r, g, b) = palette.get(c).copied().unwrap_or((0, 0, 0));
        out.push(b'#');
        putu(&mut out, c as u32);
        out.extend_from_slice(b";2;");
        putu(&mut out, r as u32 * 100 / 255);
        out.push(b';');
        putu(&mut out, g as u32 * 100 / 255);
        out.push(b';');
        putu(&mut out, b as u32 * 100 / 255);
    }
    let bands = h.div_ceil(6);
    let mut bits = vec![0u8; 256 * w];
    let mut band_prev = 0;
    for band in 0..bands {
        let mut present = [false; 256];
        let rows = (h - band * 6).min(6);
        for r in 0..rows {
            let row = &idx[(band * 6 + r) * w..(band * 6 + r + 1) * w];
            for (x, &c) in row.iter().enumerate() {
                let c = c as usize;
                if !present[c] {
                    present[c] = true;
                    bits[c * w..c * w + w].fill(0);
                }
                bits[c * w + x] |= 1 << r;
            }
        }
        let mut first = true;
        for c in 0..256 {
            if !present[c] {
                continue;
            }
            if first {
                out.extend(std::iter::repeat_n(b'-', band - band_prev));
                band_prev = band;
                first = false;
            } else {
                out.push(b'$');
            }
            out.push(b'#');
            putu(&mut out, c as u32);
            let line = &bits[c * w..c * w + w];
            let mut end = w;
            while end > 0 && line[end - 1] == 0 {
                end -= 1; // a trailing run of '?' adds nothing
            }
            let mut x = 0;
            while x < end {
                let v = line[x];
                let mut n = 1;
                while x + n < end && line[x + n] == v {
                    n += 1;
                }
                let ch = v + 63;
                if n >= 4 {
                    out.push(b'!');
                    putu(&mut out, n as u32);
                    out.push(ch);
                } else {
                    for _ in 0..n {
                        out.push(ch);
                    }
                }
                x += n;
            }
        }
    }
    out.push(b'-');
    out.extend_from_slice(b"\x1b\\");
    out
}

// ---------------------------------------------------------------------------
// inline images (iTerm2's protocol; VS Code, iTerm2, WezTerm)
// ---------------------------------------------------------------------------

pub fn png_encode(rgb: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = image::codecs::png::PngEncoder::new_with_quality(
        &mut out,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    );
    let _ = image::ImageEncoder::write_image(enc, rgb, w, h, image::ExtendedColorType::Rgb8);
    out
}

/// OSC 1337 File=…: a PNG or JPEG the terminal decodes itself, fitted into cols x rows cells.
pub fn inline_image(data: &[u8], cols: i32, rows: i32) -> Vec<u8> {
    let mut out = format!("\x1b]1337;File=inline=1;size={};width={cols};height={rows};preserveAspectRatio=1:", data.len()).into_bytes();
    out.extend(base64::engine::general_purpose::STANDARD.encode(data).into_bytes());
    out.push(0x07);
    out
}

// ---------------------------------------------------------------------------
// kitty
// ---------------------------------------------------------------------------

pub fn kitty_transmit(w: u32, h: u32, b64: &[u8], id: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let chunks: Vec<&[u8]> = if b64.is_empty() { vec![&[][..]] } else { b64.chunks(4096).collect() };
    for (n, chunk) in chunks.iter().enumerate() {
        let more = if n + 1 < chunks.len() { 1 } else { 0 };
        let head = if n == 0 { format!("a=t,f=24,o=z,s={w},v={h},i={id},q=2,m={more}") } else { format!("m={more}") };
        out.extend(b"\x1b_G");
        out.extend(head.as_bytes());
        out.push(b';');
        out.extend(*chunk);
        out.extend(b"\x1b\\");
    }
    out
}

/// One placement per picture id; C=1 keeps the cursor where it is.
pub fn kitty_place(id: u32) -> Vec<u8> {
    format!("\x1b_Ga=p,i={id},p=1,C=1,q=2\x1b\\").into_bytes()
}

/// One video frame with kitty graphics: send it under id and place it, then
/// drop the previous frame (two ids alternate, so the screen is never empty).
/// shm_path: write the pixels to shared memory and send only the file name.
pub fn kitty_frame(rgb: &[u8], w: u32, h: u32, id: u32, old_id: Option<u32>, shm_path: Option<&str>) -> Vec<u8> {
    let mut out = Vec::new();
    match shm_path {
        Some(p) if std::fs::write(p, rgb).is_ok() => {
            let name = base64::engine::general_purpose::STANDARD.encode(p.as_bytes());
            out.extend(format!("\x1b_Ga=t,t=t,f=24,s={w},v={h},i={id},q=2;{name}\x1b\\").as_bytes());
        }
        _ => {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(1));
            let _ = z.write_all(rgb);
            let b64 = base64::engine::general_purpose::STANDARD.encode(z.finish().unwrap_or_default());
            out.extend(kitty_transmit(w, h, b64.as_bytes(), id));
        }
    }
    out.extend(kitty_place(id));
    if let Some(old) = old_id {
        out.extend(format!("\x1b_Ga=d,d=I,i={old},q=2\x1b\\").as_bytes());
    }
    out
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A small sixel decoder: pixels as colour numbers (None where nothing was drawn).
    pub fn decode_sixel(data: &[u8], w: usize, h: usize) -> Vec<Option<usize>> {
        assert!(data.starts_with(b"\x1bP") && data.ends_with(b"\x1b\\"));
        let body = &data[2..data.len() - 2];
        let q = body.iter().position(|&b| b == b'q').unwrap();
        let text = String::from_utf8_lossy(&body[q + 1..]).into_owned();
        let re = regex::Regex::new(r#"^"1;1;(\d+);(\d+)"#).unwrap();
        let m = re.captures(&text).unwrap();
        assert_eq!((m[1].parse::<usize>().unwrap(), m[2].parse::<usize>().unwrap()), (w, h));
        let rest = &text[m.get(0).unwrap().end()..];
        let bytes = rest.as_bytes();
        let mut pixels = vec![None; w * h];
        let (mut colour, mut x, mut band, mut i) = (0usize, 0usize, 0usize, 0usize);
        let num = |i: &mut usize| {
            let start = *i;
            while *i < bytes.len() && bytes[*i].is_ascii_digit() {
                *i += 1;
            }
            rest[start..*i].parse::<usize>().unwrap()
        };
        let put = |x: usize, band: usize, bits: u8, colour: usize, pixels: &mut Vec<Option<usize>>| {
            assert!(x < w);
            for r in 0..6 {
                if bits >> r & 1 == 1 {
                    let y = band * 6 + r;
                    assert!(y < h);
                    pixels[y * w + x] = Some(colour);
                }
            }
        };
        while i < bytes.len() {
            match bytes[i] {
                b'#' => {
                    i += 1;
                    colour = num(&mut i);
                    if i < bytes.len() && bytes[i] == b';' {
                        i += 1;
                        for _ in 0..4 {
                            num(&mut i);
                            if i < bytes.len() && bytes[i] == b';' {
                                i += 1;
                            }
                        }
                    }
                    continue;
                }
                b'$' => x = 0,
                b'-' => {
                    x = 0;
                    band += 1;
                }
                b'!' => {
                    i += 1;
                    let n = num(&mut i);
                    let ch = bytes[i];
                    for _ in 0..n {
                        put(x, band, ch - 63, colour, &mut pixels);
                        x += 1;
                    }
                }
                c @ 63..=126 => {
                    put(x, band, c - 63, colour, &mut pixels);
                    x += 1;
                }
                c => panic!("unexpected byte {c}"),
            }
            i += 1;
        }
        pixels
    }

    #[test]
    fn sixel_round_trip() {
        for (w, h, n) in [(64usize, 36usize, 16usize), (37, 23, 200)] {
            let mut seed = 7u32;
            let mut rnd = || {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                (seed >> 16) as usize
            };
            let idx: Vec<u8> = (0..w * h).map(|i| if rnd() % 10 < 3 { (rnd() % n) as u8 } else { ((i % w / 17 + i / w / 11) % n) as u8 }).collect();
            let palette: Vec<(u8, u8, u8)> = (0..256).map(|i| (i as u8, (i * 7) as u8, (i * 13) as u8)).collect();
            let data = sixel_indexed(&idx, &palette, w, h);
            let px = decode_sixel(&data, w, h);
            assert!(px.iter().zip(&idx).all(|(a, b)| *a == Some(*b as usize)));
        }
        let data = sixel_indexed(&vec![0u8; 500 * 6], &[(0, 0, 0)], 500, 6);
        assert!(data.windows(5).any(|win| win == b"!500~"));
    }

    #[test]
    fn halfblocks_and_quadrants() {
        let rgb = [255u8, 0, 0].repeat(4 * 4);
        let lines = halfblock_lines(&rgb, 4, 4, true);
        assert_eq!(lines.len(), 2);
        assert!(String::from_utf8_lossy(&lines[0]).starts_with("\x1b[38;2;255;0;0;48;2;255;0;0m▀▀▀▀"));
        let q = quadrant_lines(&rgb, 4, 4);
        assert_eq!(String::from_utf8_lossy(&q[0]), "\x1b[48;2;255;0;0m  \x1b[0m");
    }
}
