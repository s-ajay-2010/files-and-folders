"""Nerd Font icons for the file list, in the spirit of `eza --icons`.

Needs a Nerd Font in the terminal (eza --icons needs one too). Lookup order:
exact file or folder name, then extension, then a generic icon."""

import os

FOLDER = ""       # nf-fa-folder
FOLDER_OPEN = ""  # nf-fa-folder_open
FILE = ""         # nf-fa-file
LINK = ""         # nf-fa-link
EXEC = ""         # nf-oct-terminal

FOLDERS = {
    ".git": "", ".github": "", ".config": "", "node_modules": "",
    "Desktop": "", "Documents": "", "Downloads": "", "Music": "",
    "Pictures": "", "Videos": "", "Public": "", "Templates": "",
    ".cache": "", ".local": "", "bin": "", "src": "", "tests": "",
    "test": "", "docs": "", "dotfiles": "", ".ssh": "",
}

NAMES = {
    ".gitignore": "", ".gitattributes": "", ".gitmodules": "",
    "Dockerfile": "", "docker-compose.yml": "", "Makefile": "",
    "CMakeLists.txt": "", "LICENSE": "", "README": "", "README.md": "",
    "package.json": "", "package-lock.json": "", "Cargo.toml": "",
    "Cargo.lock": "", "pyproject.toml": "", "requirements.txt": "",
    "go.mod": "", "go.sum": "", "config.fish": "", ".bashrc": "",
    ".zshrc": "", "PKGBUILD": "",
}

_GROUPS = {
    # languages (devicons / seti)
    "": "py pyw pyi ipynb",
    "": "js mjs cjs",
    "": "ts tsx",
    "": "jsx",
    "": "rs",
    "": "go",
    "": "c h",
    "": "cpp cc cxx hpp hh",
    "": "java jar class",
    "": "kt kts",
    "": "lua",
    "": "rb",
    "": "php",
    "": "hs",
    "": "scala",
    "": "swift",
    "": "html htm",
    "": "css scss sass less",
    "": "json jsonc json5",
    "": "md markdown",
    "": "sh bash zsh fish ksh csh nu ps1",
    "": "toml ini cfg conf yaml yml env properties",
    "": "sql db sqlite sqlite3",
    "": "txt log rst tex",
    "": "xml dart",
    "": "vim",
    # documents and media (font awesome)
    "": "pdf",
    "": "doc docx odt rtf",
    "": "xls xlsx ods csv tsv",
    "": "ppt pptx odp",
    "": "png jpg jpeg jpe gif bmp webp tif tiff ico svg heic heif avif ppm pgm pnm tga jxl",
    "": "mp4 m4v mkv webm mov avi wmv flv mpg mpeg m2ts mts 3gp ogv",
    "": "mp3 flac ogg oga opus m4a aac wav wma aiff alac ape mka wv mid midi",
    "": "zip tar gz tgz bz2 tbz tbz2 xz txz zst tzst 7z rar iso cab deb rpm whl apk dmg lz lzma",
    "": "lock",
    "": "pem key pub crt cer asc gpg",
    "": "ttf otf woff woff2",
    "": "exe msi bat",
    "": "so ko",
    "": "o a obj",
}
EXTENSIONS = {ext: icon for icon, exts in _GROUPS.items() for ext in exts.split()}


def icon_for(entry):
    """The icon for an entry (anything with name, is_dir, is_link, is_exec)."""
    name = entry.name
    if entry.is_dir:
        return FOLDERS.get(name, FOLDER)
    hit = NAMES.get(name)
    if hit:
        return hit
    base, ext = os.path.splitext(name)
    hit = EXTENSIONS.get(ext[1:].lower()) if ext else None
    if hit:
        return hit
    if name.lower().endswith((".tar.gz", ".tar.xz", ".tar.zst", ".tar.bz2")):
        return EXTENSIONS["zip"]
    if getattr(entry, "is_link", False):
        return LINK
    if getattr(entry, "is_exec", False):
        return EXEC
    return FILE


def all_icons():
    """Every icon with a label (for the font check in the tests and docs)."""
    out = [("folder", FOLDER), ("file", FILE), ("link", LINK), ("exec", EXEC)]
    out += [(f"dir {k}", v) for k, v in FOLDERS.items()]
    out += [(k, v) for k, v in NAMES.items()]
    out += [(f".{exts.split()[0]}", icon) for icon, exts in _GROUPS.items()]
    return out
