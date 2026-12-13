//! Colour themes: built-in definitions, style parsing and the Painter.
//!
//! A style string is "[attrs...] [FG] [on BG]"
//!   attrs:  bold dim underline reverse italic blink
//!   colors: default black red green yellow blue magenta cyan white,
//!           bright-<color>, or a number 0-255
//! The "cursor" role: if it sets a colour it replaces the row's style,
//! otherwise its attributes are added on top of the row's own colours.

use std::collections::HashMap;

use crate::screen::{Color, Style, A_BLINK, A_BOLD, A_DIM, A_ITALIC, A_REVERSE, A_UNDERLINE};

/// (role, description) in display order.
pub const ROLES: &[(&str, &str)] = &[
    ("header", "Top bar (path)"),
    ("tab", "Tabs"),
    ("tab_active", "Current tab"),
    ("status", "Status bar"),
    ("text", "Text and files"),
    ("dir", "Directories"),
    ("exec", "Executables"),
    ("link", "Symlinks"),
    ("broken", "Broken links"),
    ("marked", "Marked entries"),
    ("cursor", "Selected row"),
    ("dim", "Sizes and hints"),
    ("border", "Borders"),
    ("message", "Messages"),
    ("error", "Errors"),
    ("syn_keyword", "Code: keywords and headings"),
    ("syn_string", "Code: strings and code blocks"),
    ("syn_comment", "Code: comments"),
    ("syn_number", "Code: numbers and constants"),
    ("syn_func", "Code: functions and links"),
    ("syn_type", "Code: types and builtins"),
    ("git_modified", "Git: modified"),
    ("git_new", "Git: new / untracked"),
    ("git_ignored", "Git: ignored"),
    ("hover", "Row under the mouse"),
    ("hover_accent", "Hover bar (animated)"),
];

pub fn role_label(role: &str) -> &'static str {
    ROLES.iter().find(|(r, _)| *r == role).map(|(_, d)| *d).unwrap_or("")
}

pub type Theme = Vec<(String, String)>; // (role, style), in role order

macro_rules! theme {
    ($($role:literal => $spec:literal),* $(,)?) => {
        &[$(($role, $spec)),*]
    };
}

pub const BUILTIN_THEMES: &[(&str, &[(&str, &str)])] = &[
    ("default", theme! {
        "tab" => "black on cyan", "tab_active" => "bold white on blue",
        "header" => "bold black on cyan", "status" => "black on cyan",
        "text" => "default", "dir" => "bold blue", "exec" => "green", "link" => "cyan",
        "broken" => "red", "marked" => "bold yellow", "cursor" => "reverse",
        "dim" => "bright-black", "border" => "bright-black", "message" => "default",
        "error" => "bold red",
        "syn_keyword" => "bold magenta", "syn_string" => "green", "syn_comment" => "bright-black",
        "syn_number" => "cyan", "syn_func" => "blue", "syn_type" => "yellow", "git_modified" => "yellow",
        "git_new" => "green", "git_ignored" => "bright-black",
        "hover" => "bold", "hover_accent" => "cyan",
    }),
    ("gruvbox", theme! {
        "tab" => "235 on 214", "tab_active" => "bold 223 on 237",
        "header" => "bold 235 on 214", "status" => "223 on 237", "text" => "223",
        "dir" => "bold 109", "exec" => "142", "link" => "175", "broken" => "167",
        "marked" => "bold 214", "cursor" => "bold 235 on 108", "dim" => "245",
        "border" => "239", "message" => "223", "error" => "bold 167",
        "syn_keyword" => "bold 167", "syn_string" => "142", "syn_comment" => "245", "syn_number" => "175",
        "syn_func" => "108", "syn_type" => "214", "git_modified" => "214", "git_new" => "142", "git_ignored" => "245",
        "hover" => "on 237", "hover_accent" => "214",
    }),
    ("nord", theme! {
        "tab" => "236 on 110", "tab_active" => "bold 253 on 238",
        "header" => "bold 236 on 110", "status" => "253 on 238", "text" => "253",
        "dir" => "bold 110", "exec" => "150", "link" => "139", "broken" => "174",
        "marked" => "bold 222", "cursor" => "236 on 109", "dim" => "244",
        "border" => "240", "message" => "253", "error" => "bold 174",
        "syn_keyword" => "bold 110", "syn_string" => "150", "syn_comment" => "244", "syn_number" => "139",
        "syn_func" => "109", "syn_type" => "222", "git_modified" => "222", "git_new" => "150", "git_ignored" => "244",
        "hover" => "on 238", "hover_accent" => "110",
    }),
    ("dracula", theme! {
        "tab" => "236 on 141", "tab_active" => "bold 253 on 236",
        "header" => "bold 236 on 141", "status" => "253 on 238", "text" => "253",
        "dir" => "bold 141", "exec" => "84", "link" => "117", "broken" => "203",
        "marked" => "bold 228", "cursor" => "bold 236 on 212", "dim" => "61",
        "border" => "61", "message" => "253", "error" => "bold 203",
        "syn_keyword" => "bold 212", "syn_string" => "228", "syn_comment" => "61", "syn_number" => "141",
        "syn_func" => "84", "syn_type" => "117", "git_modified" => "228", "git_new" => "84", "git_ignored" => "61",
        "hover" => "on 238", "hover_accent" => "212",
    }),
    ("solarized", theme! {
        "tab" => "230 on 33", "tab_active" => "bold 230 on 24",
        "header" => "bold 230 on 33", "status" => "230 on 24", "text" => "246",
        "dir" => "bold 33", "exec" => "64", "link" => "37", "broken" => "160",
        "marked" => "bold 136", "cursor" => "230 on 240", "dim" => "242",
        "border" => "240", "message" => "246", "error" => "bold 160",
        "syn_keyword" => "bold 64", "syn_string" => "37", "syn_comment" => "242", "syn_number" => "125",
        "syn_func" => "33", "syn_type" => "136", "git_modified" => "136", "git_new" => "64", "git_ignored" => "242",
        "hover" => "on 235", "hover_accent" => "33",
    }),
    ("mono", theme! {
        "tab" => "reverse", "tab_active" => "bold underline",
        "header" => "bold reverse", "status" => "reverse", "text" => "default",
        "dir" => "bold", "exec" => "default", "link" => "underline", "broken" => "dim",
        "marked" => "bold underline", "cursor" => "reverse", "dim" => "dim",
        "border" => "dim", "message" => "default", "error" => "bold",
        "syn_keyword" => "bold", "syn_string" => "default", "syn_comment" => "dim", "syn_number" => "default",
        "syn_func" => "bold", "syn_type" => "underline", "git_modified" => "bold", "git_new" => "underline",
        "git_ignored" => "dim",
        "hover" => "bold", "hover_accent" => "default",
    }),
];

/// Offered only when caelestia is installed: it writes its Material colours
/// into the terminal palette, primary/secondary/tertiary in slots 16/17/18,
/// so this theme follows scheme changes live.
pub const CAELESTIA_THEME: &[(&str, &str)] = theme! {
    "header" => "bold 16 on black", "tab" => "17 on black", "tab_active" => "bold black on 16",
    "status" => "17 on black", "text" => "default", "dir" => "bold blue", "exec" => "bold green",
    "link" => "cyan", "broken" => "red", "marked" => "bold 18", "cursor" => "bold black on 17",
    "dim" => "bright-black", "border" => "black", "message" => "default", "error" => "bold red",
    "syn_keyword" => "bold 16", "syn_string" => "18", "syn_comment" => "bright-black",
    "syn_number" => "cyan", "syn_func" => "blue", "syn_type" => "17", "git_modified" => "18",
    "git_new" => "green", "git_ignored" => "bright-black", "hover" => "on black", "hover_accent" => "16",
};

pub fn builtin_theme(name: &str) -> Option<Theme> {
    if name == "caelestia" {
        return Some(to_theme(CAELESTIA_THEME));
    }
    BUILTIN_THEMES.iter().find(|(n, _)| *n == name).map(|(_, t)| to_theme(t))
}

pub fn to_theme(pairs: &[(&str, &str)]) -> Theme {
    pairs.iter().map(|(r, s)| (r.to_string(), s.to_string())).collect()
}

pub fn theme_get<'a>(theme: &'a Theme, role: &str) -> Option<&'a str> {
    theme.iter().find(|(r, _)| r == role).map(|(_, s)| s.as_str())
}

pub fn theme_set(theme: &mut Theme, role: &str, spec: &str) {
    if let Some(slot) = theme.iter_mut().find(|(r, _)| r == role) {
        slot.1 = spec.to_string();
    } else {
        theme.push((role.to_string(), spec.to_string()));
    }
}

const COLOR_NAMES: &[&str] = &["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
const ATTR_ORDER: &[&str] = &["bold", "dim", "underline", "reverse", "italic", "blink"];

pub fn parse_color(word: &str) -> Result<i32, String> {
    let w = word.to_lowercase();
    if w == "default" {
        return Ok(-1);
    }
    if let Some(i) = COLOR_NAMES.iter().position(|c| *c == w) {
        return Ok(i as i32);
    }
    if let Some(rest) = w.strip_prefix("bright-") {
        if let Some(i) = COLOR_NAMES.iter().position(|c| *c == rest) {
            return Ok(i as i32 + 8);
        }
    }
    if !w.is_empty() && w.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = w.parse::<i32>() {
            if (0..=255).contains(&n) {
                return Ok(n);
            }
        }
    }
    Err(format!("unknown color '{word}'"))
}

/// -1 -> 'default', 4 -> 'blue', 12 -> 'bright-blue', 200 -> '200'.
pub fn color_label(c: i32) -> String {
    if c < 0 {
        "default".into()
    } else if c < 8 {
        COLOR_NAMES[c as usize].into()
    } else if c < 16 {
        format!("bright-{}", COLOR_NAMES[(c - 8) as usize])
    } else {
        c.to_string()
    }
}

/// Rough RGB of an xterm-256 colour.
pub fn approx_rgb(c: i32) -> (u8, u8, u8) {
    const BASE16: [(u8, u8, u8); 16] = [
        (0, 0, 0), (205, 0, 0), (0, 205, 0), (205, 205, 0), (0, 0, 238), (205, 0, 205),
        (0, 205, 205), (229, 229, 229), (127, 127, 127), (255, 0, 0), (0, 255, 0),
        (255, 255, 0), (92, 92, 255), (255, 0, 255), (0, 255, 255), (255, 255, 255),
    ];
    if c < 16 {
        return BASE16[c.max(0) as usize];
    }
    if c < 232 {
        const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
        let c = (c - 16) as usize;
        return (STEPS[c / 36], STEPS[(c / 6) % 6], STEPS[c % 6]);
    }
    let level = (8 + 10 * (c - 232)) as u8;
    (level, level, level)
}

pub fn is_light(c: i32) -> bool {
    let (r, g, b) = approx_rgb(c);
    0.299 * r as f64 + 0.587 * g as f64 + 0.114 * b as f64 > 140.0
}

fn attr_bit(name: &str) -> Option<u8> {
    Some(match name {
        "bold" => A_BOLD,
        "dim" => A_DIM,
        "underline" => A_UNDERLINE,
        "reverse" => A_REVERSE,
        "blink" => A_BLINK,
        "italic" => A_ITALIC,
        "normal" => 0,
        _ => return None,
    })
}

/// A parsed style: foreground, background (-1 = terminal default) and attributes.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StyleSpec {
    pub fg: i32,
    pub bg: i32,
    pub attrs: Vec<String>,
}

impl StyleSpec {
    pub fn parse(spec: &str) -> Result<StyleSpec, String> {
        let words: Vec<&str> = spec.split_whitespace().collect();
        let (mut fg, mut bg) = (None, None);
        let mut attrs: Vec<String> = Vec::new();
        let mut i = 0;
        while i < words.len() {
            let w = words[i].to_lowercase();
            if attr_bit(&w).is_some() {
                if w != "normal" && !attrs.contains(&w) {
                    attrs.push(w);
                }
            } else if w == "on" {
                if i + 1 >= words.len() {
                    return Err("'on' needs a background color".into());
                }
                bg = Some(parse_color(words[i + 1])?);
                i += 1;
            } else if fg.is_none() {
                fg = Some(parse_color(&w)?);
            } else {
                return Err(format!("unexpected '{}'", words[i]));
            }
            i += 1;
        }
        Ok(StyleSpec { fg: fg.unwrap_or(-1), bg: bg.unwrap_or(-1), attrs })
    }

    pub fn has_color(&self) -> bool {
        self.fg >= 0 || self.bg >= 0
    }

    pub fn attr_mask(&self) -> u8 {
        self.attrs.iter().filter_map(|a| attr_bit(a)).fold(0, |m, b| m | b)
    }

    pub fn has_attr(&self, a: &str) -> bool {
        self.attrs.iter().any(|x| x == a)
    }

    pub fn toggle_attr(&mut self, a: &str) {
        if self.has_attr(a) {
            self.attrs.retain(|x| x != a);
        } else {
            self.attrs.push(a.to_string());
        }
    }
}

impl std::fmt::Display for StyleSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts: Vec<String> =
            ATTR_ORDER.iter().filter(|a| self.has_attr(a)).map(|a| a.to_string()).collect();
        if self.fg >= 0 || (parts.is_empty() && self.bg < 0) {
            parts.push(color_label(self.fg));
        }
        if self.bg >= 0 {
            if self.fg < 0 && parts.is_empty() {
                parts.push("default".into());
            }
            parts.push("on".into());
            parts.push(color_label(self.bg));
        }
        write!(f, "{}", parts.join(" "))
    }
}

/// Turns a theme into cell styles.
pub struct Painter {
    pub name: String,
    pub theme: Theme,
    pub ncolors: i32,
    styles: HashMap<String, (Style, bool)>,
    spec_cache: HashMap<String, Option<Style>>,
}

impl Painter {
    pub fn new(ncolors: i32) -> Painter {
        Painter { name: String::new(), theme: Vec::new(), ncolors, styles: HashMap::new(), spec_cache: HashMap::new() }
    }

    /// How many colours the terminal can show (0 without colour).
    pub fn colors(&self) -> i32 {
        self.ncolors.min(256)
    }

    fn degrade(&self, c: i32) -> Color {
        if c < 0 || self.ncolors == 0 {
            Color::Default
        } else if c >= self.ncolors {
            Color::Idx((c % 8) as u8)
        } else {
            Color::Idx(c as u8)
        }
    }

    pub fn style_of(&self, s: &StyleSpec) -> Style {
        Style { fg: self.degrade(s.fg), bg: self.degrade(s.bg), attrs: s.attr_mask() }
    }

    pub fn apply(&mut self, name: &str, theme: &Theme) {
        self.name = name.to_string();
        self.theme = theme.clone();
        self.spec_cache.clear();
        self.styles.clear();
        for (role, _) in ROLES {
            let spec = theme_get(theme, role).unwrap_or("default");
            let parsed = StyleSpec::parse(spec).unwrap_or_default();
            self.styles.insert(role.to_string(), (self.style_of(&parsed), parsed.has_color()));
        }
    }

    pub fn style(&self, role: &str) -> Style {
        self.styles.get(role).map(|s| s.0).unwrap_or_default()
    }

    pub fn cursor(&self, base: Style) -> Style {
        let (s, has_color) = self.styles.get("cursor").copied().unwrap_or_default();
        if has_color {
            s
        } else {
            Style { attrs: base.attrs | s.attrs, ..base }
        }
    }

    /// Style for a style string (e.g. from LS_COLORS), or fallback.
    pub fn spec_style(&mut self, spec: &str, fallback: Style) -> Style {
        if !self.spec_cache.contains_key(spec) {
            let parsed = StyleSpec::parse(spec).ok().map(|s| self.style_of(&s));
            self.spec_cache.insert(spec.to_string(), parsed);
        }
        self.spec_cache[spec].unwrap_or(fallback)
    }

    /// An entry's own style under the hover style: the hover background with
    /// the entry's foreground, or hover attributes added on top when the
    /// hover style has no colour.
    pub fn hover_style(&self, role: &str) -> Style {
        let base = StyleSpec::parse(theme_get(&self.theme, role).unwrap_or("default")).unwrap_or_default();
        let hover = match StyleSpec::parse(theme_get(&self.theme, "hover").unwrap_or("bold")) {
            Ok(h) => h,
            Err(_) => return self.style(role),
        };
        if hover.bg >= 0 || hover.fg >= 0 {
            let mut attrs = base.attrs.clone();
            for a in &hover.attrs {
                if !attrs.contains(a) {
                    attrs.push(a.clone());
                }
            }
            let combined = StyleSpec { fg: if hover.fg >= 0 { hover.fg } else { base.fg }, bg: hover.bg, attrs };
            self.style_of(&combined)
        } else {
            let mut s = self.style(role);
            s.attrs |= hover.attr_mask();
            s
        }
    }

    /// A cell painted in colour c (with readable text on it).
    pub fn swatch(&self, c: i32) -> Option<Style> {
        if c < 0 || c >= self.colors() {
            return None;
        }
        Some(Style { fg: Color::Idx(self.swatch_fg(c) as u8), bg: Color::Idx(c as u8), attrs: 0 })
    }

    pub fn swatch_fg(&self, c: i32) -> i32 {
        if is_light(c) {
            0
        } else if self.colors() >= 16 {
            15
        } else {
            7
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_round_trip() {
        for s in ["bold yellow on blue", "reverse", "default on 237", "235 on 214", "default", "bold underline"] {
            let parsed = StyleSpec::parse(s).unwrap();
            assert_eq!(StyleSpec::parse(&parsed.to_string()).unwrap(), parsed, "{s}");
        }
        assert_eq!(StyleSpec::parse("on 237").unwrap().to_string(), "default on 237");
        assert!(StyleSpec::parse("bold purple").is_err());
        assert!(StyleSpec::parse("red on").is_err());
    }

    #[test]
    fn labels() {
        assert_eq!(color_label(-1), "default");
        assert_eq!(color_label(12), "bright-blue");
        assert_eq!(parse_color("bright-blue").unwrap(), 12);
    }
}
