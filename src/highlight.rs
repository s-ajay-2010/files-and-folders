//! Coloured text previews: syntax highlighting, pretty JSON, CSV tables and
//! rendered Markdown. Every function returns rich lines: (text, role) segments.
//!
//! Highlighting uses syntect (Sublime Text grammars) with a small built-in
//! highlighter for languages it doesn't know.

use std::sync::OnceLock;

use regex::Regex;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};

use crate::ui::{Line, Seg};

pub const MAX_CHARS: usize = 200_000;
/// Lines longer than this (bytes) are shown without colours.
const LONG_LINE: usize = 4096;

/// 'Markdown', 'JSON', 'CSV' or 'TSV' when the file has a rendered form.
pub fn rendered_kind(filename: &str) -> Option<&'static str> {
    let (_, ext) = crate::fs::split_ext(filename);
    Some(match ext.to_lowercase().as_str() {
        ".md" | ".markdown" | ".mdown" | ".mkd" => "Markdown",
        ".json" | ".geojson" => "JSON",
        ".csv" => "CSV",
        ".tsv" => "TSV",
        _ => return None,
    })
}

/// Rich lines for a text file (at most height lines). rendered: show
/// Markdown rendered, JSON pretty-printed and CSV/TSV as a table.
pub fn render(text: &str, filename: &str, height: usize, width: usize, rendered: bool) -> Vec<Line> {
    let text: String = if text.len() > MAX_CHARS {
        let mut end = MAX_CHARS;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text[..end].to_string()
    } else {
        text.to_string()
    };
    let (_, ext) = crate::fs::split_ext(filename);
    let ext = ext.to_lowercase();
    let kind = if rendered { rendered_kind(filename) } else { None };
    if matches!(kind, Some("CSV") | Some("TSV")) {
        // before expanding tabs: TSV is split on them
        return csv_table(&text, width, height, if kind == Some("TSV") { Some('\t') } else { None });
    }
    let mut text = crate::util::expand_tabs(&text, 4);
    if kind == Some("Markdown") {
        return crate::markdown::render(&text, width, Some(height));
    }
    if kind == Some("JSON") {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            text = serde_json::to_string_pretty(&v).unwrap_or(text);
        }
    }
    if let Some(lines) = syntect_lines(&text, Some(filename), None, height) {
        return lines;
    }
    builtin(&text, &ext, height)
}

pub fn plain(text: &str, height: usize) -> Vec<Line> {
    text.split('\n').take(height).map(|l| vec![(l.to_string(), "text".to_string())]).collect()
}

/// [(text, role)] spanning newlines -> rich lines.
pub fn split_lines(segments: impl IntoIterator<Item = Seg>, height: usize) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    let mut current: Line = Vec::new();
    for (text, role) in segments {
        for (i, part) in text.split('\n').enumerate() {
            if i > 0 {
                lines.push(std::mem::take(&mut current));
                if lines.len() >= height {
                    return lines;
                }
            }
            if !part.is_empty() {
                current.push((part.to_string(), role.clone()));
            }
        }
    }
    if !current.is_empty() && lines.len() < height {
        lines.push(current);
    }
    lines
}

// ---------------------------------------------------------------------------
// syntect
// ---------------------------------------------------------------------------

fn syntaxes() -> &'static SyntaxSet {
    static SS: OnceLock<SyntaxSet> = OnceLock::new();
    SS.get_or_init(SyntaxSet::load_defaults_newlines)
}

struct Selectors {
    rules: Vec<(Scope, &'static str)>,
}

fn selectors() -> &'static Selectors {
    static S: OnceLock<Selectors> = OnceLock::new();
    S.get_or_init(|| {
        // in order of priority, like fx's token -> role table
        let table: &[(&str, &str)] = &[
            ("comment", "syn_comment"),
            ("string", "syn_string"),
            ("constant.numeric", "syn_number"),
            ("constant.language", "syn_number"),
            ("constant.character", "syn_number"),
            ("constant.other", "syn_number"),
            // declarations (def, class, fn, struct …) read as keywords, like Pygments
            ("storage.type.function", "syn_keyword"),
            ("storage.type.class", "syn_keyword"),
            ("storage.type.struct", "syn_keyword"),
            ("storage.type.enum", "syn_keyword"),
            ("storage.type.trait", "syn_keyword"),
            ("storage.type.impl", "syn_keyword"),
            ("storage.type.interface", "syn_keyword"),
            ("storage.type.namespace", "syn_keyword"),
            ("storage.type.module", "syn_keyword"),
            ("storage.modifier", "syn_keyword"),
            ("storage.type", "syn_type"),
            ("support.type", "syn_type"),
            ("support.class", "syn_type"),
            ("entity.name.type", "syn_type"),
            ("entity.name.class", "syn_type"),
            ("entity.other.inherited-class", "syn_type"),
            ("support.function.builtin", "syn_type"),
            ("variable.language", "syn_type"),
            ("keyword.operator.word", "syn_keyword"), // and, or, not, in, is
            ("keyword.operator", "text"),             // + - = …: plain, like Pygments
            ("punctuation", "text"),
            ("keyword", "syn_keyword"),
            ("storage", "syn_keyword"),
            ("markup.heading", "syn_keyword"),
            ("entity.name.tag", "syn_keyword"),
            ("entity.name.section", "syn_keyword"),
            ("entity.name.function", "syn_func"),
            ("support.function", "syn_func"),
            ("variable.function", "syn_func"),
            ("meta.function-call", "syn_func"),
            ("entity.other.attribute-name", "syn_func"),
            ("meta.annotation", "syn_func"),
            ("punctuation.definition.annotation", "syn_func"),
        ];
        Selectors { rules: table.iter().map(|(s, r)| (Scope::new(s).unwrap(), *r)).collect() }
    })
}

fn role_for(stack: &ScopeStack) -> &'static str {
    let sel = selectors();
    for (scope, role) in &sel.rules {
        if stack.as_slice().iter().rev().any(|s| scope.is_prefix_of(*s)) {
            return role;
        }
    }
    "text"
}

fn find_syntax(filename: Option<&str>, lang: Option<&str>) -> Option<&'static SyntaxReference> {
    let ss = syntaxes();
    if let Some(l) = lang {
        fn aliases(l: &str) -> &str {
            match l {
                "py" | "python3" => "python",
                "js" | "javascript" | "jsx" | "mjs" => "js",
                "ts" | "typescript" | "tsx" => "ts",
                "sh" | "bash" | "zsh" | "shell" | "console" | "fish" => "sh",
                "rs" | "rust" => "rs",
                "c++" | "cpp" => "cpp",
                "yml" | "yaml" => "yaml",
                "md" | "markdown" => "md",
                "golang" | "go" => "go",
                "rb" | "ruby" => "rb",
                other => other,
            }
        }
        let l = aliases(l);
        return ss.find_syntax_by_token(l).or_else(|| ss.find_syntax_by_extension(l));
    }
    let name = crate::util::basename(filename?);
    if let Some(s) = ss.find_syntax_by_extension(&name) {
        return Some(s); // whole names like Makefile
    }
    let (_, ext) = crate::fs::split_ext(&name);
    if ext.len() > 1 {
        return ss.find_syntax_by_extension(&ext[1..]).or_else(|| ss.find_syntax_by_extension(&ext[1..].to_lowercase()));
    }
    None
}

/// Highlighted rich lines, or None when no grammar fits.
fn syntect_lines(text: &str, filename: Option<&str>, lang: Option<&str>, height: usize) -> Option<Vec<Line>> {
    let syntax = find_syntax(filename, lang)?;
    if syntax.name == "Plain Text" {
        return None;
    }
    let ss = syntaxes();
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut out: Vec<Line> = Vec::new();
    // only parse what will be shown (plus a little, so multi-line strings start right)
    for raw in text.split('\n').take(height) {
        if raw.len() > LONG_LINE {
            // minified code: highlighting one huge line takes far too long
            out.push(vec![(raw.to_string(), "text".into())]);
            continue;
        }
        let line = format!("{raw}\n");
        let ops = match state.parse_line(&line, ss) {
            Ok(ops) => ops,
            Err(_) => return Some(plain(text, height)),
        };
        let mut segs: Line = Vec::new();
        let mut pos = 0;
        for (at, op) in ops {
            if at > pos {
                push_seg(&mut segs, &line[pos..at], role_for(&stack));
                pos = at;
            }
            let _ = stack.apply(&op);
        }
        if pos < line.len() {
            push_seg(&mut segs, &line[pos..], role_for(&stack));
        }
        if let Some(last) = segs.last_mut() {
            if last.0.ends_with('\n') {
                last.0.pop();
            }
            if last.0.is_empty() {
                segs.pop();
            }
        }
        out.push(segs);
    }
    Some(out)
}

fn push_seg(segs: &mut Line, text: &str, role: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = segs.last_mut() {
        if last.1 == role {
            last.0.push_str(text);
            return;
        }
    }
    segs.push((text.to_string(), role.to_string()));
}

/// Highlight code in a named language (Markdown code blocks).
pub fn highlight_lang(text: &str, lang: &str, height: usize) -> Option<Vec<Line>> {
    syntect_lines(text, None, Some(lang), height).or_else(|| {
        let ext = match lang {
            "python" | "py" => ".py",
            "javascript" | "js" | "typescript" | "ts" => ".js",
            "sh" | "bash" | "shell" | "fish" | "zsh" => ".sh",
            "c" | "cpp" | "c++" => ".c",
            "go" => ".go",
            "rust" | "rs" => ".rs",
            "java" | "kotlin" => ".java",
            _ => return None,
        };
        Some(builtin(text, ext, height))
    })
}

// ---------------------------------------------------------------------------
// built-in fallback
// ---------------------------------------------------------------------------

fn keywords(lang: &str) -> &'static str {
    match lang {
        "py" => "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield None True False",
        "js" => "async await break case catch class const continue default delete do else export extends finally for function if import in instanceof let new return switch this throw try typeof var void while yield null true false undefined interface type enum implements",
        "sh" => "if then else elif fi for while until do done case esac in function return local export set unset echo exit source end begin and or not",
        "c" => "auto break case char const continue default do double else enum extern float for goto if int long register return short signed sizeof static struct switch typedef union unsigned void volatile while class public private protected namespace template typename new delete bool true false nullptr",
        "go" => "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var nil true false",
        "rs" => "as async await break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
        _ => "abstract boolean break byte case catch char class continue default do double else enum extends final finally float for if implements import instanceof int interface long new package private protected public return short static super switch this throw throws try void while null true false fun val var",
    }
}

fn lang_of(ext: &str) -> Option<&'static str> {
    Some(match ext {
        ".py" | ".pyw" => "py",
        ".js" | ".mjs" | ".ts" | ".tsx" | ".jsx" | ".json" => "js",
        ".sh" | ".bash" | ".zsh" | ".fish" => "sh",
        ".c" | ".h" | ".cc" | ".cpp" | ".hpp" => "c",
        ".go" => "go",
        ".rs" => "rs",
        ".java" | ".kt" => "java",
        _ => return None,
    })
}

/// A code file (prose reads best wrapped; code reads best unwrapped).
pub fn is_code(filename: &str) -> bool {
    let (_, ext) = crate::fs::split_ext(filename);
    lang_of(&ext.to_lowercase()).is_some()
}

fn builtin(text: &str, ext: &str, height: usize) -> Vec<Line> {
    let Some(lang) = lang_of(ext) else { return plain(text, height) };
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    let token = TOKEN.get_or_init(|| {
        Regex::new(
            r#"(?s)(?P<comment>\#[^\n]*|//[^\n]*|/\*.*?\*/)|(?P<string>"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`[^`]*`)|(?P<number>\b\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?\b|\b0x[0-9a-fA-F]+\b)|(?P<word>[A-Za-z_][A-Za-z0-9_]*)(?P<call>\s*\()?"#,
        )
        .unwrap()
    });
    let kw: std::collections::HashSet<&str> = keywords(lang).split(' ').collect();
    let line_comment = if lang == "py" || lang == "sh" { "#" } else { "//" };
    let head: String = text.split('\n').take(height + 5).collect::<Vec<_>>().join("\n");
    let mut segs: Vec<Seg> = Vec::new();
    let mut pos = 0;
    let mut search_from = 0;
    while let Some(m) = token.captures_at(&head, search_from) {
        let whole = m.get(0).unwrap();
        if whole.start() > pos {
            segs.push((head[pos..whole.start()].to_string(), "text".into()));
        }
        if let Some(c) = m.name("comment") {
            let c = c.as_str();
            if (c.starts_with('#') || c.starts_with("//")) && !c.starts_with(line_comment) {
                // e.g. '#' in C or '//' in Python: just one character
                segs.push((c[..1].to_string(), "text".into()));
                pos = whole.start() + 1;
                search_from = pos;
                continue;
            }
            segs.push((c.to_string(), "syn_comment".into()));
        } else if let Some(s) = m.name("string") {
            segs.push((s.as_str().to_string(), "syn_string".into()));
        } else if let Some(n) = m.name("number") {
            segs.push((n.as_str().to_string(), "syn_number".into()));
        } else if let Some(w) = m.name("word") {
            let call = m.name("call");
            let role = if kw.contains(w.as_str()) { "syn_keyword" } else if call.is_some() { "syn_func" } else { "text" };
            segs.push((w.as_str().to_string(), role.into()));
            if let Some(c) = call {
                segs.push((c.as_str().to_string(), "text".into()));
            }
        }
        pos = whole.end();
        search_from = pos.max(whole.start() + 1);
        if search_from > head.len() {
            break;
        }
    }
    if pos < head.len() {
        segs.push((head[pos..].to_string(), "text".into()));
    }
    split_lines(segs, height)
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

/// Parse CSV records (quotes, doubled quotes, quoted newlines).
pub fn parse_csv(text: &str, delim: char, limit: usize) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    let mut field_started = false;
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if !field_started => {
                quoted = true;
                field_started = true;
            }
            c if c == delim => {
                row.push(std::mem::take(&mut field));
                field_started = false;
            }
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                field_started = false;
                if rows.len() >= limit {
                    return rows;
                }
            }
            c => {
                field.push(c);
                field_started = true;
            }
        }
    }
    if field_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Guess the delimiter: the one that splits the first lines most consistently.
fn sniff(sample: &str) -> char {
    let lines: Vec<&str> = sample.lines().take(20).filter(|l| !l.is_empty()).collect();
    let mut best = (',', 0usize);
    for d in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| l.matches(d).count()).collect();
        if counts.is_empty() || counts[0] == 0 {
            continue;
        }
        let consistent = counts.iter().filter(|&&c| c == counts[0]).count();
        let score = consistent * 100 + counts[0];
        if score > best.1 {
            best = (d, score);
        }
    }
    best.0
}

fn looks_numeric(s: &str) -> bool {
    let t = s.trim();
    !t.is_empty() && t.parse::<f64>().is_ok()
}

/// CSV / TSV as an aligned table (header row in bold).
pub fn csv_table(text: &str, width: usize, height: usize, delimiter: Option<char>) -> Vec<Line> {
    let sample: String = text.chars().take(8192).collect();
    let delim = delimiter.unwrap_or_else(|| sniff(&sample));
    let rows = parse_csv(text, delim, height.max(2));
    let rows: Vec<Vec<String>> = rows.into_iter().filter(|r| !(r.len() == 1 && r[0].is_empty())).collect();
    if rows.is_empty() {
        return Vec::new();
    }
    // a header row: its cells aren't numbers where the rows below have numbers
    let header = rows.len() < 2 || rows[0].iter().enumerate().any(|(i, c)| !looks_numeric(c) && rows[1..].iter().any(|r| r.get(i).is_some_and(|x| looks_numeric(x))))
        || rows[0].iter().all(|c| !looks_numeric(c));
    crate::markdown::table(&rows, width, &[], header, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_keywords_are_coloured() {
        let lines = render("def greet(name):\n    return 'hi'  # say hi\n", "code.py", 10, 80, true);
        let roles: Vec<&str> = lines[0].iter().map(|(_, r)| r.as_str()).collect();
        assert!(roles.contains(&"syn_keyword"), "{lines:?}");
        assert!(lines[1].iter().any(|(t, r)| t.contains("# say hi") && r == "syn_comment"), "{lines:?}");
    }

    #[test]
    fn json_and_csv() {
        let lines = render("{\"a\":1,\"b\":[1,2]}", "x.json", 50, 80, true);
        let text: Vec<String> = lines.iter().map(|l| l.iter().map(|(t, _)| t.as_str()).collect()).collect();
        assert_eq!(text[0], "{");
        assert!(text[1].contains("\"a\": 1"));
        let t = csv_table("name,age\nann,31\n\"b, c\",40\n", 80, 100, None);
        let s: Vec<String> = t.iter().map(|l| l.iter().map(|(t, _)| t.as_str()).collect()).collect();
        assert!(s.iter().any(|l| l.contains("b, c")), "{s:?}");
        assert!(t[1].iter().any(|(_, r)| r.contains("bold")));
    }

    #[test]
    fn builtin_for_unknown_grammars() {
        let lines = builtin("function x\n  echo hi # c\nend\n", ".fish", 10);
        assert!(lines[1].iter().any(|(_, r)| r == "syn_comment"));
    }
}
