//! Rename many files at once by editing their names in a text editor.
//!
//! plan() checks the edited list and returns what to rename; apply() renames
//! in two steps (each file to a temporary name, then to its new name) so
//! swaps and rotations such as a->b, b->a work.

use std::fs;
use std::path::Path;

use crate::fs::{check_name, exists};

/// Names from the edited text: one per line, trailing blank lines ignored.
pub fn parse(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    while lines.last().map_or(false, |l| l.trim().is_empty()) {
        lines.pop();
    }
    lines
}

/// [(old, new)] for names that changed.
pub fn plan(directory: &str, old: &[String], new: &[String]) -> Result<Vec<(String, String)>, String> {
    if new.len() != old.len() {
        return Err(format!(
            "expected {} names, got {}; keep one line per file and don't add or remove lines",
            old.len(),
            new.len()
        ));
    }
    for name in new {
        if let Some(err) = check_name(name) {
            return Err(format!("{err}: '{name}'"));
        }
    }
    for (i, n) in new.iter().enumerate() {
        if new[..i].contains(n) {
            return Err(format!("two files would both be called {n}"));
        }
    }
    let pairs: Vec<(String, String)> =
        old.iter().zip(new).filter(|(o, n)| o != n).map(|(o, n)| (o.clone(), n.clone())).collect();
    for (_, n) in &pairs {
        if !old.contains(n) && exists(&Path::new(directory).join(n)) {
            return Err(format!("{n} already exists"));
        }
    }
    Ok(pairs)
}

/// Rename every (old, new) pair. On failure, put back what was done.
pub fn apply(directory: &str, pairs: &[(String, String)]) -> Result<(), String> {
    let d = Path::new(directory);
    let token = format!("{:08x}", std::process::id() ^ (crate::util::now() * 1e6) as u32);
    let mut temps: Vec<(String, String)> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for (i, (old, _)) in pairs.iter().enumerate() {
            let tmp = format!(".fx-rename-{token}-{i}");
            fs::rename(d.join(old), d.join(&tmp))?;
            temps.push((old.clone(), tmp));
        }
        for ((_, new), (_, tmp)) in pairs.iter().zip(&temps) {
            fs::rename(d.join(tmp), d.join(new))?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        // undo whatever happened: finished renames, then remaining temporary names
        for (old, tmp) in &temps {
            let mut candidates = vec![tmp.clone()];
            candidates.extend(pairs.iter().filter(|(o, _)| o == old).map(|(_, n)| n.clone()));
            for c in candidates {
                if exists(&d.join(&c)) && !exists(&d.join(old)) {
                    let _ = fs::rename(d.join(&c), d.join(old));
                }
            }
        }
        return Err(crate::util::strerror(&e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_and_checks() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        fs::write(dir.path().join("a"), "A").unwrap();
        fs::write(dir.path().join("b"), "B").unwrap();
        fs::write(dir.path().join("c"), "C").unwrap();
        let old = vec!["a".to_string(), "b".to_string()];
        let pairs = plan(d, &old, &parse("b\na\n\n")).unwrap();
        apply(d, &pairs).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("a")).unwrap(), "B");
        assert!(plan(d, &old, &parse("x\n")).is_err());
        assert!(plan(d, &old, &parse("x\nx\n")).is_err());
        assert!(plan(d, &old, &parse("c\nb\n")).is_err());
        assert!(plan(d, &old, &parse("a/b\nb\n")).is_err());
    }
}
