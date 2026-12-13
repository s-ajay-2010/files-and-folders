//! What fx can learn from your shell setup.
//!
//!   fish:       universal variables (fish_color_*, fish_pager_color_*,
//!               fish_key_bindings) and config.fish (vi bindings, eza/lsd icons)
//!   caelestia:  its colour scheme lives in the terminal palette (slots 0-18)
//!   LS_COLORS:  file colours by type and extension
//!
//! Everything is read-only and optional: missing files simply mean "not set".

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use regex::Regex;

use crate::colors::rgb_to_256;
use crate::fs::Entry;
use crate::themes::{theme_set, Theme};

pub fn fish_dir() -> PathBuf {
    PathBuf::from(crate::util::config_home()).join("fish")
}

/// fish_variables escapes: \xNN, \uNNNN; '\x1e' separates list items.
fn decode_fish(value: &str) -> Vec<String> {
    let re_x = Regex::new(r"\\x([0-9a-fA-F]{2})").unwrap();
    let re_u = Regex::new(r"\\u([0-9a-fA-F]{4})").unwrap();
    let out = re_x.replace_all(value, |c: &regex::Captures| {
        char::from_u32(u32::from_str_radix(&c[1], 16).unwrap_or(63)).unwrap_or('?').to_string()
    });
    let out = re_u.replace_all(&out, |c: &regex::Captures| {
        char::from_u32(u32::from_str_radix(&c[1], 16).unwrap_or(63)).unwrap_or('?').to_string()
    });
    let out = out.replace("\\\\", "\\");
    out.split('\x1e').map(|s| s.to_string()).collect()
}

/// {name: [values]} from fish's fish_variables file.
pub fn universal_vars() -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    let re = Regex::new(r"^SETUVAR(?:\s+--export)?\s+([A-Za-z0-9_]+):(.*)$").unwrap();
    if let Ok(text) = fs::read(fish_dir().join("fish_variables")) {
        for line in String::from_utf8_lossy(&text).lines() {
            if let Some(c) = re.captures(line) {
                out.insert(c[1].to_string(), decode_fish(&c[2]));
            }
        }
    }
    out
}

fn config_texts() -> String {
    let dir = fish_dir();
    let mut files = vec![dir.join("config.fish")];
    for sub in ["conf.d", "functions"] {
        let mut more: Vec<PathBuf> = fs::read_dir(dir.join(sub))
            .map(|it| it.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |e| e == "fish")).collect())
            .unwrap_or_default();
        more.sort();
        files.extend(more);
    }
    files.iter().filter_map(|p| fs::read(p).ok()).map(|b| String::from_utf8_lossy(&b).into_owned()).collect::<Vec<_>>().join("\n")
}

/// A snapshot of the shell setup, read once at startup.
pub struct ShellEnv {
    pub vars: HashMap<String, Vec<String>>,
    pub config: String,
}

impl ShellEnv {
    pub fn load() -> ShellEnv {
        ShellEnv { vars: universal_vars(), config: config_texts() }
    }

    fn code(&self) -> String {
        self.config.lines().filter(|l| !l.trim().starts_with('#')).collect::<Vec<_>>().join("\n")
    }

    /// True when fish is set up for vi key bindings.
    pub fn vi_mode(&self) -> bool {
        let bindings = self.vars.get("fish_key_bindings").map(|v| v.join(" ")).unwrap_or_default();
        if bindings.contains("vi") {
            return true;
        }
        Regex::new(r"\bfish_(hybrid|vi)_key_bindings\b").unwrap().is_match(&self.code())
    }

    /// fish_color_* and fish_pager_color_* that are set.
    pub fn colours(&self) -> HashMap<String, Vec<String>> {
        self.vars
            .iter()
            .filter(|(k, v)| (k.starts_with("fish_color_") || k.starts_with("fish_pager_color_")) && v.iter().any(|x| !x.trim().is_empty()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// True when ls/eza/lsd is set up with icons (so a Nerd Font is in use).
    pub fn uses_icons(&self) -> bool {
        Regex::new(r"\b(eza|exa|lsd)\b[^\n]*--icons|\blsd\b").unwrap().is_match(&self.code())
    }

    pub fn has_caelestia(&self) -> bool {
        PathBuf::from(crate::util::state_home()).join("caelestia").join("scheme.json").exists()
    }

    pub fn ls_colors(&self) -> Vec<(String, String)> {
        parse_ls_colors(&std::env::var("LS_COLORS").unwrap_or_default())
    }
}

// ---------------------------------------------------------------------------
// fish colour values -> fx style strings
// ---------------------------------------------------------------------------

fn fish_name(w: &str) -> Option<&'static str> {
    Some(match w {
        "black" => "black",
        "red" => "red",
        "green" => "green",
        "yellow" => "yellow",
        "blue" => "blue",
        "magenta" | "purple" => "magenta",
        "cyan" => "cyan",
        "white" => "white",
        "grey" | "gray" => "bright-black",
        _ => return None,
    })
}

fn fish_colour(word: &str) -> Option<String> {
    let w = word.to_lowercase();
    if matches!(w.as_str(), "normal" | "default" | "reset" | "") {
        return Some("default".into());
    }
    if let Some(rest) = w.strip_prefix("br") {
        if let Some(base) = fish_name(rest) {
            return Some(if base.starts_with("bright-") { base.to_string() } else { format!("bright-{base}") });
        }
    }
    if let Some(n) = fish_name(&w) {
        return Some(n.to_string());
    }
    let hex = w.trim_start_matches('#');
    if (hex.len() == 3 || hex.len() == 6) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let hex = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect::<String>() } else { hex.to_string() };
        let v = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
        return Some(rgb_to_256(v(0), v(2), v(4)).to_string());
    }
    None
}

/// ['brblue', '--bold', '--background=222'] -> 'bold bright-blue on 235'.
pub fn fish_style(tokens: &[String]) -> Option<String> {
    let (mut fg, mut bg): (Option<String>, Option<String>) = (None, None);
    let mut attrs: Vec<&str> = Vec::new();
    let flag = |w: &str| -> Option<&'static str> {
        Some(match w {
            "--bold" | "-o" => "bold",
            "--underline" | "-u" => "underline",
            "--italics" | "-i" => "italic",
            "--dim" | "-d" => "dim",
            "--reverse" | "-r" => "reverse",
            _ => return None,
        })
    };
    let joined = tokens.join(" ");
    let words: Vec<&str> = joined.split_whitespace().collect();
    let mut i = 0;
    while i < words.len() {
        let w = words[i];
        if let Some(a) = flag(w) {
            attrs.push(a);
        } else if let Some(v) = w.strip_prefix("--background=") {
            bg = fish_colour(v);
        } else if (w == "-b" || w == "--background") && i + 1 < words.len() {
            bg = fish_colour(words[i + 1]);
            i += 1;
        } else if w.starts_with("-b") && w.len() > 2 {
            bg = fish_colour(&w[2..]);
        } else if w.starts_with("--underline=") {
            attrs.push("underline");
        } else if !w.starts_with('-') && fg.is_none() {
            fg = fish_colour(w);
        }
        i += 1;
    }
    if fg.is_none() && bg.is_none() && attrs.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = Vec::new();
    for a in attrs {
        if !parts.iter().any(|p| p == a) {
            parts.push(a.to_string());
        }
    }
    if fg.as_deref().map_or(false, |f| f != "default") || (parts.is_empty() && bg.is_none()) {
        parts.push(fg.clone().unwrap_or_else(|| "default".into()));
    }
    if let Some(b) = bg.filter(|b| b != "default") {
        if parts.is_empty() {
            parts.push("default".into());
        }
        parts.push("on".into());
        parts.push(b);
    }
    Some(parts.join(" "))
}

const ROLE_SOURCES: &[(&str, &[&str])] = &[
    ("text", &["fish_color_normal"]),
    ("dir", &["fish_color_cwd", "fish_color_valid_path"]),
    ("exec", &["fish_color_command"]),
    ("link", &["fish_color_valid_path"]),
    ("broken", &["fish_color_error"]),
    ("error", &["fish_color_error"]),
    ("dim", &["fish_color_autosuggestion", "fish_pager_color_description"]),
    ("marked", &["fish_color_search_match", "fish_color_selection"]),
    ("cursor", &["fish_pager_color_selected_background", "fish_color_selection"]),
    ("message", &["fish_color_normal"]),
    ("syn_keyword", &["fish_color_keyword", "fish_color_command"]),
    ("syn_string", &["fish_color_quote"]),
    ("syn_comment", &["fish_color_comment"]),
    ("syn_number", &["fish_color_param"]),
    ("syn_func", &["fish_color_command"]),
    ("syn_type", &["fish_color_operator", "fish_color_escape"]),
    ("git_modified", &["fish_color_param"]),
    ("git_new", &["fish_color_command"]),
    ("git_ignored", &["fish_color_autosuggestion", "fish_color_comment"]),
    ("hover", &["fish_color_selection", "fish_pager_color_selected_background"]),
    ("hover_accent", &["fish_color_command"]),
];

/// base with every role fish has a colour for replaced.
pub fn fish_theme(colours: &HashMap<String, Vec<String>>, base: &Theme) -> Theme {
    let mut theme = base.clone();
    for (role, sources) in ROLE_SOURCES {
        for var in *sources {
            if let Some(v) = colours.get(*var) {
                if let Some(mut style) = fish_style(v) {
                    if *role == "cursor" && !style.contains(" on ") && !style.contains("reverse") {
                        style = "reverse".into(); // a pager colour without a background: keep it visible
                    }
                    theme_set(&mut theme, role, &style);
                    break;
                }
            }
        }
    }
    theme
}

// ---------------------------------------------------------------------------
// LS_COLORS
// ---------------------------------------------------------------------------

const BASIC: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/// '01;38;5;208' -> 'bold 208'; None if it sets nothing.
pub fn sgr_style(codes: &str) -> Option<String> {
    let parts: Vec<&str> = codes.split(';').filter(|p| !p.is_empty()).collect();
    let mut attrs: Vec<&str> = Vec::new();
    let (mut fg, mut bg): (Option<String>, Option<String>) = (None, None);
    let mut i = 0;
    while i < parts.len() {
        let p = parts[i].trim_start_matches('0');
        let p = if p.is_empty() { "0" } else { p };
        let n: Option<i32> = p.parse().ok();
        match p {
            "1" => attrs.push("bold"),
            "2" => attrs.push("dim"),
            "3" => attrs.push("italic"),
            "4" => attrs.push("underline"),
            "7" => attrs.push("reverse"),
            "38" | "48" if i + 2 < parts.len() && parts[i + 1] == "5" => {
                let val = parts[i + 2].parse::<i32>().map(|v| v.to_string()).ok();
                if p == "38" { fg = val } else { bg = val }
                i += 2;
            }
            "38" | "48" if i + 4 < parts.len() && parts[i + 1] == "2" => {
                let c: Vec<u8> = parts[i + 2..i + 5].iter().map(|x| x.parse().unwrap_or(0)).collect();
                let val = Some(rgb_to_256(c[0], c[1], c[2]).to_string());
                if p == "38" { fg = val } else { bg = val }
                i += 4;
            }
            _ => match n {
                Some(v @ 30..=37) => fg = Some(BASIC[(v - 30) as usize].into()),
                Some(v @ 90..=97) => fg = Some(format!("bright-{}", BASIC[(v - 90) as usize])),
                Some(v @ 40..=47) => bg = Some(BASIC[(v - 40) as usize].into()),
                Some(v @ 100..=107) => bg = Some(format!("bright-{}", BASIC[(v - 100) as usize])),
                _ => {}
            },
        }
        i += 1;
    }
    if attrs.is_empty() && fg.is_none() && bg.is_none() {
        return None;
    }
    let mut out: Vec<String> = Vec::new();
    for a in &attrs {
        if !out.iter().any(|o| o == a) {
            out.push(a.to_string());
        }
    }
    let had_fg = fg.is_some();
    if let Some(f) = fg {
        out.push(f);
    }
    if let Some(b) = bg {
        if !had_fg && attrs.is_empty() {
            out.push("default".into());
        }
        out.push("on".into());
        out.push(b);
    }
    Some(out.join(" "))
}

/// [('di', style), ('*.tar', style), …] for the entries fx can use.
pub fn parse_ls_colors(value: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for item in value.split(':') {
        if let Some((key, codes)) = item.split_once('=') {
            if let Some(style) = sgr_style(codes) {
                out.retain(|(k, _)| k != key);
                out.push((key.to_string(), style));
            }
        }
    }
    out
}

/// The LS_COLORS style for an entry, or None.
pub fn ls_colour_for(colours: &[(String, String)], e: &Entry) -> Option<String> {
    if colours.is_empty() {
        return None;
    }
    let get = |k: &str| colours.iter().find(|(key, _)| key == k).map(|(_, s)| s.clone());
    if e.is_link {
        return get(if e.broken() { "or" } else { "ln" });
    }
    if e.is_dir {
        return get("di");
    }
    let lower = e.lower.as_str();
    let mut best: Option<(&str, &str)> = None;
    for (key, style) in colours {
        if let Some(suffix) = key.strip_prefix('*') {
            if e.name.ends_with(suffix) || lower.ends_with(&suffix.to_lowercase()) {
                if best.map_or(true, |(k, _)| key.len() > k.len()) {
                    best = Some((key, style)); // the longest suffix wins (*.tar.gz over *.gz)
                }
            }
        }
    }
    if let Some((_, s)) = best {
        return Some(s.to_string());
    }
    if e.is_exec() {
        return get("ex");
    }
    get("fi")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sgr_and_fish() {
        assert_eq!(sgr_style("01;38;5;208").as_deref(), Some("bold 208"));
        assert_eq!(sgr_style("01;34").as_deref(), Some("bold blue"));
        assert_eq!(sgr_style("0"), None);
        assert_eq!(sgr_style("40;33").as_deref(), Some("yellow on black"));
        let t = |s: &str| fish_style(&[s.to_string()]);
        assert_eq!(t("brblue --bold").as_deref(), Some("bold bright-blue"));
        assert_eq!(t("normal").as_deref(), Some("default"));
        assert_eq!(t("--background=brblack").as_deref(), Some("default on bright-black"));
    }
}
