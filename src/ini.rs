//! Reading INI files, and updating them without losing the user's comments.

use std::fs;
use std::path::Path;

use regex::Regex;

/// Sections in file order, each with its (key, value) pairs in order.
#[derive(Default, Debug, Clone)]
pub struct Ini {
    pub sections: Vec<(String, Vec<(String, String)>)>,
}

impl Ini {
    pub fn section(&self, name: &str) -> Option<&Vec<(String, String)>> {
        self.sections.iter().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.section(section)?.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
}

/// Parse an INI file. Problems are appended to warnings, never raised.
pub fn read(path: &Path, warnings: &mut Vec<String>) -> Ini {
    let mut ini = Ini::default();
    let text = match fs::read(path) {
        Ok(b) => match String::from_utf8(b) {
            Ok(t) => t,
            Err(_) => {
                warnings.push(format!("{}: not UTF-8", file_name(path)));
                return ini;
            }
        },
        Err(_) => return ini,
    };
    let mut current: Option<usize> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim_end();
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }
        if trimmed.starts_with('[') {
            if let Some(end) = trimmed.find(']') {
                let name = trimmed[1..end].trim().to_string();
                current = Some(match ini.sections.iter().position(|(s, _)| *s == name) {
                    Some(i) => i,
                    None => {
                        ini.sections.push((name, Vec::new()));
                        ini.sections.len() - 1
                    }
                });
                continue;
            }
        }
        let Some(eq) = line.find('=') else {
            warnings.push(format!("{}: line {}: expected key = value", file_name(path), n + 1));
            continue;
        };
        let Some(sec) = current else {
            warnings.push(format!("{}: line {}: setting outside a [section]", file_name(path), n + 1));
            continue;
        };
        let key = line[..eq].trim().to_string();
        let mut value = line[eq + 1..].to_string();
        // inline comments: ';' after whitespace (like configparser)
        let bytes: Vec<char> = value.chars().collect();
        for i in 1..bytes.len() {
            if bytes[i] == ';' && bytes[i - 1].is_whitespace() {
                value = bytes[..i].iter().collect();
                break;
            }
        }
        let value = value.trim().to_string();
        let items = &mut ini.sections[sec].1;
        if let Some(slot) = items.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = value;
        } else {
            items.push((key, value));
        }
    }
    ini
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
}

fn header_name(header: &str) -> String {
    let t = header.trim();
    let inner = &t[1..];
    inner.split(']').next().unwrap_or("").trim().to_string()
}

fn is_setting(line: &str) -> bool {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\s*[^=;#\s\[][^=]*=").unwrap()).is_match(line)
}

pub enum Change<'a> {
    /// set these keys (existing lines are replaced in place)
    Set(&'a [(String, String)]),
    /// the section's body becomes exactly these values
    Replace(&'a [(String, String)]),
    /// remove the section
    Drop,
}

/// Change one section of an INI file in place.
pub fn update(path: &Path, section: &str, change: Change) -> std::io::Result<()> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let header_re = Regex::new(r"^\s*\[[^\]]+\]").unwrap();
    let key_re = Regex::new(r"^\s*([^=;#\s][^=]*?)\s*=").unwrap();
    let mut sections: Vec<(Option<String>, Vec<String>)> = vec![(None, Vec::new())];
    for line in lines {
        if header_re.is_match(&line) {
            sections.push((Some(line), Vec::new()));
        } else {
            sections.last_mut().unwrap().1.push(line);
        }
    }
    let values: Vec<(String, String)> = match &change {
        Change::Set(v) | Change::Replace(v) => v.to_vec(),
        Change::Drop => Vec::new(),
    };
    let mut found = false;
    let mut out_sections: Vec<(Option<String>, Vec<String>)> = Vec::new();
    for (header, body) in sections {
        let matches = header.as_ref().map_or(false, |h| header_name(h) == section);
        if !matches {
            out_sections.push((header, body));
            continue;
        }
        found = true;
        match change {
            Change::Drop => continue,
            Change::Replace(_) => {
                let mut b: Vec<String> = values.iter().map(|(k, v)| format!("{k} = {v}")).collect();
                b.push(String::new());
                out_sections.push((header, b));
            }
            Change::Set(_) => {
                let mut pending = values.clone();
                let mut new_body = Vec::new();
                for line in body {
                    let key = key_re.captures(&line).map(|c| c[1].to_string());
                    if let Some(key) = key {
                        if let Some(pos) = pending.iter().position(|(k, _)| *k == key) {
                            let (k, v) = pending.remove(pos);
                            new_body.push(format!("{k} = {v}"));
                            continue;
                        }
                    }
                    new_body.push(line);
                }
                // the rest go right after the last setting, so comments that
                // introduce the next section stay with it
                let last = new_body.iter().rposition(|l| is_setting(l)).map(|i| i as i64).unwrap_or(-1);
                let at = (last + 1) as usize;
                for (i, (k, v)) in pending.iter().enumerate() {
                    new_body.insert(at + i, format!("{k} = {v}"));
                }
                if new_body.last().map_or(false, |l| is_setting(l)) {
                    new_body.push(String::new()); // blank line before the next section
                }
                out_sections.push((header, new_body));
            }
        }
    }
    if !found && !matches!(change, Change::Drop) {
        if let Some(last) = out_sections.last_mut() {
            if last.1.last().map_or(false, |l| !l.trim().is_empty()) {
                last.1.push(String::new());
            }
        }
        let mut b: Vec<String> = values.iter().map(|(k, v)| format!("{k} = {v}")).collect();
        b.push(String::new());
        out_sections.push((Some(format!("[{section}]")), b));
    }
    let mut out: Vec<String> = Vec::new();
    for (header, body) in out_sections {
        if let Some(h) = header {
            out.push(h);
        }
        out.extend(body);
    }
    while out.last().map_or(false, |l| l.trim().is_empty()) {
        out.pop();
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, out.join("\n") + "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_keeps_comments() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.ini");
        fs::write(&p, "# top\n[options]\n; theme comment\ntheme = nord\n\n; keys comment\n[keys]\nquit = q\n").unwrap();
        update(&p, "options", Change::Set(&[("theme".into(), "gruvbox".into()), ("mouse".into(), "no".into())])).unwrap();
        let text = fs::read_to_string(&p).unwrap();
        assert!(text.contains("# top\n[options]\n; theme comment\ntheme = gruvbox\nmouse = no\n\n; keys comment\n[keys]"), "{text}");
        update(&p, "keys", Change::Drop).unwrap();
        let mut w = Vec::new();
        let ini = read(&p, &mut w);
        assert!(ini.section("keys").is_none());
        assert_eq!(ini.get("options", "theme"), Some("gruvbox"));
    }

    #[test]
    fn inline_comments_and_case() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("c.ini");
        fs::write(&p, "[keys]\nG = x ; a comment\ng = y\n").unwrap();
        let mut w = Vec::new();
        let ini = read(&p, &mut w);
        assert_eq!(ini.get("keys", "G"), Some("x"));
        assert_eq!(ini.get("keys", "g"), Some("y"));
    }
}
