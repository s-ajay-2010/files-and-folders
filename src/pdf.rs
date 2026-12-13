//! PDF information, text and page pictures.
//!
//! Uses Poppler's command-line tools when installed (pdfinfo, pdftotext,
//! pdftoppm; pdftocairo or Ghostscript also work for pages). Without them a
//! small built-in parser still finds the page count, the title and author,
//! and the text of simple PDFs.

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use regex::bytes::Regex;

pub fn is_pdf(name: &str) -> bool {
    name.to_lowercase().ends_with(".pdf")
}

fn run(args: &[&str]) -> Result<Vec<u8>, String> {
    let out = Command::new(args[0])
        .args(&args[1..])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{} failed ({})", args[0], crate::util::strerror(&e)))?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().lines().last().map(|s| s.to_string());
        return Err(msg.unwrap_or_else(|| format!("{} failed", args[0])));
    }
    Ok(out.stdout)
}

fn have(p: &str) -> bool {
    crate::util::which(p).is_some()
}

pub fn can_render() -> bool {
    have("pdftoppm") || have("pdftocairo") || have("gs")
}

#[derive(Clone, Debug, Default)]
pub struct PdfInfo {
    pub pages: usize,
    pub title: String,
    pub author: String,
    pub encrypted: bool,
}

pub fn info(path: &str) -> PdfInfo {
    if have("pdfinfo") {
        if let Ok(out) = run(&["pdfinfo", "-enc", "UTF-8", path]) {
            let text = String::from_utf8_lossy(&out);
            let field = |k: &str| text.lines().find_map(|l| l.split_once(':').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
            if let Ok(pages) = field("Pages").parse() {
                return PdfInfo { pages, title: field("Title"), author: field("Author"), encrypted: field("Encrypted").starts_with("yes") };
            }
        }
    }
    match BuiltinPdf::open(path) {
        Ok(doc) => PdfInfo { pages: doc.page_count(), title: doc.meta("Title"), author: doc.meta("Author"), encrypted: doc.encrypted },
        Err(_) => PdfInfo::default(),
    }
}

/// Plain text of pages first..=last (1-based). Returns (text, via).
pub fn text(path: &str, first: usize, last: usize) -> Result<(String, &'static str), String> {
    if have("pdftotext") {
        if let Ok(out) = run(&["pdftotext", "-layout", "-enc", "UTF-8", "-f", &first.to_string(), "-l", &last.to_string(), path, "-"]) {
            return Ok((String::from_utf8_lossy(&out).replace('\x0c', "\n"), "Poppler"));
        }
    }
    let pages = BuiltinPdf::open(path)?.page_texts();
    if pages.is_empty() {
        return Err("no text found (install poppler for better results)".into());
    }
    let chosen: Vec<String> = pages.into_iter().skip(first - 1).take(last + 1 - first).collect();
    Ok((chosen.join("\n"), "built-in"))
}

static TMP: OnceLock<tempfile::TempDir> = OnceLock::new();

pub fn cleanup() {
    if let Some(t) = TMP.get() {
        let _ = std::fs::remove_dir_all(t.path());
    }
}

/// Render one page to a PNG whose longer side is about long_side pixels.
pub fn render_page(path: &str, page: usize, long_side: u32) -> Result<String, String> {
    use std::hash::{Hash, Hasher};
    let long_side = long_side.clamp(64, 4000);
    let dir = TMP.get_or_init(|| tempfile::Builder::new().prefix("fx-pdf-").tempdir().expect("temp dir")).path();
    let mtime = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (path, mtime, page, long_side).hash(&mut h);
    let base = dir.join(format!("{:016x}", h.finish()));
    let png = format!("{}.png", base.display());
    if std::path::Path::new(&png).exists() {
        return Ok(png);
    }
    let (p, ls) = (page.to_string(), long_side.to_string());
    let base_s = base.to_string_lossy().into_owned();
    if have("pdftoppm") || have("pdftocairo") {
        let tool = if have("pdftoppm") { "pdftoppm" } else { "pdftocairo" };
        run(&[tool, "-png", "-f", &p, "-l", &p, "-singlefile", "-scale-to", &ls, path, &base_s])?;
    } else if have("gs") {
        let pts = (long_side * 72 / 96).to_string();
        run(&["gs", "-q", "-dSAFER", "-dBATCH", "-dNOPAUSE", "-sDEVICE=png16m", &format!("-dFirstPage={p}"), &format!("-dLastPage={p}"),
            "-r96", "-dPDFFitPage", &format!("-dDEVICEWIDTHPOINTS={pts}"), &format!("-dDEVICEHEIGHTPOINTS={pts}"), &format!("-sOutputFile={png}"), path])?;
    } else {
        return Err("install poppler (pdftoppm) to see pages".into());
    }
    if !std::path::Path::new(&png).exists() {
        return Err("could not render this page".into());
    }
    Ok(png)
}

// ---------------------------------------------------------------------------
// built-in parser (fallback)
// ---------------------------------------------------------------------------

struct Res {
    stream: Regex,
    pages: Regex,
    page: Regex,
    token: Regex,
    octal: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| Res {
        stream: Regex::new(r"(?s)<<(.{0,800}?)>>\s*stream\r?\n").unwrap(),
        pages: Regex::new(r"/Type\s*/Pages\b[^>]*?/Count\s+(\d+)").unwrap(),
        page: Regex::new(r"/Type\s*/Page\b").unwrap(),
        token: Regex::new(r#"(?s)\((?:\\.|[^\\)])*\)|<[0-9A-Fa-f\s]*>|\[|\]|-?\d*\.?\d+|/[^\s/\[\]()<>]+|[A-Za-z'"*]+"#).unwrap(),
        octal: Regex::new(r"^[0-7]{1,3}").unwrap(),
    })
}

/// Just enough PDF to count pages, read the title and pull simple text.
pub struct BuiltinPdf {
    data: Vec<u8>,
    pub encrypted: bool,
    streams: Vec<(Vec<u8>, Vec<u8>)>, // (dictionary, decoded content)
}

impl BuiltinPdf {
    pub fn open(path: &str) -> Result<BuiltinPdf, String> {
        let mut data = Vec::new();
        std::fs::File::open(path).map_err(|e| crate::util::strerror(&e))?.take(64 * 1024 * 1024).read_to_end(&mut data).map_err(|e| crate::util::strerror(&e))?;
        if !data.starts_with(b"%PDF") {
            return Err("not a PDF".into());
        }
        let encrypted = data.windows(8).any(|w| w == b"/Encrypt");
        let mut streams = Vec::new();
        for m in res().stream.captures_iter(&data) {
            let start = m.get(0).unwrap().end();
            let Some(end) = data[start..].windows(9).position(|w| w == b"endstream").map(|e| e + start) else { continue };
            let mut raw = &data[start..end];
            while raw.last().map_or(false, |b| *b == b'\r' || *b == b'\n') {
                raw = &raw[..raw.len() - 1];
            }
            let head = m[1].to_vec();
            let has = |s: &[u8]| head.windows(s.len()).any(|w| w == s);
            let content = if has(b"/FlateDecode") {
                let mut out = Vec::new();
                if flate2::read::ZlibDecoder::new(raw).read_to_end(&mut out).is_err() && out.is_empty() {
                    continue;
                }
                out
            } else if has(b"/Filter") {
                continue; // images and other filters: not text
            } else {
                raw.to_vec()
            };
            streams.push((head, content));
        }
        Ok(BuiltinPdf { data, encrypted, streams })
    }

    fn all(&self) -> Vec<u8> {
        let mut v = self.data.clone();
        for (_, s) in &self.streams {
            v.extend_from_slice(s);
        }
        v
    }

    pub fn page_count(&self) -> usize {
        let all = self.all();
        let counts: Vec<usize> = res().pages.captures_iter(&all).filter_map(|c| String::from_utf8_lossy(&c[1]).parse().ok()).collect();
        if let Some(m) = counts.iter().max() {
            return *m;
        }
        res().page.find_iter(&all).filter(|m| all.get(m.end()) != Some(&b's')).count()
    }

    pub fn meta(&self, key: &str) -> String {
        let all = self.all();
        let re = Regex::new(&format!(r"(?s)/{key}\s*(\((?:\\.|[^\\)])*\)|<[0-9A-Fa-f\s]*>)")).unwrap();
        re.captures(&all).map(|c| decode_string(&c[1])).unwrap_or_default()
    }

    /// Text of each content stream that draws text, in file order.
    pub fn page_texts(&self) -> Vec<String> {
        let mut pages = Vec::new();
        for (head, raw) in &self.streams {
            let has = |h: &[u8], s: &[u8]| h.windows(s.len()).any(|w| w == s);
            if !has(raw, b"BT") || (has(head, b"/Type") && has(head, b"/XObject")) {
                continue;
            }
            let t = content_text(raw);
            if !t.trim().is_empty() {
                pages.push(t);
            }
        }
        pages
    }
}

fn decode_string(tok: &[u8]) -> String {
    let raw: Vec<u8> = if tok.starts_with(b"<") {
        let hex: Vec<u8> = tok[1..tok.len() - 1].iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
        let mut hex = String::from_utf8_lossy(&hex).into_owned();
        if hex.len() % 2 == 1 {
            hex.push('0');
        }
        (0..hex.len()).step_by(2).filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok()).collect()
    } else {
        unescape(&tok[1..tok.len() - 1])
    };
    let utf16 = |b: &[u8]| String::from_utf16_lossy(&b.chunks(2).map(|c| u16::from_be_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect::<Vec<_>>());
    if raw.starts_with(&[0xfe, 0xff]) {
        return utf16(&raw[2..]);
    }
    if raw.len() >= 4 && raw[0] == 0 && (0..raw.len().min(16)).step_by(2).all(|i| raw[i] == 0) {
        return utf16(&raw); // 2-byte codes, likely Unicode
    }
    raw.iter().map(|&b| b as char).collect() // latin-1
}

fn unescape(s: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'\\' && i + 1 < s.len() {
            let n = s[i + 1];
            let esc = match n {
                b'n' => Some(b'\n'),
                b'r' => Some(b'\r'),
                b't' => Some(b'\t'),
                b'b' => Some(8),
                b'f' => Some(12),
                b'(' | b')' | b'\\' => Some(n),
                _ => None,
            };
            if let Some(e) = esc {
                out.push(e);
                i += 2;
                continue;
            }
            if let Some(m) = res().octal.find(&s[i + 1..(i + 4).min(s.len())]) {
                let v = u32::from_str_radix(&String::from_utf8_lossy(m.as_bytes()), 8).unwrap_or(0);
                out.push((v & 255) as u8);
                i += 1 + m.len();
                continue;
            }
            i += 2; // line continuation or unknown escape
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Pull strings out of a content stream's text operators.
fn content_text(raw: &[u8]) -> String {
    enum Item {
        Str(String),
        Arr(Vec<String>),
        Num,
    }
    let mut out: Vec<String> = Vec::new();
    let mut line: Vec<String> = Vec::new();
    let mut stack: Vec<Item> = Vec::new();
    let (mut in_array, mut array): (bool, Vec<String>) = (false, Vec::new());
    for m in res().token.find_iter(raw) {
        let tok = m.as_bytes();
        let first = tok[0];
        if tok == b"[" {
            in_array = true;
            array = Vec::new();
        } else if tok == b"]" {
            in_array = false;
            stack.push(Item::Arr(std::mem::take(&mut array)));
        } else if (first == b'(' || first == b'<') && !tok.starts_with(b"<<") {
            let s = decode_string(tok);
            if in_array {
                array.push(s);
            } else {
                stack.push(Item::Str(s));
            }
        } else if in_array {
            if let Ok(v) = String::from_utf8_lossy(tok).parse::<f64>() {
                if v < -200.0 {
                    array.push(" ".into()); // a big kerning gap is a space
                }
            }
        } else if tok == b"Tj" || tok == b"'" || tok == b"\"" {
            if tok != b"Tj" && !line.is_empty() {
                out.push(line.concat());
                line.clear();
            }
            if let Some(Item::Str(s)) = stack.last() {
                line.push(s.clone());
            }
            stack.clear();
        } else if tok == b"TJ" {
            if let Some(Item::Arr(a)) = stack.last() {
                line.push(a.concat());
            }
            stack.clear();
        } else if [&b"Td"[..], b"TD", b"T*", b"Tm", b"ET"].contains(&tok) {
            if !line.is_empty() {
                out.push(line.concat());
                line.clear();
            }
            stack.clear();
        } else if !first.is_ascii_digit() && first != b'-' && first != b'.' && first != b'/' {
            stack.clear();
        } else {
            stack.push(Item::Num);
        }
    }
    if !line.is_empty() {
        out.push(line.concat());
    }
    out.iter().map(|l| l.trim_end()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-page PDF with an uncompressed content stream.
    pub fn simple_pdf(path: &std::path::Path, text: &str) {
        let content = format!("BT /F1 12 Tf 72 720 Td ({text}) Tj ET");
        let pdf = format!(
            "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page /Parent 2 0 R /Contents 4 0 R >> endobj\n4 0 obj << /Length {} >>\nstream\n{content}\nendstream\nendobj\n5 0 obj << /Title (Hello Doc) >> endobj\ntrailer << /Root 1 0 R /Info 5 0 R >>\n%%EOF\n",
            content.len()
        );
        std::fs::write(path, pdf).unwrap();
    }

    #[test]
    fn builtin_parser() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("d.pdf");
        simple_pdf(&p, "Greetings");
        let doc = BuiltinPdf::open(p.to_str().unwrap()).unwrap();
        assert_eq!(doc.page_count(), 1);
        assert_eq!(doc.meta("Title"), "Hello Doc");
        assert_eq!(doc.page_texts(), vec!["Greetings".to_string()]);
    }
}
