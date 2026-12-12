# fx — terminal file explorer

A terminal file explorer. It has:

- previews of text (syntax-highlighted), Markdown, JSON, binary files (as a hex dump), pictures, PDFs and video
- a built-in video and audio player
- browsing inside archives
- fuzzy file search and search inside files
- bookmarks, and one or two panes, with mouse support
- trash with undo, bulk rename and background copies
- git status marks and folder sizes
- keybindings you can change, and colour themes

It needs only Python 3.10 or later and its standard library (`curses`). So far it has been tested only on Python 3.14. Optional programs add more formats: see [Optional programs](#optional-programs).

## Install

```sh
pipx install .                 # or: pip install --user .
pipx install '.[all]'          # also install Pillow and Pygments
fx [DIR]
man fx                         # the manual page (docs/fx.1)
```

Or run it from the source folder without installing:

```sh
./bin/fx [DIR]
ln -s "$PWD/bin/fx" ~/.local/bin/fx   # put it on your PATH
```

### Optional programs

| Program | Adds |
|---|---|
| Pillow or ImageMagick | more picture formats (only PNG/BMP/PPM work without either) |
| Pygments | syntax highlighting for hundreds of languages (a built-in highlighter covers Python, JS/TS, shell, C/C++, Go, Rust and Java) |
| Poppler (`pdftotext`, `pdftoppm`) | better PDF text and page pictures |
| FFmpeg (`ffmpeg`, `ffprobe`, `ffplay`) | video and audio previews and playback |
| NumPy | real-pixel video in sixel terminals such as foot (without it, video there is drawn with coloured character cells) |
| ripgrep (`rg`) | faster search inside files |
| `7z` | 7z, rar and iso archives |
| `git` | status marks and the branch name |
| `file` | file types in the info popup |

## First run

The first time you start fx, a welcome screen walks you through three steps:

1. **Keys**: pick a keymap. Each one shows its main shortcuts as you move through the list.
   - `vim`: hjkl to move, single letters for commands
   - `classic`: arrow keys and F-keys (F5 copy, F6 cut, F8 trash, F10 quit)
   - any keymaps you've saved yourself
2. **Theme**: pick a colour theme. The screen changes as you move through the list.
3. **Ready**: choose whether to show hidden files and whether to show the welcome screen every time fx starts. You can also customise keys here, then start fx.

Nothing is saved until you choose **Start fx**. Esc on the first step leaves without saving. Run `fx --welcome` to see this screen again.

## Working with files

| Key (vim / classic) | Action |
|---|---|
| `D` / `F8` | move to the **trash** (the same trash your desktop uses; `trash = no` deletes for good instead) |
| `X` | delete **permanently**, after you confirm |
| `u` | **undo** the last trash, rename, bulk rename, new file, paste, move or compress |
| `R` | rename; with two or more marked files, a **bulk rename**: their names open in `$EDITOR`, one per line, and fx renames them when you save (swaps like a↔b work) |
| `y` `x` `p` / `F5` `F6` `Ctrl-V` | copy, cut, paste: paste runs in the **background** with progress in the status bar |
| `z` | **compress** the selection into `.zip`, `.tar.gz`, `.tar.xz`, `.tar.zst` or `.tar` (the format comes from the name you type) |
| `J` | list background jobs; Enter on a running one cancels it, and fx removes any half-copied file |

Bulk rename refuses a list with a different number of lines, duplicate names, or names that already exist, and changes nothing in that case.

### Sorting

`S` (or a click on `sort:` in the status bar) opens the **sort menu**: name (A → Z or Z → A), date modified (newest or oldest first), size (largest or smallest first) or type (by extension). Folders stay above files. The last item, **Make the current order the default**, saves it as `sort` / `sort_reverse` in the config, so every folder opens that way; **Settings → Default sort** does the same. `s` (`F9` in classic) cycles name → size → modified → type, and `r` (`Ctrl-R`) reverses the order.

## Finding things

| Key (vim / classic) | Action |
|---|---|
| `Ctrl-P` | **find files by name**: type a few letters of a name (fuzzy, e.g. `hlp` finds `helpers.py`); Enter jumps to the file |
| `Ctrl-G` | **search inside files** (uses ripgrep when installed); Enter jumps to the file and shows the matching line |
| Tab (in the finder) | switch between names and contents |
| `m` / `Ctrl-D` | **bookmark** this folder under a letter (Backspace removes the bookmark) |
| `'` / `Ctrl-B` | **go to**: press a bookmark letter, `1`–`9` for a recent folder, or Enter for the full list |
| `H` / `L` (classic `Ctrl-U` / `Ctrl-Y`) | **back** / **forward** through the folders you've visited |

The finder skips `.git`, `node_modules`, `__pycache__`, virtualenvs and build folders, and hidden files unless they're shown. It indexes up to 200,000 entries. Bookmarks and recent folders are kept in `~/.local/state/fx/state.json`.

## Fitting in with your shell

fx picks up your shell setup where it can:

| From | What fx does with it |
|---|---|
| fish `fish_color_*`, `fish_pager_color_*` (universal variables, e.g. from `fish_config theme save`) | a **fish** theme with those colours: command colour for executables and code, quote colour for strings, the pager's selection colour for the cursor, and so on |
| fish vi key bindings (`fish_key_bindings`, or `fish_vi_key_bindings` / `fish_hybrid_key_bindings` in `config.fish`) | the vim keymap is preselected on first run |
| `eza --icons` / `exa --icons` / `lsd` in your fish config | **Nerd Font icons** in the file list (`icons = auto`); force with `icons = yes` / `no` |
| caelestia (`~/.local/state/caelestia/scheme.json`) | a **caelestia** theme: Material primary, secondary and tertiary from the terminal palette (slots 16–18), so fx changes with your wallpaper scheme; file kinds use the same ANSI colours as eza. Preselected on first run |
| caelestia scheme changes while fx is open | fx notices within a second (by watching caelestia's state files), re-sends the new colours to its terminal (inside tmux too, via passthrough), redraws everything, and says which scheme was applied. Turn off with `caelestia_live = no` |
| zoxide | `Z` jumps like `cd words` (end the words with a space to pick from all matches), and folders you open in fx are added to zoxide (`zoxide = no` turns that off) |
| `LS_COLORS` | file names coloured by type and extension, like `ls` (`ls_colors = no` to use the theme instead) |

The `default` theme also follows any terminal palette, because it only uses the 16 standard colours.

## Two panes and the mouse

`W` (classic `Ctrl-X`) shows two folders side by side, and `w` (`Ctrl-W`) switches between them. To copy across, copy (`y`) in one pane, switch, and paste (`p`). Paste always goes into the active pane.

Mouse:
- click selects (and focuses that pane), double-click opens, and the wheel scrolls
- the Files / Help / Settings tabs are clickable
- rows in Help and Settings act on a double-click, or on a click on the selected row
- popup lists pick on click and close when you click outside them

**Back and forward buttons** (the side buttons on many mice):
- **Back** goes out to the parent folder (or out of an archive), with the folder you came from selected. In Help or Settings it returns to Files; in the reader, the picture/PDF viewers and the player it closes them; in popups it cancels.
- **Forward** goes into the folder or archive under the pointer, or the selected one when the pointer isn't on one, so back then forward takes you back where you were.

fx reads mouse reports itself (SGR format) rather than through ncurses, which only knows buttons 1–5 and would mistake these two buttons for a left click.

**Hover:** moving the mouse over anything you can click highlights it, and an accent bar grows in at its left edge over about 0.1 s. That covers the file list, the tabs in the top bar, `sort:` in the status bar, the rows in Settings and Help, popup menus (sort, themes, renderer…), the finder's results and the welcome screen. The finder's results can now be clicked too (double-click to open). When the mouse moves on, the bar shrinks back out. The colours come from the theme's `hover` and `hover_accent` roles, which you can change in the Settings colour editor. Hovering doesn't move the selection unless you turn on Settings → *Mouse hover selects the file* (`hover_selects = yes`); then resting on a row for 0.15 s selects it.

fx asks the terminal to report mouse movement only while it has the screen. It stops while your editor or a shell runs, and when fx exits.

Turn the mouse off in Settings (`mouse = no`) to let the terminal select text again.

## Reading files: scrolling, rendered and raw

The preview pane scrolls:
- `]` / `[` move one line (also `Ctrl-E` / `Ctrl-Y` in the vim keymap), and `}` / `{` move a page.
- The mouse wheel over the preview scrolls it too.
- The bottom line of the preview shows where you are (`12–38 of 300`).
- Moving to another file starts again from the top.

**Rendered or raw:** Markdown is rendered, JSON is pretty-printed, and CSV/TSV is shown as an aligned table. Press `M` to switch between these and the raw source (still syntax-highlighted). The preview shows which mode you're in, for example `Markdown · rendered (M: raw)`. Set the starting mode in Settings → *Render Markdown / JSON / CSV* (`render_previews`).

The Markdown renderer handles:
- headings (both `#` and underlined styles)
- paragraphs wrapped to the width, with hard line breaks
- **bold**, *italic*, ~~strikethrough~~ and `code`
- links (with their address shown dimmed), images and autolinks
- nested, numbered and task lists (`[ ]` / `[x]`, or Nerd Font checkboxes when icons are on)
- nested blockquotes
- fenced and indented code, highlighted in its language
- GitHub tables with column alignment, shrunk to fit
- horizontal rules, YAML front matter, and HTML comments (hidden)

**Full-screen reader:** `v` opens any text file full screen. **Enter** opens it for Markdown, JSON and CSV; for other text files, Enter still opens your editor.

| Key | In the reader |
|---|---|
| `j` / `k`, ↑ / ↓, wheel | scroll a line |
| Space / `f` / PgDn, `b` / PgUp | a page |
| `d` / `u` | half a page |
| `g` / `G` | top / bottom |
| `w` | wrap long lines on / off (prose starts wrapped, code starts unwrapped) |
| ← / → (`h` / `l`) | scroll sideways when not wrapping |
| `r` | rendered / raw |
| `/`, `n` / `N` | search (case-sensitive only if you type a capital), next / previous; matches are highlighted |
| `e` | edit the file (the reader reloads it afterwards) |
| `q` / Esc | back |

Rendered Markdown wraps at 100 columns at most, for easier reading. Files over 8 MB show their first 8 MB, and files over 1 MB are shown without highlighting so the reader stays quick.

## Previews of text, code and binary files

- **Code** is coloured using the theme's `syn_*` colours: with Pygments when installed, otherwise with a built-in highlighter for common languages.
- **JSON** is pretty-printed, and **Markdown** is rendered: headings, lists, checkboxes, quotes, code blocks, emphasis and links.
- **Binary files** show a hex dump.
- Turn highlighting off with `highlight = no`.

`i` shows **details** about the selected item: type, size (folder sizes included), dates, permissions, owner, link target, git state, and picture, PDF, video or archive details.

`U` measures the **size of every folder** here, in the background, and shows it in the list. Sorting by size measures folders and sorts them by their contents.

In a git repository, the list shows a one-letter **git status** next to each name (in the theme's `git_*` colours), and the status bar shows the branch. A folder takes the most important state of anything changed inside it:

| Mark | Meaning |
|---|---|
| `M` | modified |
| `A` | added |
| `R` | renamed |
| `D` | deleted |
| `?` | new (untracked) |
| `!` | ignored |
| `U` | conflict |

Turn this off with `git_status = no`.

## Picture previews

When the selected file is a picture, the preview pane shows it, with its size, format and decoder on the line above. Press **Enter** on a picture to view it full screen. There, `←` / `→` (or `j` / `k`, Space) step through the pictures in the folder, and any other key goes back. Press `e` to open the file in your editor instead.

### Renderers

fx picks the best way your terminal can draw pictures:

| Renderer | Terminals | Quality |
|---|---|---|
| **kitty graphics** | kitty, Ghostty, WezTerm, Konsole | real pixels, full colour |
| **inline images** (iTerm2's protocol) | VS Code with `terminal.integrated.enableImages`, iTerm2, WezTerm | real pixels: PNG pictures and JPEG video frames that the terminal decodes itself |
| **sixel** | foot, xterm (`-ti vt340`), WezTerm, Konsole, mlterm, VS Code with `terminal.integrated.enableImages` | real pixels, 255 colours chosen per picture (with dithering when Pillow is installed) |
| **true-colour blocks** | most modern terminals: VS Code, Alacritty, GNOME Terminal, … | quadrant characters (`▘▝▖▗▚▞▛…`): 2×2 pixels per cell in 24-bit colour |
| **256-colour blocks** | anything else with colour | half blocks (`▀`): 1×2 pixels per cell, about 240 colour combinations at once |

At startup fx asks the terminal what it supports: a kitty graphics query, its cell size in pixels, and its device attributes (a `4` means sixel). It also checks `COLORTERM` for 24-bit colour. Inside tmux or screen, the pixel renderers are skipped. To see what fx found, or to choose a renderer yourself, go to **Settings → Picture renderer**, or set `image_renderer = auto | kitty | sixel | truecolor | 256` in `[options]`.

Pixel renderers draw pictures at their real size. Small pictures are enlarged smoothly up to 2×, then only in whole steps, so pixel art stays crisp. The block renderers sharpen pictures slightly after shrinking.

**VS Code's terminal:** for sharp pictures and smooth video, set these in VS Code's settings:

```json
"terminal.integrated.gpuAcceleration": "on",
"terminal.integrated.enableImages": true
```

With images enabled, fx sends pictures as PNG and video as JPEG frames, which VS Code decodes itself. Without that setting fx has to draw with coloured character cells (pixelated), and with GPU acceleration off VS Code redraws those slowly (a few frames a second). In text mode fx only re-sends the rows of a video frame that changed.

### Decoders

| Decoder | Formats | Notes |
|---|---|---|
| Pillow (if installed) | almost all: PNG, JPEG, GIF, WebP, TIFF, BMP, ICO, … | fastest; used first |
| ImageMagick (`magick` / `convert`) | almost all, plus HEIC, AVIF, … if your build supports them | used when Pillow is missing |
| built-in (standard library only) | PNG (not interlaced), BMP (24/32-bit), PPM/PGM | used when neither is installed; pictures over 4 megapixels are skipped |

Pictures are decoded and encoded on a background thread, so moving through a folder of large photos never blocks. The pane shows "loading picture…" until each one is ready, and recent pictures are cached. Kitty pictures are sent to the terminal once and then only re-placed.

To turn picture previews off, go to **Settings → Picture previews**, or set `image_previews = no`.

## PDFs

When the selected file is a PDF, the preview pane shows its page count, title and author, then page 1. Press **Enter** to open the page viewer:

| Key | In the PDF viewer |
|---|---|
| `←` / `→` (`h` / `l`, Space, PgUp/PgDn) | previous / next page |
| `g` / `G` | first / last page |
| `t` | switch between the page picture and its text |
| `j` / `k` | scroll the text (in page mode, change page) |
| any other key | back to the file list |

**Settings → PDF preview** chooses what you see first:
- `auto` (the default) shows page pictures where the terminal displays real pixels (kitty, sixel), and text elsewhere, because a whole page in character blocks is too small to read.
- `page` always shows the page picture.
- `text` always shows the text.

| Tool | Used for |
|---|---|
| Poppler: `pdfinfo`, `pdftotext`, `pdftoppm` (or `pdftocairo`) | page count and metadata, text with layout, page pictures |
| Ghostscript (`gs`) | page pictures when Poppler's renderers are missing |
| built-in parser (standard library) | page count, title, author and text of simple PDFs when Poppler is missing |

## Video and audio

Videos show a frame from about 10% in, with resolution, length, codecs and frame rate on the line above. Audio files show their details and tags, and their embedded cover art if they have any. Press **Enter** to play inside fx:

| Key | While playing |
|---|---|
| Space | pause / resume (replay when finished) |
| `←` / `→` (`h` / `l`) | back / forward 5 seconds |
| `↓` / `↑` (`j` / `k`) | back / forward 30 seconds |
| `m` | mute |
| `-` / `+` | volume down / up |
| `q` / Esc | back to the file list |

Press `o` instead to open the file in your desktop player.

How playback works:
- `ffmpeg` decodes the video into frames sized for your terminal on a background thread, and `ffplay` plays the sound with no window.
- One clock drives both. Frames that arrive late are dropped, so the picture keeps up with the sound.
- In **kitty**, frames are real pixels (up to 800×450, 24 fps). When kitty runs on the same machine, frames go through shared memory (`/dev/shm`) instead of being encoded into the terminal stream. Over SSH they're sent inline.
- In **sixel terminals** (foot, xterm, WezTerm, Konsole…), frames are real pixels too: up to 960×540 at 30 fps, at the terminal's own pixel size. `ffmpeg` picks a palette of 128 colours for each frame and dithers it; a few worker processes turn the frames into sixel with NumPy in parallel. The workers start while the video's preview is showing and stay up for the next video, so playback starts in about 0.2 s. Without NumPy, sixel terminals use half blocks.
- **Everywhere else**, frames are drawn with `▀` half blocks in 24-bit colour (256 colours if the terminal lacks it) at up to 30 fps.

Video formats: `.mp4 .mkv .webm .mov .avi .wmv .flv .mpg .ts .m2ts .3gp .ogv …`. Audio formats: `.mp3 .flac .ogg .opus .m4a .aac .wav .wma .aiff .ape .mka .wv …`. Playback needs FFmpeg (`ffmpeg`, `ffprobe`; `ffplay` for sound). Without it, fx says so, and `o` still works.

## Inside archives

Press **Enter** on an archive to browse it like a folder. The preview pane shows how many files it holds, their total unpacked size, and its top-level contents.

| Kind | Extensions | Needs |
|---|---|---|
| zip family | `.zip .jar .war .apk .whl .epub .cbz .xpi .docx .xlsx .pptx .odt .ods .odp …` | nothing (standard library) |
| tar family | `.tar .tar.gz .tgz .tar.bz2 .tar.xz .txz .tar.zst` | nothing (zstd needs Python 3.14+) |
| single compressed file | `.gz .bz2 .xz .lzma .zst` | nothing |
| 7-Zip | `.7z .rar .iso .cab .deb .rpm .cpio .arj .lzh .wim .msi .dmg` | the `7z` program |

Inside an archive:
- Text files, pictures and PDFs preview as usual. Folders open with **Enter**, and **Backspace** / `h` goes back up and leaves the archive at the top. Archives inside archives open the same way, and the top bar shows the full path (for example `~/x/nested.zip/inner.zip/img`).
- **Enter** or `e` on a file opens a *read-only temporary copy* in your editor. `o` opens it with the system default app.
- To get files out, press `y` (on a file, a folder or marked entries), go to a real folder, and press `p`. Folders are extracted with everything in them.
- Archives are never changed. Rename, delete, cut, paste and new file/folder are refused there with a message.
- Member names containing `..` or a leading `/` are cleaned, so extracting can't write outside the folder you paste into. Encrypted members say "encrypted" instead of a preview.

Extracted temporary copies go in a private folder that is deleted when fx exits.

## Tabs

The top bar shows three tabs and the current directory:

```
 Files   Help ?   Settings ,   ~/projects/fx
```

- **Tab** / **Shift-Tab** cycle through the tabs. The key shown next to a tab opens it, and pressing that key again goes back to Files. In the classic keymap, Help is `F1` and Settings is `F11` or `Ctrl-K`.
- **Esc** in Help or Settings goes back to Files. In Files, **Esc** quits fx. If a filter or marks are active, the first Esc clears them and the second quits. Esc inside a prompt or popup only cancels it.
- To clear a filter and marks without quitting, press `c` (vim) or `Ctrl-L` (classic).
- A `*` after a tab's name means it has unsaved changes. Switching tabs keeps them, and quitting asks first.

## Settings and colours

The **Settings** tab has two sections.

**General**: show hidden files, the default sort, show the welcome screen at startup, picture previews, picture renderer, PDF preview, keymap and colour theme. Changes are saved as soon as you make them.

**Colours**: every part of the screen the current theme styles, each with a live sample:

| Key | In the Colours list |
|---|---|
| `Enter` | open the colour editor for that part: foreground, background, bold, dim, underline, reverse, italic |
| `f` / `b` | pick the foreground / background straight from the palette |
| `x` | undo your changes to that colour |
| `s` / `S` | save the theme / save it as a new theme |

The palette shows every colour your terminal supports (256 on most), 240 at a time. Move with the arrow keys, press `d` for the terminal's default colour, or press `n` to type a colour number. The whole interface updates as you edit, so you can see the result before saving.

Built-in themes are never overwritten: saving changes to one asks for a new name (`my-nord`, for example). The result is saved in `config.ini` as a `[theme:NAME]` section that holds only the colours you changed.

## Help and rebinding keys

The **Help** tab (`?` with vim, `F1` with classic) lists every shortcut, grouped by what it does. The same tab lets you change them:

| Key | In the help screen |
|---|---|
| `Enter` | rebind the selected action: press the new key and fx records it |
| `a` | add another key to the action |
| `d` | remove a key |
| `u` / `R` | reset this action / reset every action to the keymap's preset |
| `s` / `S` | save / save as a new keymap file |
| `l` | load another keymap |
| `Esc` | back to Files (unsaved changes are kept until you save or quit) |

When you rebind a key, fx captures the key you press, so you never type a key name. If that key already belongs to another action, fx asks before moving it. Press Esc twice to bind Esc itself. fx won't save a keymap that leaves Quit or Help without a key.

## Config files

```
~/.config/fx/
  config.ini          options, custom themes, optional extra [keys]
  keymaps/
    work.ini          a saved keymap
    laptop.ini        as many as you like; switch with `l` in help
```

To use a different set of files, pass `--config path/to/config.ini`. Keymaps are then read from a `keymaps/` folder next to that file.

Each keymap file stores only the keys that differ from its preset:

```ini
[keymap]
base = classic

[keys]
up   = n, up
copy = none        ; unbind
```

To print a fully commented `config.ini` to start from, run `fx --dump-config`.

### Colour themes

Built-in themes: `default`, `gruvbox`, `nord`, `dracula`, `solarized`, `mono`. Switch with `t` (next theme) or `T` (choose from a list); in the classic keymap these are `Ctrl-T` and `F12`. The theme you pick is remembered.

The easiest way to make your own theme is the Settings tab. To write one by hand, start from an existing theme and change some roles:

```ini
[theme:ocean]
inherit = nord
dir     = bold 39 on 17
cursor  = underline        ; attributes only: added on top of the row's colours
```

A style is `[bold|dim|underline|reverse|italic] [FG] [on BG]`. A colour is `default`, a name (`red`, `bright-blue`, …) or a number from 0 to 255. On a terminal with only 8 colours, numbered colours fall back to one of the 8 basic colours (number mod 8).
Roles: `header`, `tab`, `tab_active`, `status`, `text`, `dir`, `exec`, `link`, `broken`, `marked`, `cursor`, `dim`, `border`, `message`, `error`.

If a config or keymap file has a mistake, fx shows a warning and carries on.

## Code layout

| Module | What it does |
|---|---|
| `fx/app.py` | command-line arguments; runs the welcome screen, then the shell |
| `fx/shell.py` | top bar and tabs; sends keys to the active tab; changes to the theme and keymap |
| `fx/view.py` | base class for the tabs |
| `fx/explorer.py` | Files tab: layout (one or two panes + preview), previews, mouse, viewing actions |
| `fx/pane.py` | one folder list: location, entries, cursor, marks, filter, archives, history |
| `fx/fileops.py` | file-changing actions: create, rename, bulk rename, copy/paste, trash, undo, compress, jobs |
| `fx/navops.py` | find, search inside files, bookmarks, recent folders, back/forward |
| `fx/finder.py` | the find popup |
| `fx/search.py` | name index, fuzzy matching, search inside files (no curses) |
| `fx/bookmarks.py` | bookmarks and recent folders, saved between runs |
| `fx/trash.py` | freedesktop.org trash: move to trash, restore |
| `fx/undo.py` | undo history |
| `fx/jobs.py` | background copy / move / extract / compress with progress and cancel |
| `fx/bulkrename.py` | validates and applies bulk renames (two-step, so swaps work) |
| `fx/highlight.py` | syntax highlighting; rendered or raw JSON, CSV/TSV and Markdown for previews (no curses) |
| `fx/markdown.py` | the Markdown renderer: blocks, inline styles, word wrap, tables (no curses) |
| `fx/textview.py` | the full-screen reader |
| `fx/gitstatus.py` | git status read in the background |
| `fx/dirsize.py` | folder sizes added up in the background |
| `fx/info.py` | the details shown by the info popup |
| `fx/fishenv.py` | reads fish's variables and config, caelestia, zoxide and LS_COLORS (no curses) |
| `fx/icons.py` | Nerd Font icons by file name and extension |
| `fx/keyeditor.py` | Help tab: shortcut list and key editor (also used by the welcome screen) |
| `fx/settings.py` | Settings tab: options and the colour list |
| `fx/colors.py` | palette picker and colour editor popups |
| `fx/welcome.py` | first-run setup screen |
| `fx/ui.py` | shared drawing, prompts, popups and key capture |
| `fx/hover.py` | the animated hover highlight, shared by every part of the UI |
| `fx/keys.py` | actions, key names, presets, the `Keymap` class |
| `fx/themes.py` | built-in themes, the `StyleSpec` style model, the curses `Painter` and palette swatches |
| `fx/config.py` | loads and saves options, themes and keymap files |
| `fx/ini.py` | updates INI files while keeping your comments |
| `fx/fs.py` | listing, copying, moving and deleting files (no curses) |
| `fx/preview.py` | text preview pane contents |
| `fx/images.py` | picture decoders (Pillow, ImageMagick, built-in), sizing, colour matching, background loader (no curses) |
| `fx/archives.py` | read-only zip / tar / single-file / 7z access, member entries, temporary extraction cache |
| `fx/pdf.py` | PDF info, text and page pictures (Poppler, Ghostscript or a built-in parser) |
| `fx/pdfview.py` | PDF preview and the full-screen page viewer |
| `fx/errors.py` | the shared error type whose message previews show as-is |
| `fx/media.py` | video/audio details (ffprobe), thumbnails, frame decoding and sound processes |
| `fx/player.py` | the full-screen player: clock, frame dropping, seeking, volume, progress bar |
| `fx/graphics.py` | picture renderers: kitty, sixel, true-colour quadrant blocks, 256-colour cells (no curses) |
| `fx/termcaps.py` | asks the terminal at startup what it can draw |

To add an action, add it to `ACTIONS` and to each preset in `keys.py`, then write a `do_<action>` method on the Files view (`explorer.py`, or the `fileops.py` / `navops.py` mixins). Then run `tools/gen_manpage.py` to update the man page. A key the active tab doesn't use goes to the shell, which handles the actions for switching tabs and quitting.

## Tests

```sh
python -m unittest discover -s tests -t .
```

- `tests/unit` covers the non-UI modules.
- `tests/tui` drives fx in a pseudo-terminal and reads the screen with [pyte](https://pypi.org/project/pyte/) (`pip install pyte`; skipped without it). These tests use private config, state and trash folders and never touch yours.
- Tests that need ffmpeg, git, Poppler, ripgrep or 7z are skipped when those programs are missing.

## cd into the last directory on quit (fish)

```sh
cp extras/fx.fish ~/.config/fish/functions/
```

With that function, `fx` in fish runs the explorer, and when you quit, your shell `cd`s to the folder you were in. It uses your own `cd`, so with `zoxide init fish --cmd cd` zoxide learns that folder too. The function runs an installed `fx` when there is one, or this repo's `bin/fx` otherwise.
