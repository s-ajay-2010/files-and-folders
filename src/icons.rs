//! Nerd Font icons for the file list, in the spirit of `eza --icons`.
//!
//! Needs a Nerd Font in the terminal. Lookup order: exact file or folder
//! name, then extension, then a generic icon. (Generated from the original
//! tables; the glyphs are private-use characters.)

use crate::fs::Entry;

pub const FOLDER: &str = "\u{f07b}";
pub const FILE: &str = "\u{f15b}";
pub const LINK: &str = "\u{f0c1}";
pub const EXEC: &str = "\u{f489}";

pub const FOLDERS: &[(&str, &str)] = &[
    (".git", "\u{e5fb}"),
    (".github", "\u{e5fd}"),
    (".config", "\u{e5fc}"),
    ("node_modules", "\u{e5fa}"),
    ("Desktop", "\u{f108}"),
    ("Documents", "\u{f02d}"),
    ("Downloads", "\u{f019}"),
    ("Music", "\u{f001}"),
    ("Pictures", "\u{f03e}"),
    ("Videos", "\u{f03d}"),
    ("Public", "\u{f0ac}"),
    ("Templates", "\u{f15b}"),
    (".cache", "\u{f1c0}"),
    (".local", "\u{f015}"),
    ("bin", "\u{f489}"),
    ("src", "\u{f121}"),
    ("tests", "\u{f0c3}"),
    ("test", "\u{f0c3}"),
    ("docs", "\u{f02d}"),
    ("dotfiles", "\u{e5fc}"),
    (".ssh", "\u{f084}"),
];

pub const NAMES: &[(&str, &str)] = &[
    (".gitignore", "\u{f1d3}"),
    (".gitattributes", "\u{f1d3}"),
    (".gitmodules", "\u{f1d3}"),
    ("Dockerfile", "\u{f308}"),
    ("docker-compose.yml", "\u{f308}"),
    ("Makefile", "\u{f489}"),
    ("CMakeLists.txt", "\u{f489}"),
    ("LICENSE", "\u{f02d}"),
    ("README", "\u{f02d}"),
    ("README.md", "\u{f48a}"),
    ("package.json", "\u{e71e}"),
    ("package-lock.json", "\u{e71e}"),
    ("Cargo.toml", "\u{e7a8}"),
    ("Cargo.lock", "\u{e7a8}"),
    ("pyproject.toml", "\u{e606}"),
    ("requirements.txt", "\u{e606}"),
    ("go.mod", "\u{e627}"),
    ("go.sum", "\u{e627}"),
    ("config.fish", "\u{f489}"),
    (".bashrc", "\u{f489}"),
    (".zshrc", "\u{f489}"),
    ("PKGBUILD", "\u{f303}"),
];

/// (icon, extensions)
pub const GROUPS: &[(&str, &str)] = &[
    ("\u{e606}", "py pyw pyi ipynb"),
    ("\u{e74e}", "js mjs cjs"),
    ("\u{e628}", "ts tsx"),
    ("\u{e7ba}", "jsx"),
    ("\u{e7a8}", "rs"),
    ("\u{e627}", "go"),
    ("\u{e61e}", "c h"),
    ("\u{e61d}", "cpp cc cxx hpp hh"),
    ("\u{e738}", "java jar class"),
    ("\u{e634}", "kt kts"),
    ("\u{e620}", "lua"),
    ("\u{e21e}", "rb"),
    ("\u{e73d}", "php"),
    ("\u{e61f}", "hs"),
    ("\u{e737}", "scala"),
    ("\u{e755}", "swift"),
    ("\u{e60e}", "html htm"),
    ("\u{e749}", "css scss sass less"),
    ("\u{e60b}", "json jsonc json5"),
    ("\u{f48a}", "md markdown"),
    ("\u{f489}", "sh bash zsh fish ksh csh nu ps1"),
    ("\u{e615}", "toml ini cfg conf yaml yml env properties"),
    ("\u{f1c0}", "sql db sqlite sqlite3"),
    ("\u{f15c}", "txt log rst tex"),
    ("\u{f121}", "xml dart"),
    ("\u{e62b}", "vim"),
    ("\u{f1c1}", "pdf"),
    ("\u{f1c2}", "doc docx odt rtf"),
    ("\u{f1c3}", "xls xlsx ods csv tsv"),
    ("\u{f1c4}", "ppt pptx odp"),
    ("\u{f1c5}", "png jpg jpeg jpe gif bmp webp tif tiff ico svg heic heif avif ppm pgm pnm tga jxl"),
    ("\u{f1c8}", "mp4 m4v mkv webm mov avi wmv flv mpg mpeg m2ts mts 3gp ogv"),
    ("\u{f1c7}", "mp3 flac ogg oga opus m4a aac wav wma aiff alac ape mka wv mid midi"),
    ("\u{f1c6}", "zip tar gz tgz bz2 tbz tbz2 xz txz zst tzst 7z rar iso cab deb rpm whl apk dmg lz lzma"),
    ("\u{f023}", "lock"),
    ("\u{f084}", "pem key pub crt cer asc gpg"),
    ("\u{f031}", "ttf otf woff woff2"),
    ("\u{f17a}", "exe msi bat"),
    ("\u{f17c}", "so ko"),
    ("\u{f1b2}", "o a obj"),
];

pub fn extension_icon(ext: &str) -> Option<&'static str> {
    GROUPS.iter().find(|(_, exts)| exts.split(' ').any(|e| e == ext)).map(|(icon, _)| *icon)
}

/// The icon for an entry.
pub fn icon_for(e: &Entry) -> &'static str {
    if e.is_dir {
        return FOLDERS.iter().find(|(n, _)| *n == e.name).map(|(_, i)| *i).unwrap_or(FOLDER);
    }
    if let Some((_, i)) = NAMES.iter().find(|(n, _)| *n == e.name) {
        return i;
    }
    let (_, ext) = crate::fs::split_ext(&e.name);
    if !ext.is_empty() {
        if let Some(i) = extension_icon(&ext[1..].to_lowercase()) {
            return i;
        }
    }
    if [".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2"].iter().any(|s| e.lower.ends_with(s)) {
        return extension_icon("zip").unwrap_or(FILE);
    }
    if e.is_link {
        return LINK;
    }
    if e.is_exec() {
        return EXEC;
    }
    FILE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_one_char() {
        let all = [FOLDER, FILE, LINK, EXEC].into_iter()
            .chain(FOLDERS.iter().map(|(_, i)| *i))
            .chain(NAMES.iter().map(|(_, i)| *i))
            .chain(GROUPS.iter().map(|(i, _)| *i));
        for i in all {
            assert_eq!(i.chars().count(), 1, "{i}");
        }
        assert_ne!(extension_icon("ts"), extension_icon("mp4"));
    }
}
