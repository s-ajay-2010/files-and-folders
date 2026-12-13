//! Render Markdown (CommonMark + GitHub extras) to rich lines for the terminal.
//!
//! Output: lines of (text, role) segments. A role is a theme role, optionally
//! with '+bold', '+italic', '+underline' or '+dim' (e.g. 'text+bold').
//!
//! Covers: ATX and setext headings, paragraphs (word-wrapped, with hard
//! breaks), emphasis/strong/strikethrough/code spans, links, images and
//! autolinks, nested bullet / numbered / task lists, nested blockquotes,
//! fenced and indented code (highlighted by language), GitHub tables,
//! horizontal rules, YAML front matter and HTML comments.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use regex::Regex;

use crate::ui::{Line, Seg};

const BULLETS: [&str; 4] = ["•", "◦", "▪", "-"];

static NERD: AtomicBool = AtomicBool::new(false);

/// Checkboxes and the image mark: Nerd Font icons when the font has them.
pub fn use_nerd_font(on: bool) {
    NERD.store(on, Ordering::Relaxed);
}

fn glyph(name: &str) -> &'static str {
    let nerd = NERD.load(Ordering::Relaxed);
    match (name, nerd) {
        ("todo", true) => "\u{f096}",
        ("done", true) => "\u{f14a}",
        ("image", true) => "\u{f03e}",
        ("todo", false) => "[ ]",
        ("done", false) => "[x]",
        _ => "[img]",
    }
}

fn clen(s: &str) -> usize {
    s.chars().count()
}

fn seg(t: impl Into<String>, r: impl Into<String>) -> Seg {
    (t.into(), r.into())
}

pub fn with_mods(role: &str, mods: &[&str]) -> String {
    let mut parts = role.split('+');
    let base = parts.next().unwrap_or("text").to_string();
    let mut set: Vec<String> = parts.map(|s| s.to_string()).collect();
    for m in mods {
        if !m.is_empty() && !set.iter().any(|s| s == m) {
            set.push(m.to_string());
        }
    }
    set.sort();
    std::iter::once(base).chain(set).collect::<Vec<_>>().join("+")
}

// ---------------------------------------------------------------------------
// wrapping rich text
// ---------------------------------------------------------------------------

/// Split segments into words, spaces and hard breaks, keeping roles.
fn tokens(segments: &[Seg]) -> Vec<Seg> {
    let mut out = Vec::new();
    for (text, role) in segments {
        let mut cur = String::new();
        let mut spaces = String::new();
        for c in text.chars() {
            if c == '\n' {
                if !cur.is_empty() {
                    out.push(seg(std::mem::take(&mut cur), role.clone()));
                }
                if !spaces.is_empty() {
                    out.push(seg(std::mem::take(&mut spaces), role.clone()));
                }
                out.push(seg("\n", role.clone()));
            } else if c == ' ' {
                if !cur.is_empty() {
                    out.push(seg(std::mem::take(&mut cur), role.clone()));
                }
                spaces.push(c);
            } else {
                if !spaces.is_empty() {
                    out.push(seg(std::mem::take(&mut spaces), role.clone()));
                }
                cur.push(c);
            }
        }
        if !cur.is_empty() {
            out.push(seg(cur, role.clone()));
        }
        if !spaces.is_empty() {
            out.push(seg(spaces, role.clone()));
        }
    }
    out
}

/// Word-wrap segments to width. first/rest: prefix segments for the first
/// line and for continuation lines (e.g. a bullet and its hanging indent).
pub fn wrap(segments: &[Seg], width: usize, first: &[Seg], rest: &[Seg]) -> Vec<Line> {
    let width = width.max(8);
    let restw: usize = rest.iter().map(|(t, _)| clen(t)).sum();
    let mut lines: Vec<Line> = Vec::new();
    let mut line: Line = first.to_vec();
    let mut used: usize = first.iter().map(|(t, _)| clen(t)).sum();
    let mut start = used;
    for (text, role) in tokens(segments) {
        if text == "\n" {
            lines.push(std::mem::replace(&mut line, rest.to_vec()));
            used = restw;
            start = used;
            continue;
        }
        if text.chars().all(|c| c == ' ') {
            if used > start && used < width {
                line.push(seg(" ", role));
                used += 1;
            }
            continue;
        }
        let mut text = text;
        while used + clen(&text) > width && used > start {
            // move the word to a new line
            while line.last().map_or(false, |(t, _)| t == " ") {
                line.pop();
            }
            lines.push(std::mem::replace(&mut line, rest.to_vec()));
            used = restw;
            start = used;
        }
        while used + clen(&text) > width {
            // a word longer than the line: split it
            let room = width.saturating_sub(used).max(1);
            let head: String = text.chars().take(room).collect();
            line.push(seg(head, role.clone()));
            lines.push(std::mem::replace(&mut line, rest.to_vec()));
            text = text.chars().skip(room).collect();
            used = restw;
            start = used;
        }
        used += clen(&text);
        line.push(seg(text, role));
    }
    while line.last().map_or(false, |(t, _)| t == " ") {
        line.pop();
    }
    lines.push(line);
    lines
}

// ---------------------------------------------------------------------------
// inline
// ---------------------------------------------------------------------------

struct Res {
    link: Regex,
    reflink: Regex,
    image: Regex,
    autolink: Regex,
    bare_url: Regex,
    tag: Regex,
    br: Regex,
    heading: Regex,
    hr: Regex,
    fence: Regex,
    list: Regex,
    quote: Regex,
    task: Regex,
    table_sep: Regex,
    setext: Regex,
    digits: Regex,
}

fn res() -> &'static Res {
    static R: OnceLock<Res> = OnceLock::new();
    R.get_or_init(|| Res {
        link: Regex::new(r#"^\[((?:[^\[\]]|\[[^\]]*\])*)\]\(\s*<?([^)\s>]*)>?(?:\s+["'][^"']*["'])?\s*\)"#).unwrap(),
        reflink: Regex::new(r"^\[([^\]]+)\]\[([^\]]*)\]").unwrap(),
        image: Regex::new(r#"^!\[([^\]]*)\]\(\s*<?([^)\s>]*)>?(?:\s+["'][^"']*["'])?\s*\)"#).unwrap(),
        autolink: Regex::new(r"^<((?:https?|ftp|mailto):[^>\s]+)>").unwrap(),
        bare_url: Regex::new(r#"^https?://[^\s<>()]+[^\s<>().,;:!?'"]"#).unwrap(),
        tag: Regex::new(r"^</?[A-Za-z][^>]*>").unwrap(),
        br: Regex::new(r"(?i)^<br\s*/?>").unwrap(),
        heading: Regex::new(r"^ {0,3}(#{1,6})(?:\s+(.*?))?(?:\s+#+)?\s*$").unwrap(),
        hr: Regex::new(r"^ {0,3}([-*_])(\s*[-*_]){2,}\s*$").unwrap(),
        fence: Regex::new(r"^( {0,3})(`{3,}|~{3,})\s*([^`]*)$").unwrap(),
        list: Regex::new(r"^( {0,3})([-*+]|\d{1,9}[.)])(\s+|$)(.*)$").unwrap(),
        quote: Regex::new(r"^ {0,3}> ?(.*)$").unwrap(),
        task: Regex::new(r"^\[([ xX])\]\s+(.*)$").unwrap(),
        table_sep: Regex::new(r"^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$").unwrap(),
        setext: Regex::new(r"^ {0,3}(=+|-+)\s*$").unwrap(),
        digits: Regex::new(r"^\d+").unwrap(),
    })
}

fn hr_ok(line: &str) -> bool {
    // the HR regex allows mixing characters; Markdown needs them all the same
    if !res().hr.is_match(line) {
        return false;
    }
    let chars: Vec<char> = line.chars().filter(|c| !c.is_whitespace()).collect();
    chars.iter().all(|c| *c == chars[0])
}

const ESCAPABLE: &str = "\\`*_{}[]()#+-.!|~<>\"'";

/// Inline Markdown -> segments. role is the base role for plain text.
pub fn inline(text: &str, role: &str, links: bool) -> Vec<Seg> {
    let r = res();
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out: Vec<Seg> = Vec::new();
    let mut stack: Vec<&str> = Vec::new(); // active modifiers: bold, italic, strike
    let mut buf = String::new();
    let cur = |stack: &Vec<&str>| {
        let mods = [
            if stack.contains(&"bold") { "bold" } else { "" },
            if stack.contains(&"italic") { "italic" } else { "" },
            if stack.contains(&"strike") { "dim" } else { "" },
        ];
        with_mods(role, &mods)
    };
    // byte offset of char index i (regexes work on the rest of the string)
    let offsets: Vec<usize> = text.char_indices().map(|(b, _)| b).chain(std::iter::once(text.len())).collect();
    let rest = |i: usize| &text[offsets[i]..];
    let chars_in = |s: &str| s.chars().count();
    let mut i = 0;
    macro_rules! flush {
        () => {
            if !buf.is_empty() {
                out.push(seg(std::mem::take(&mut buf), cur(&stack)));
            }
        };
    }
    while i < n {
        let c = chars[i];
        if c == '\\' && i + 1 < n && ESCAPABLE.contains(chars[i + 1]) {
            buf.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            let run = chars[i..].iter().take_while(|&&x| x == '`').count();
            let fence: String = "`".repeat(run);
            if let Some(close) = rest(i + run).find(&fence) {
                flush!();
                let code_text = &rest(i + run)[..close];
                let mut code = code_text.to_string();
                if code.starts_with(' ') && code.ends_with(' ') && !code.trim().is_empty() && code.len() >= 2 {
                    code = code[1..code.len() - 1].to_string();
                }
                out.push(seg(code, "syn_string"));
                i += run + chars_in(code_text) + run;
                continue;
            }
        }
        if c == '!' && rest(i).starts_with("![") {
            if let Some(m) = r.image.captures(rest(i)) {
                flush!();
                let alt = if m[1].is_empty() { "image".to_string() } else { m[1].to_string() };
                out.push(seg(format!("{} {alt}", glyph("image")), with_mods("syn_type", &["italic"])));
                i += chars_in(&m[0]);
                continue;
            }
        }
        if c == '[' {
            if let Some(m) = r.link.captures(rest(i)) {
                flush!();
                let label = inline(&m[1], "syn_func", false);
                let plain_label: String = label.iter().map(|(t, _)| t.as_str()).collect();
                out.extend(label.into_iter().map(|(t, ro)| (t, with_mods(&ro, &["underline"]))));
                let url = m[2].to_string();
                if links && !url.is_empty() && url != plain_label && !url.starts_with('#') {
                    let short = if clen(&url) <= 48 { url } else { format!("{}…", url.chars().take(45).collect::<String>()) };
                    out.push(seg(format!(" ({short})"), "dim"));
                }
                i += chars_in(&m[0]);
                continue;
            }
            if let Some(m) = r.reflink.captures(rest(i)) {
                flush!();
                out.extend(inline(&m[1], "syn_func", false).into_iter().map(|(t, ro)| (t, with_mods(&ro, &["underline"]))));
                i += chars_in(&m[0]);
                continue;
            }
        }
        if c == '<' {
            if let Some(m) = r.autolink.captures(rest(i)) {
                flush!();
                out.push(seg(m[1].trim_start_matches("mailto:").to_string(), with_mods("syn_func", &["underline"])));
                i += chars_in(&m[0]);
                continue;
            }
            if let Some(m) = r.tag.find(rest(i)) {
                flush!();
                if r.br.is_match(m.as_str()) {
                    out.push(seg("\n", cur(&stack)));
                }
                i += chars_in(m.as_str());
                continue;
            }
        }
        if c == 'h' && links && (rest(i).starts_with("http://") || rest(i).starts_with("https://")) {
            if let Some(m) = r.bare_url.find(rest(i)) {
                flush!();
                out.push(seg(m.as_str(), with_mods("syn_func", &["underline"])));
                i += chars_in(m.as_str());
                continue;
            }
        }
        if c == '*' || c == '_' || c == '~' {
            let run_len = chars[i..].iter().take_while(|&&x| x == c).count();
            let run: String = std::iter::repeat(c).take(run_len).collect();
            let before = if i > 0 { chars[i - 1] } else { ' ' };
            let after = if i + run_len < n { chars[i + run_len] } else { ' ' };
            if c == '_' && before.is_alphanumeric() && after.is_alphanumeric() {
                buf.push_str(&run); // snake_case_words are not emphasis
                i += run_len;
                continue;
            }
            if c == '~' && run_len != 2 {
                buf.push_str(&run);
                i += run_len;
                continue;
            }
            let marks: Vec<&str> = if c == '~' {
                vec!["strike"]
            } else if run_len >= 3 {
                vec!["bold", "italic"]
            } else if run_len == 2 {
                vec!["bold"]
            } else {
                vec!["italic"]
            };
            let closing = marks.iter().all(|m| stack.contains(m)) && !before.is_whitespace();
            let opening = !after.is_whitespace() && rest(i + run_len).contains(&run);
            if closing || opening {
                flush!();
                for m in &marks {
                    if !closing {
                        stack.push(m);
                    } else if let Some(pos) = stack.iter().position(|s| s == m) {
                        stack.remove(pos);
                    }
                }
                i += run_len;
                continue;
            }
            buf.push_str(&run);
            i += run_len;
            continue;
        }
        buf.push(c);
        i += 1;
    }
    flush!();
    out.into_iter().filter(|(t, _)| !t.is_empty()).collect()
}

// ---------------------------------------------------------------------------
// code blocks
// ---------------------------------------------------------------------------

/// Highlighted code with a bar on the left; long lines are cut, not wrapped.
fn code_block(lines: &[String], lang: &str) -> Vec<Line> {
    let text = lines.join("\n");
    let lang_word = lang.split_whitespace().next().unwrap_or("").to_lowercase();
    let mut rich = if lang_word.is_empty() { None } else { crate::highlight::highlight_lang(&text, &lang_word, lines.len() + 1) };
    if rich.is_none() {
        rich = Some(lines.iter().map(|l| vec![seg(l.clone(), "syn_string")]).collect());
    }
    let mut rich = rich.unwrap();
    while rich.len() < lines.len() {
        rich.push(Vec::new());
    }
    let mut out = Vec::new();
    if !lang_word.is_empty() {
        out.push(vec![seg("▎ ", "border"), seg(lang.split_whitespace().next().unwrap_or(""), with_mods("dim", &["italic"]))]);
    }
    for line in rich.into_iter().take(lines.len()) {
        let mut l = vec![seg("▎ ", "border")];
        l.extend(line.into_iter().map(|(t, r)| (crate::util::expand_tabs(&t, 4), r)));
        out.push(l);
    }
    out
}

// ---------------------------------------------------------------------------
// tables
// ---------------------------------------------------------------------------

/// Split a table row on '|' that aren't escaped.
fn cells(line: &str) -> Vec<String> {
    let mut s = line.trim().to_string();
    if s.starts_with('|') {
        s.remove(0);
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s.pop();
    }
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev = '\0';
    for c in s.chars() {
        if c == '|' && prev != '\\' {
            out.push(cur.trim().replace("\\|", "|"));
            cur.clear();
        } else {
            cur.push(c);
        }
        prev = c;
    }
    out.push(cur.trim().replace("\\|", "|"));
    out
}

fn aligns(sep: &str) -> Vec<&'static str> {
    cells(sep)
        .iter()
        .map(|c| {
            if c.starts_with(':') && c.ends_with(':') {
                "center"
            } else if c.ends_with(':') {
                "right"
            } else {
                "left"
            }
        })
        .collect()
}

/// Rows of cell strings -> box-drawn rich lines fitted to width.
pub fn table(rows: &[Vec<String>], width: usize, aligns: &[&str], header: bool, render_inline: bool) -> Vec<Line> {
    if rows.is_empty() {
        return Vec::new();
    }
    let ncols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let cells: Vec<Vec<Vec<Seg>>> = rows
        .iter()
        .map(|r| {
            (0..ncols)
                .map(|i| {
                    let c = r.get(i).cloned().unwrap_or_default();
                    if render_inline {
                        inline(&c, "text", true)
                    } else {
                        vec![seg(c, "text")]
                    }
                })
                .collect()
        })
        .collect();
    let plain = |c: &Vec<Seg>| c.iter().map(|(t, _)| t.as_str()).collect::<String>();
    let mut widths: Vec<usize> = (0..ncols).map(|i| cells.iter().map(|r| clen(&plain(&r[i]))).max().unwrap_or(1).max(1)).collect();
    let budget = ncols.max(width.saturating_sub(3 * ncols + 1)); // 3 = the border and padding around each cell
    while widths.iter().sum::<usize>() > budget {
        // shrink the widest column until it fits
        let k = (0..ncols).max_by_key(|&i| (widths[i], std::cmp::Reverse(i))).unwrap();
        if widths[k] <= 1 {
            break;
        }
        widths[k] -= 1;
    }
    let align = |i: usize| aligns.get(i).copied().unwrap_or("left");
    let border = |l: &str, m: &str, r: &str| -> Line {
        let inner: Vec<String> = widths.iter().map(|w| "─".repeat(w + 2)).collect();
        vec![seg(format!("{l}{}{r}", inner.join(m)), "border")]
    };
    let row = |r: &Vec<Vec<Seg>>, bold: bool| -> Line {
        let mut segs = vec![seg("│", "border")];
        for (i, cell) in r.iter().enumerate() {
            let mut cell = cell.clone();
            let mut text = plain(&cell);
            let w = widths[i];
            if clen(&text) > w {
                // cut, keeping the first segment's role
                let role = cell.first().map(|(_, r)| r.clone()).unwrap_or_else(|| "text".into());
                text = format!("{}…", text.chars().take(w.saturating_sub(1)).collect::<String>());
                cell = vec![seg(text.clone(), role)];
            }
            let pad = w - clen(&text);
            let left = match align(i) {
                "center" => pad / 2,
                "right" => pad,
                _ => 0,
            };
            segs.push(seg(format!(" {}", " ".repeat(left)), "text"));
            for (t, ro) in cell {
                segs.push((t, if bold { with_mods(&ro, &["bold"]) } else { ro }));
            }
            segs.push(seg(format!("{} ", " ".repeat(pad - left)), "text"));
            segs.push(seg("│", "border"));
        }
        segs
    };
    let mut out = vec![border("┌", "┬", "┐")];
    for (k, r) in cells.iter().enumerate() {
        out.push(row(r, header && k == 0));
        if header && k == 0 && cells.len() > 1 {
            out.push(border("├", "┼", "┤"));
        }
    }
    out.push(border("└", "┴", "┘"));
    out
}

// ---------------------------------------------------------------------------
// blocks
// ---------------------------------------------------------------------------

/// Markdown text -> rich lines (at most height lines when given).
pub fn render(text: &str, width: usize, height: Option<usize>) -> Vec<Line> {
    let expanded = crate::util::expand_tabs(text, 4);
    let lines: Vec<String> = expanded.split('\n').map(|s| s.to_string()).collect();
    let mut out = blocks(&lines, width.max(20), 0);
    while out.last().map_or(false, |l| l.is_empty()) {
        out.pop();
    }
    if let Some(h) = height {
        out.truncate(h);
    }
    out
}

fn blank(out: &mut Vec<Line>) {
    if out.last().map_or(false, |l| !l.is_empty()) {
        out.push(Vec::new());
    }
}

fn indent_of(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

fn blocks(lines: &[String], width: usize, depth: usize) -> Vec<Line> {
    let r = res();
    let mut out: Vec<Line> = Vec::new();
    let (mut i, n) = (0, lines.len());
    // YAML front matter
    if depth == 0 && lines.first().map_or(false, |l| l.trim() == "---") {
        for j in 1..n.min(200) {
            if lines[j].trim() == "---" || lines[j].trim() == "..." {
                for l in &lines[1..j] {
                    out.push(vec![seg(l.clone(), with_mods("dim", &["italic"]))]);
                }
                out.push(vec![seg("─".repeat(width.min(40)), "border")]);
                i = j + 1;
                break;
            }
        }
    }
    let mut para: Vec<String> = Vec::new();
    let end_para = |para: &mut Vec<String>, out: &mut Vec<Line>| {
        if para.is_empty() {
            return;
        }
        let joined: Vec<String> = para.iter().map(|p| if p.ends_with("  ") { format!("{}\n", p.trim()) } else { p.trim().to_string() }).collect();
        let text = joined.join(" ").replace("\\\n", "\n").replace("\\ ", "\n ");
        out.extend(wrap(&inline(&text, "text", true), width, &[], &[]));
        out.push(Vec::new());
        para.clear();
    };
    while i < n {
        let line = &lines[i];
        let stripped = line.trim();
        if stripped.is_empty() {
            end_para(&mut para, &mut out);
            i += 1;
            continue;
        }
        if stripped.starts_with("<!--") {
            // HTML comment: hidden
            end_para(&mut para, &mut out);
            while i < n && !lines[i].contains("-->") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if let Some(m) = r.fence.captures(line) {
            end_para(&mut para, &mut out);
            let indent = m[1].to_string();
            let fence = m[2].to_string();
            let lang = m[3].trim().to_string();
            let fence_char = fence.chars().next().unwrap();
            let closer: String = std::iter::repeat(fence_char).take(clen(&fence)).collect();
            let mut body = Vec::new();
            i += 1;
            while i < n && !lines[i].trim().starts_with(&closer) {
                body.push(lines[i].strip_prefix(indent.as_str()).unwrap_or(&lines[i]).to_string());
                i += 1;
            }
            i += 1;
            out.extend(code_block(&body, &lang));
            out.push(Vec::new());
            continue;
        }
        if line.starts_with("    ") && para.is_empty() {
            // indented code
            let mut body = Vec::new();
            while i < n && (lines[i].starts_with("    ") || lines[i].trim().is_empty()) {
                body.push(lines[i].get(4..).unwrap_or("").to_string());
                i += 1;
            }
            while body.last().map_or(false, |l: &String| l.trim().is_empty()) {
                body.pop();
            }
            out.extend(code_block(&body, ""));
            out.push(Vec::new());
            continue;
        }
        if let Some(m) = r.heading.captures(line) {
            end_para(&mut para, &mut out);
            heading(&mut out, m[1].len(), m.get(2).map_or("", |x| x.as_str()), width);
            i += 1;
            continue;
        }
        if !para.is_empty() && r.setext.is_match(line) {
            let title: Vec<String> = para.iter().map(|p| p.trim().to_string()).collect();
            para.clear();
            heading(&mut out, if stripped.starts_with('=') { 1 } else { 2 }, &title.join(" "), width);
            i += 1;
            continue;
        }
        if hr_ok(line) {
            end_para(&mut para, &mut out);
            out.push(vec![seg("─".repeat(width), "border")]);
            out.push(Vec::new());
            i += 1;
            continue;
        }
        if line.contains('|') && i + 1 < n && r.table_sep.is_match(&lines[i + 1]) && lines[i + 1].contains('-') {
            end_para(&mut para, &mut out);
            let mut rows = vec![cells(line)];
            let al = aligns(&lines[i + 1]);
            i += 2;
            while i < n && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(cells(&lines[i]));
                i += 1;
            }
            out.extend(table(&rows, width, &al, true, true));
            out.push(Vec::new());
            continue;
        }
        if r.quote.is_match(line) {
            end_para(&mut para, &mut out);
            let mut body = Vec::new();
            while i < n && !lines[i].trim().is_empty() {
                match r.quote.captures(&lines[i]) {
                    Some(q) => body.push(q[1].to_string()),
                    None => body.push(lines[i].clone()), // lazy continuation
                }
                i += 1;
            }
            let mut inner = blocks(&body, width.saturating_sub(2), depth + 1);
            while inner.last().map_or(false, |l| l.is_empty()) {
                inner.pop();
            }
            for l in inner {
                let mut row = vec![seg("│ ", "syn_comment")];
                row.extend(l.into_iter().map(|(t, ro)| if ro == "text" { (t, with_mods(&ro, &["italic"])) } else { (t, ro) }));
                out.push(row);
            }
            out.push(Vec::new());
            continue;
        }
        if let Some(m) = r.list.captures(line) {
            if para.is_empty() || !m[4].trim().is_empty() {
                end_para(&mut para, &mut out);
                i = list(lines, i, width, depth, &mut out);
                continue;
            }
        }
        para.push(line.clone());
        i += 1;
    }
    end_para(&mut para, &mut out);
    out
}

fn heading(out: &mut Vec<Line>, level: usize, title: &str, width: usize) {
    let mut segs: Vec<Seg> = inline(title, "syn_keyword", true).into_iter().map(|(t, r)| (t, with_mods(&r, &["bold"]))).collect();
    if level == 1 {
        segs = segs.into_iter().map(|(t, r)| (t.to_uppercase(), r)).collect();
    }
    blank(out);
    out.extend(wrap(&segs, width, &[], &[]));
    if level <= 2 {
        let length = width.min(segs.iter().map(|(t, _)| clen(t)).sum::<usize>().max(1));
        let (ch, role) = if level == 1 { ("━", "syn_keyword") } else { ("─", "border") };
        out.push(vec![seg(ch.repeat(length), role)]);
    }
    out.push(Vec::new());
}

/// Render a list starting at lines[i]; returns the index after it.
fn list(lines: &[String], mut i: usize, width: usize, depth: usize, out: &mut Vec<Line>) -> usize {
    let r = res();
    let n = lines.len();
    let first = r.list.captures(&lines[i]).unwrap();
    let base_indent = first[1].len();
    let ordered = first[2].chars().next().map_or(false, |c| c.is_ascii_digit());
    let mut number: u64 = if ordered { r.digits.find(&first[2]).map(|m| m.as_str().parse().unwrap_or(1)).unwrap_or(1) } else { 0 };
    let mut loose = false;
    while i < n {
        let Some(m) = r.list.captures(&lines[i]) else { break };
        if m[1].len() != base_indent || m[2].chars().next().map_or(false, |c| c.is_ascii_digit()) != ordered {
            break;
        }
        let content_indent = m[1].len() + clen(&m[2]) + m[3].len().clamp(1, 4);
        let mut body = vec![m[4].to_string()];
        i += 1;
        while i < n {
            let l = &lines[i];
            if l.trim().is_empty() {
                // a blank line continues the item only if indented text follows
                if i + 1 < n && !lines[i + 1].trim().is_empty() && indent_of(&lines[i + 1]) >= content_indent {
                    body.push(String::new());
                    loose = true;
                    i += 1;
                    continue;
                }
                break;
            }
            let indent = indent_of(l);
            let m2 = r.list.captures(l);
            if m2.as_ref().map_or(false, |m2| m2[1].len() <= base_indent) {
                break;
            }
            if indent >= content_indent || !(m2.is_some() || r.heading.is_match(l) || r.fence.is_match(l) || hr_ok(l)) {
                body.push(if indent >= content_indent { l.get(content_indent..).unwrap_or("").to_string() } else { l.trim().to_string() });
                i += 1;
                continue;
            }
            break;
        }
        let mut marker = if ordered { format!("{number}.") } else { BULLETS[depth % BULLETS.len()].to_string() };
        number += 1;
        let task = body.first().and_then(|b| r.task.captures(b)).map(|t| (t[1].to_lowercase() == "x", t[2].to_string()));
        if let Some((done, rest)) = &task {
            marker = glyph(if *done { "done" } else { "todo" }).to_string();
            body[0] = rest.clone();
        }
        let prefix_w = clen(&marker) + 1;
        let mut inner = blocks(&body, width.saturating_sub(prefix_w + 1), depth + 1);
        if !loose {
            inner.retain(|l| !l.is_empty()); // a tight list has no blank lines inside its items
        }
        while inner.last().map_or(false, |l| l.is_empty()) {
            inner.pop();
        }
        if task.as_ref().map_or(false, |(d, _)| *d) && !inner.is_empty() {
            inner[0] = inner[0].iter().map(|(t, ro)| (t.clone(), with_mods(ro, &["dim"]))).collect();
        }
        let mark_role = match &task {
            None => "syn_number",
            Some((true, _)) => "git_new",
            Some((false, _)) => "dim",
        };
        if inner.is_empty() {
            inner.push(Vec::new());
        }
        for (k, l) in inner.into_iter().enumerate() {
            if l.is_empty() && k > 0 {
                out.push(Vec::new());
                continue;
            }
            let lead = if k == 0 { seg(format!("{marker} "), mark_role) } else { seg(" ".repeat(prefix_w), "text") };
            let mut row = vec![seg(" ", "text"), lead];
            row.extend(l);
            out.push(row);
        }
        if loose {
            out.push(Vec::new());
        }
        if i < n && lines[i].trim().is_empty() {
            // blank line between items of the same list
            let mut j = i;
            while j < n && lines[j].trim().is_empty() {
                j += 1;
            }
            let same = j < n
                && r.list.captures(&lines[j]).map_or(false, |m3| {
                    m3[1].len() == base_indent && m3[2].chars().next().map_or(false, |c| c.is_ascii_digit()) == ordered
                });
            if same {
                i = j;
                continue;
            }
            break;
        }
    }
    if !loose {
        out.push(Vec::new());
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[Line]) -> String {
        lines.iter().map(|l| l.iter().map(|(t, _)| t.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn headings_lists_tables() {
        let out = render("# Heading\n- point\n- [x] done\n\n| a | b |\n|---|--:|\n| 1 | 2 |\n", 40, None);
        let t = text(&out);
        assert!(t.contains("HEADING"), "{t}");
        assert!(t.contains("• point"), "{t}");
        assert!(t.contains("[x] done"), "{t}");
        assert!(t.contains("┌───┬───┐") && t.contains("│ 1 │ 2 │"), "{t}");
    }

    #[test]
    fn inline_styles() {
        let segs = inline("a **b** _c_ `d` [e](http://x) snake_case_word", "text", true);
        let roles: Vec<(&str, &str)> = segs.iter().map(|(t, r)| (t.as_str(), r.as_str())).collect();
        assert!(roles.contains(&("b", "text+bold")));
        assert!(roles.contains(&("c", "text+italic")));
        assert!(roles.contains(&("d", "syn_string")));
        assert!(roles.contains(&("e", "syn_func+underline")));
        assert!(segs.iter().any(|(t, _)| t.contains("snake_case_word")));
    }

    #[test]
    fn wraps_and_hides_comments() {
        let out = render("word ".repeat(30).as_str(), 30, None);
        assert!(out.len() >= 5);
        assert!(out.iter().all(|l| l.iter().map(|(t, _)| clen(t)).sum::<usize>() <= 30));
        let t = text(&render("before\n\n<!-- secret -->\nafter", 40, None));
        assert!(!t.contains("secret") && t.contains("after"));
    }
}
