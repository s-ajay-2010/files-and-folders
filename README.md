# fx

[![CI](https://github.com/s-ajay-2010/files-and-folders/actions/workflows/ci.yml/badge.svg)](https://github.com/s-ajay-2010/files-and-folders/actions/workflows/ci.yml)

**A fast terminal file explorer with real previews.** Browse folders, read code and Markdown, look at pictures and PDFs, play video, and open archives, all without leaving the terminal.

```
 Files   Help ?   Settings ,   ~/projects/site
  assets/                            │SITE
  src/                               │━━━━
  build.sh                       21B │
  notes.txt                       5B │A small static site generator.
  package.json                   34B │
  README.md                     109B │Usage
                                     │─────
                                     │
                                     │Markdown · rendered (M: raw)        1–8 of 10
 -rw-r--r--  2026-12-14 16:34  109B                         6/6  sort:name  default
```

- **Previews of everything:**
  - syntax-highlighted code; rendered Markdown, JSON and CSV
  - hex dumps of binary files
  - pictures in real pixels (kitty, sixel, inline images) or colour blocks
  - PDF pages, video thumbnails, what is inside archives, and folders as trees
  - the files next to the cursor are prepared in advance, so moving through a folder is instant
- **A picture grid** of any folder's photos and videos, and **side-by-side diffs** of two files.
- **A built-in player** for video and audio, at up to 30 fps in sixel terminals such as foot, with the first frame ready before you press Enter.
- **File management:**
  - trash, with undo
  - background copies with progress
  - bulk rename in your editor
  - compress, symlinks, Open with…
- **Finding things:** fuzzy file search, search inside files (ripgrep), bookmarks, history, zoxide.
- **Comfortable to use:**
  - two panes
  - full mouse support, including the side buttons and hover highlights
  - vim or classic (F-key) keymaps, every key rebindable
  - colour themes with a live editor
- **Fits your setup:** it picks up fish colours and key bindings, eza icons, `LS_COLORS` and caelestia schemes.

It is one Rust binary that starts in about 10 ms. Pictures, highlighting and archives are handled inside fx. FFmpeg, Poppler and a few other programs add more when they are installed.

## Contents

- [Install](#install)
- [Quick start](#quick-start)
- [Files](#files)
- [Finding things](#finding-things)
- [Previews](#previews)
- [Two panes and the mouse](#two-panes-and-the-mouse)
- [Tabs, settings and keys](#tabs-settings-and-keys)
- [Fitting in with your shell](#fitting-in-with-your-shell)
- [Configuration](#configuration)
- [All keys](#all-keys)
- [Development](#development)

## Install

**Prebuilt binary (Linux x86_64 or ARM64):** download the archive for your machine from the [latest release](https://github.com/s-ajay-2010/files-and-folders/releases/latest). The binaries are static, so they run on any Linux distribution.

```sh
arch=$(uname -m)    # x86_64 or aarch64
curl -fsSLO "https://github.com/s-ajay-2010/files-and-folders/releases/download/v0.3.0/fx-0.3.0-$arch-unknown-linux-musl.tar.gz"
tar xzf fx-0.3.0-$arch-unknown-linux-musl.tar.gz
install -Dm755 fx-0.3.0-$arch-unknown-linux-musl/fx ~/.local/bin/fx
```

Each archive has a `.sha256` file next to it for checking the download, and contains the man page (`fx.1`) and the fish function (`fx.fish`).

**From source:** building fx needs Rust 1.89 or later:

```sh
git clone https://github.com/s-ajay-2010/files-and-folders
cd files-and-folders
cargo install --path .        # puts fx in ~/.cargo/bin
```

You can also run it straight from the source folder. `bin/fx` builds the binary the first time you run it, and again whenever the source changes:

```sh
./bin/fx
ln -s "$PWD/bin/fx" ~/.local/bin/fx    # put it on your PATH
```

### Usage

```sh
fx                  # the current folder
fx ~/Downloads      # another folder
fx notes/todo.md    # a file: opens its folder with the file selected
fx --welcome        # the setup screen again
fx --dump-config    # print a commented config file
man ./docs/fx.1     # the manual
```

### Optional programs

fx works without any of these and tells you when something needs one.

| Program | Adds |
|---|---|
| FFmpeg (`ffmpeg`, `ffprobe`, `ffplay`) | video and audio previews and playback (`ffplay` for sound) |
| Poppler (`pdftotext`, `pdftoppm`, `pdfinfo`) | PDF text with layout and page pictures (a built-in parser reads simple PDFs) |
| ImageMagick (`magick`) | HEIC, AVIF, JPEG XL and other rare picture formats |
| ripgrep (`rg`) | faster search inside files |
| `7z` | 7z, rar, iso and other archive formats |
| `git` | status marks and the branch name |
| `file` | file types for the info popup and Open with… |
| `wl-copy`, `xclip` or `xsel` | copying paths to the clipboard (otherwise the terminal does it via OSC 52) |
| `zoxide` | the `Z` jump |

## Quick start

The first run shows a welcome screen with three steps:

1. **Keys:** choose a keymap. `vim` uses hjkl and single letters; `classic` uses arrows and F-keys.
2. **Theme:** choose a colour theme. It previews as you move through the list.
3. **Ready:** choose whether hidden files are shown.

Nothing is saved until you choose **Start fx**.

The keys you'll use most, in the vim keymap (classic in brackets):

| Key | Does |
|---|---|
| `j` `k` / `h` `l` (arrows) | move / out of and into folders |
| `Enter` | open: a folder, archive, picture, PDF, video, or your editor |
| `/` | filter the list as you type |
| `Ctrl-P` / `Ctrl-G` | find a file by name / search inside files |
| `Space` | mark (then act on all marked files) |
| `y` `x` `p` (`F5` `F6` `Ctrl-V`) | copy, cut, paste |
| `D` (`F8`) / `u` | move to trash / undo |
| `v` | read the file full screen (on a folder: its whole tree) |
| `I` / `=` | picture grid of the folder / compare two marked files or folders |
| `?` (`F1`) | every key, and rebind them |
| `q` (`F10`) | quit |

## Files

| Key (vim / classic) | Action |
|---|---|
| `a` / `Ctrl-N`, `A` / `F7` | new file, new folder |
| `R` / `F2` | rename. With two or more files marked, this is a **bulk rename**: the names open in `$EDITOR` one per line, and swaps like a↔b work |
| `y` `x` `p` / `F5` `F6` `Ctrl-V` | copy, cut, paste. Large pastes run in the **background** with progress in the status bar |
| `P` | paste as **symbolic links** |
| `D` / `F8` | move to the **trash**, the same one your desktop uses (`trash = no` deletes for good instead) |
| `X` | delete **permanently**, after you confirm |
| `u` | **undo**: trash, rename, bulk rename, new file, paste, move, link or compress |
| `B` | browse the **trash**: restore items to where they were, delete them for good, or empty it. Covers your home trash and the trash folders on other local drives (`.Trash-<uid>`) |
| `z` | **compress** into `.zip`, `.tar.gz`, `.tar.xz`, `.tar.zst` or `.tar` (the name you type picks the format) |
| `J` | background **jobs**. Enter cancels a running one, and half-copied files are removed |
| `Space`, `Ctrl-A`, `*` | mark one, mark all (press again to unmark all), invert the marks |
| `Y` | **copy the full path** to the clipboard. With several files marked, the paths are shell-quoted on one line |
| `e` / `F4` | open in `$EDITOR` |
| `o` / `F3` | open with the default application |
| `O` | **Open with…**: the apps installed for this file type with the default first, then all applications, or a command (`{}` stands for the file). A command runs either *in this terminal* (fx waits, for programs like `less`) or *in the background* (fx stays usable, for window programs like `gimp`); the last one is offered again |
| `!` / `Ctrl-O` | a shell in this folder |
| `i` | **details**: type, size, dates, permissions, owner, link target, git state, and media / PDF / archive information |
| `=` | **compare two files** side by side, or **two folders** (what differs): two marked, or the selected one in each pane, or one marked and the one under the cursor |

**Sorting:** `S`, or a click on `sort:` in the status bar, opens a menu:
- name, A → Z or Z → A
- date modified, newest or oldest first
- size, largest or smallest first
- type, by extension

Folders stay on top. The last item in the menu saves the current order as the default. `s` cycles through the sort orders and `r` reverses the order.

**Folder sizes:** `U` adds up every folder here in the background. Sorting by size does this automatically. Totals are saved in `~/.cache/fx/dirsizes.json`, so the next time you open a folder its sizes appear at once, marked `≈`. They may be out of date if something changed deeper inside, so `U` measures again.

**Comparing files:** `=` opens a side-by-side diff. Removed lines are on the left (`-`), added lines on the right (`+`), and changed lines sit side by side with the part that differs highlighted. `n` / `N` jump between changes, `←` `→` scroll sideways, and `q` goes back. Identical or binary files are reported in the status bar instead.

On **two folders**, `=` compares their contents recursively and lists what's only on the left, only on the right, or different (by size, then content). A folder that exists on one side counts as one entry. Enter on a changed file opens its diff, and `s` also shows the files that are the same. `.git` folders are skipped, and files over 256 MB are compared by size only.

**Folder trees:** a selected folder previews as a tree, two levels deep by default (Settings → *Folder preview depth*, or `tree_depth = 1` to `4`; 1 is a plain list). `v` on a folder opens its whole tree full screen (up to 8 levels), with the reader's scrolling and search. Folders come first, `.git` and links to folders aren't entered, and hidden files follow `.`.

**Git:** in a repository, each name gets a one-letter status mark and the status bar shows the branch. The marks are `M` modified, `A` added, `R` renamed, `D` deleted, `?` untracked, `!` ignored and `U` conflict. A folder shows the most important mark of anything inside it.

## Finding things

| Key (vim / classic) | Action |
|---|---|
| `Ctrl-P` | **find by name**, fuzzy: `hlp` finds `helpers.py`. Enter jumps to the file |
| `Ctrl-G` | **search inside files** (uses ripgrep if installed). Enter jumps to the file and shows the matching line |
| `Tab` (in the finder) | switch between names and contents |
| `/` | filter the current folder |
| `m` / `Ctrl-D` | **bookmark** this folder under a letter |
| `'` / `Ctrl-B` | go to a bookmark letter, or `1`–`9` for a recent folder |
| `H` `L` / `Ctrl-U` `Ctrl-Y` | **back** / **forward** through visited folders |
| `Z` | jump with **zoxide**, like `cd words` |

The finder skips `.git`, `node_modules`, `__pycache__`, virtualenvs and build folders. It also skips hidden files unless they are shown. It indexes up to 200,000 entries.

## Previews

The right side shows the selected item. Previews are built in the background, so scrolling through a folder never waits.

### Text and code

- **Code** is highlighted with Sublime Text grammars (via syntect) in your theme's colours. The visible lines appear first and the rest of the file follows. Very long lines, such as minified files, are shown uncoloured.
- **Markdown** is rendered:
  - headings, lists and checkboxes, quotes
  - code blocks highlighted in their language
  - tables
  - links
- **JSON** is pretty-printed and **CSV/TSV** is shown as a table. `M` switches between rendered and raw.
- **Binary files** show a hex dump.
- `]` `[` scroll the preview a line and `}` `{` a page. The mouse wheel works too.

**Full-screen reader** (`v`, or Enter on Markdown, JSON or CSV):

| Key | In the reader |
|---|---|
| `j` `k`, `Space` `b`, `d` `u`, `g` `G` | line, page, half page, top / bottom |
| `w` | wrap long lines on or off |
| `←` `→` | scroll sideways |
| `r` | rendered / raw |
| `/` `n` `N` | search (case-sensitive only if you type a capital), next, previous |
| `e` | edit (the reader reloads afterwards) |
| `q` | back |

### Pictures

Built-in formats are PNG, JPEG, GIF, WebP, TIFF, BMP, ICO, PNM and TGA. EXIF rotation is applied. ImageMagick adds HEIC, AVIF, JPEG XL and other rare formats.

Enter shows a picture full screen, and `←` `→` step through the pictures in the folder.

**Picture grid:** `I` shows every picture and video in the folder as a grid of thumbnails, made by a few background threads with the visible ones first. Videos show a frame from about 10% in, marked ▶, and Enter plays them. Arrow keys or `hjkl` move, Enter opens the full-screen viewer, and `q` goes back to the list with that picture selected. The mouse works too: click to select, double-click to open, wheel to scroll.

fx asks the terminal what it can draw and picks the best way:

| Renderer | Terminals | Looks |
|---|---|---|
| kitty graphics | kitty, Ghostty, WezTerm, Konsole | real pixels |
| sixel | foot, xterm (`-ti vt340`), WezTerm, Konsole, mlterm | real pixels, 255 colours per picture |
| inline images | iTerm2, WezTerm, VS Code (with `terminal.integrated.enableImages`) | real pixels |
| true-colour blocks | most other modern terminals | 2×2 pixels per character cell |
| 256-colour blocks | anything else | 1×2 pixels per character cell |

Inside tmux or screen, only the colour-block renderers are used. To see what fx detected or to choose a renderer yourself, use Settings → *Picture renderer* (`image_renderer`).

### PDFs

The preview shows the page count, title, author and page 1. Enter opens the page viewer:

| Key | In the PDF viewer |
|---|---|
| `←` `→`, `Space` | previous / next page |
| `g` `G` | first / last page |
| `t` | switch between the page picture and its text |

`pdf_preview = auto` shows page pictures on pixel terminals and text elsewhere. You can also set it to `page` or `text`.

### Video and audio

Videos show a frame from about 10% in, along with resolution, length, codec and frame rate. Audio files show their tags and cover art. Enter plays inside fx:

| Key | While playing |
|---|---|
| `Space` | pause / resume |
| `←` `→` | 5 seconds back / forward |
| `↓` `↑` | 30 seconds back / forward |
| `m`, `-` `+` | mute, volume |
| `q` | back |

When you rest on a video for a moment, fx starts decoding it in the background (paused after a few frames), so Enter shows the first frame at once, even for 4K. Moving to another file stops it.

`ffmpeg` decodes frames sized to your terminal and `ffplay` plays the sound. Both follow one clock, and late frames are dropped so the picture keeps up with the sound.

| Terminal | Frames |
|---|---|
| sixel terminals (foot…) | real pixels, up to 960×540 at 30 fps |
| kitty | real pixels, up to 800×450 at 24 fps, through shared memory when local |
| other terminals | colour blocks at up to 30 fps |

`o` opens the file in your desktop player instead.

### Archives

Enter browses an archive like a folder. Archives inside archives open too.

| Kind | Extensions | Needs |
|---|---|---|
| zip family | `.zip .jar .apk .whl .epub .cbz .docx .xlsx .odt …` | nothing |
| tar family | `.tar .tar.gz .tgz .tar.bz2 .tar.xz .tar.zst` | nothing |
| single compressed file | `.gz .bz2 .xz .lzma .zst` | nothing |
| 7-Zip | `.7z .rar .iso .cab .deb .rpm .dmg …` | `7z` |

Archives are read-only. To take files out, copy them (`y`), go to a real folder and paste (`p`). Member names that would write outside that folder (`..`, a leading `/`) are cleaned up.

## Two panes and the mouse

`W` (`Ctrl-X`) shows two folders side by side and `w` (`Ctrl-W`) switches between them. Paste always goes into the active pane, so to copy across you copy, switch panes, then paste.

The mouse:
- Click selects, double-click opens, and the wheel scrolls.
- The tabs, `sort:`, Settings and Help rows, popup menus and finder results can all be clicked.
- The **back and forward side buttons** go out to the parent folder and back in again, and close viewers and popups.
- Anything clickable gets a hover highlight with a short animated accent bar.
- `mouse = no` gives the mouse back to the terminal so you can select text.

## Tabs, settings and keys

The top bar has three tabs: **Files**, **Help** (`?` / `F1`) and **Settings** (`,` / `F11`). Tab and Shift-Tab cycle through them.

- **Settings** holds every option, saved as soon as you change it. It also has a **colour editor**: every part of the screen with a live sample, a palette picker, and saving as a new theme.
- **Help** lists every action. Enter on one records a new key, `a` adds another key, `d` removes one, and `s` saves your keymap. If a key is already used, fx asks before moving it. It also won't let you leave Quit or Help without a key.

## Fitting in with your shell

| From | fx |
|---|---|
| fish colours (`fish_color_*`) | a **fish** theme in the same colours |
| fish vi key bindings | the vim keymap is preselected on first run |
| `eza --icons` / `lsd` in your fish config | Nerd Font icons (`icons = auto`, or `yes` / `no`) |
| `LS_COLORS` | file names coloured like `ls` (`ls_colors = no` to use the theme) |
| caelestia | a **caelestia** theme that follows wallpaper scheme changes live, inside tmux too (`caelestia_live`) |
| zoxide | `Z` jumps, and folders you open are added to zoxide (`zoxide = no` turns that off) |

**cd on quit (fish):** with this function, quitting fx leaves your shell in the last folder you were in:

```sh
cp extras/fx.fish ~/.config/fish/functions/
```

Other shells can do the same with `fx --choosedir FILE`. fx writes the last folder to FILE, and your shell `cd`s there.

## Configuration

```
~/.config/fx/config.ini        options, your themes, extra [keys]
~/.config/fx/keymaps/*.ini     saved keymaps (load with l in Help)
~/.local/state/fx/state.json   bookmarks and recent folders
```

You can use another config file with `--config FILE`. `fx --dump-config` prints a commented config to start from.

| Option | Default | Meaning |
|---|---|---|
| `theme` | `default` | colour theme: `default`, `gruvbox`, `nord`, `dracula`, `solarized`, `mono`, `fish`, `caelestia`, or your own |
| `keymap` | `vim` | `vim`, `classic`, or a saved keymap |
| `show_hidden` | `no` | show dotfiles |
| `sort`, `sort_reverse` | `name`, `no` | starting order: `name`, `size`, `modified` or `type` |
| `image_previews` | `yes` | pictures in the preview pane |
| `image_renderer` | `auto` | `kitty`, `iterm`, `sixel`, `truecolor` or `256` |
| `pdf_preview` | `auto` | `page` or `text` |
| `tree_depth` | `2` | how many levels a folder preview shows (1 = a plain list) |
| `highlight` | `yes` | colour code, render Markdown and JSON |
| `render_previews` | `yes` | start Markdown / JSON / CSV rendered (`M` toggles) |
| `trash` | `yes` | delete moves to the trash |
| `mouse` | `yes` | use the mouse |
| `hover_selects` | `no` | resting the mouse on a row selects it |
| `git_status` | `yes` | git marks and branch |
| `icons` | `auto` | Nerd Font icons |
| `ls_colors` | `yes` | colour names from `LS_COLORS` |
| `zoxide` | `yes` | tell zoxide about folders you visit |
| `caelestia_live` | `yes` | follow caelestia scheme changes |
| `welcome` | `no` | show the welcome screen every time |

**Your own theme:** start from one of the themes and change some roles:

```ini
[theme:ocean]
inherit = nord
dir     = bold 39 on 17
cursor  = underline
```

A style is `[bold|dim|underline|reverse|italic] [FG] [on BG]`. A colour is `default`, a name (`red`, `bright-blue`…) or a number from 0 to 255. The roles are:
- screen parts: `header` `tab` `tab_active` `status` `text` `dir` `exec` `link` `broken` `marked` `cursor` `dim` `border` `message` `error`
- code: `syn_keyword` `syn_string` `syn_comment` `syn_number` `syn_func` `syn_type`
- git: `git_modified` `git_new` `git_ignored`
- mouse: `hover` `hover_accent`

**Extra keys:** add `action = key, key` lines under `[keys]`, or `action = none` to unbind. Key names are single characters, `ctrl-x`, `f1`–`f12`, `enter`, `esc`, `tab`, `space`, `comma` and so on. A mistake in a config file shows a warning and fx carries on.

## All keys

Every action and its default keys. Change them in the Help tab.

**Navigation**

| Action | vim | classic |
|---|---|---|
| Move down | `j` `↓` | `↓` |
| Move up | `k` `↑` | `↑` |
| Go to top | `g` `Home` | `Home` |
| Go to bottom | `G` `End` | `End` |
| Page down | `PgDn` `Ctrl-F` `Ctrl-D` | `PgDn` |
| Page up | `PgUp` `Ctrl-B` `Ctrl-U` | `PgUp` |
| Open directory or file | `l` `Enter` `→` | `Enter` `→` |
| Go to parent directory | `h` `←` `Backspace` | `Backspace` `←` |
| Go to home directory | `~` | `~` |
| Back to the previous folder | `H` | `Ctrl-U` |
| Forward again | `L` | `Ctrl-Y` |
| Find files by name (fuzzy) | `Ctrl-P` | `Ctrl-P` |
| Search inside files | `Ctrl-G` | `Ctrl-G` |
| Bookmark this folder | `m` | `Ctrl-D` |
| Bookmarks and recent folders | `'` | `Ctrl-B` |
| Jump with zoxide (folders you use most) | `Z` | `Z` |

**View**

| Action | vim | classic |
|---|---|---|
| Filter entries | `/` | `/` `Ctrl-F` |
| Clear filter and marks | `c` | `Ctrl-L` |
| Show / hide hidden files | `.` | `.` |
| Read the file full screen, or a folder as a tree (scroll, search) | `v` | `v` |
| Markdown / JSON / CSV: rendered or raw | `M` | `M` |
| Scroll the preview down | — | — |
| Scroll the preview up | `[` `Ctrl-Y` | `[` |
| Scroll the preview a page down | `}` | `}` |
| Scroll the preview a page up | `{` | `{` |
| Sort by… (name, date, size, type) | `S` | `S` |
| Cycle sort: name / size / modified / type | `s` | `F9` |
| Reverse sort order | `r` | `Ctrl-R` |
| Next colour theme | `t` | `Ctrl-T` |
| Choose a colour theme | `T` | `F12` |
| Details about the selected item | `i` | `i` |
| Compare two files side by side, or two folders (two marked, or one in each pane) | `=` | `=` |
| The pictures and videos in this folder as a grid of thumbnails | `I` | `I` |
| Calculate folder sizes | `U` | `U` |
| Switch pane (opens a second pane) | `w` | `Ctrl-W` |
| One pane / two panes | `W` | `Ctrl-X` |

**Files**

| Action | vim | classic |
|---|---|---|
| Mark / unmark entry | `Space` | `Ins` `Space` |
| Mark everything here (again: unmark all) | `Ctrl-A` | `Ctrl-A` |
| Invert the marks | `*` | `*` |
| New file | `a` | `Ctrl-N` |
| New directory | `A` | `F7` |
| Rename | `R` | `F2` |
| Copy (marked or current) | `y` | `F5` |
| Cut (marked or current) | `x` | `F6` |
| Paste into current directory | `p` | `Ctrl-V` |
| Paste as symbolic links | `P` | `P` |
| Copy the full path to the clipboard | `Y` | `Y` |
| Move to trash | `D` | `F8` `Del` |
| Delete permanently (asks to confirm) | `X` | `X` |
| Undo last change | `u` | `u` |
| Compress into an archive | `z` | `z` |
| Background jobs (progress, cancel) | `J` | `J` |
| Trash: restore or delete items | `B` | `B` |

**Programs**

| Action | vim | classic |
|---|---|---|
| Open in $EDITOR | `e` | `F4` |
| Open with system default app | `o` | `F3` |
| Open with… (choose an application) | `O` | `O` |
| Run a shell in this directory | `!` | `Ctrl-O` |

**fx**

| Action | vim | classic |
|---|---|---|
| Next tab | `Tab` | `Tab` |
| Previous tab | `Shift-Tab` | `Shift-Tab` |
| Help and keybindings tab | `?` | `F1` `?` |
| Settings tab (options and colours) | `,` | `F11` `Ctrl-K` |
| Quit | `Esc` `q` `Q` | `Esc` `F10` `q` |

## Development

```sh
cargo build --release      # target/release/fx
cargo test --release       # unit tests and terminal UI tests
```

- **Unit tests** sit next to the code they test.
- **`tests/tui_*.rs`** run the real program in a pseudo-terminal and read the screen with a terminal emulator ([vt100](https://crates.io/crates/vt100)). They check key presses, mouse clicks, colours and the bytes of pictures and video frames. They use private config, state and trash folders and never touch yours. Tests that need ffmpeg, git or zoxide are skipped quietly when those programs are missing.
- **`tests/tui_robustness.rs`** feeds fx broken, hostile and unreadable files: corrupt pictures and archives, a FIFO, symlink loops, escape codes in file names, and more.
- **`tests/perf_previews.rs`** times previews from launch:

  ```sh
  cargo test --release --test perf_previews -- --ignored --nocapture
  ```

**Releases:** pushing a tag like `v0.3.0` runs `.github/workflows/release.yml`. It builds static binaries for x86_64 and ARM64 (musl) and creates the GitHub release, taking its notes from `CHANGELOG.md`.

**CI** (`.github/workflows/ci.yml`) runs on every push and pull request, and weekly:
- the full test suite with FFmpeg and ripgrep installed
- a check that the man page is current
- clippy, with any warning failing the build
- a build with Rust 1.89, the oldest supported version
- `cargo audit` against the RustSec advisory database

**Adding an action:**
1. Add it to `ACTIONS` and to both presets in `src/keys.rs`.
2. Handle it in `files_action` in `src/files.rs`.
3. Regenerate the man page with `cargo run --release -- --man > docs/fx.1`. A test checks that it is current.

### Code layout

| Module | Role |
|---|---|
| `main.rs`, `app.rs` | arguments, terminal setup, the main loop, tabs |
| `files.rs`, `pane.rs` | the Files tab: panes, previews, every file action |
| `preview.rs`, `highlight.rs`, `markdown.rs`, `textview.rs` | text previews, syntax highlighting, Markdown, the reader |
| `images.rs`, `graphics.rs` | picture decoding, the background loader, kitty / sixel / inline / block renderers |
| `pdf.rs`, `pdfview.rs` | PDF info, text, pages, and the viewer |
| `media.rs`, `player.rs` | ffprobe, thumbnails, frame decoding, sound, and the player |
| `archives.rs` | reading zip / tar / compressed / 7z, extracting, creating |
| `fs.rs`, `trash.rs`, `jobs.rs`, `bulkrename.rs` | listing and sorting, the freedesktop trash, background jobs, bulk rename |
| `diffview.rs` | the side-by-side diff of two files, and comparing two folders |
| `gallery.rs` | the picture and video grid and its thumbnail workers |
| `finder.rs`, `search.rs`, `bookmarks.rs` | fuzzy find, search inside files, bookmarks and history |
| `openwith.rs` | `.desktop` applications for Open with… |
| `gitstatus.rs`, `dirsize.rs`, `info.rs` | git marks, folder sizes, the details popup |
| `ui.rs`, `screen.rs`, `term.rs`, `termcaps.rs`, `hover.rs` | drawing, popups, the cell buffer, raw input and mouse, terminal detection, hover |
| `keys.rs`, `keyeditor.rs`, `settings.rs`, `coloredit.rs`, `welcome.rs` | keymaps, the Help tab, Settings, the colour editor, first run |
| `config.rs`, `ini.rs`, `themes.rs`, `colors.rs` | config files (comments kept), themes, colour matching |
| `fishenv.rs`, `caelestia.rs`, `icons.rs` | shell integration and icons |
| `manpage.rs`, `util.rs` | the man page generator and small helpers |

## License

MIT: see [LICENSE](LICENSE).
