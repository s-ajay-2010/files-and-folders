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

It is written in Rust: one program with no runtime to install, starting in about 10 ms. Picture decoding, syntax highlighting, archives and the video encoders are built in; optional programs add more formats: see [Optional programs](#optional-programs).

## Install

You need a Rust toolchain (`cargo`, 1.80 or later) to build it:

```sh
cargo install --path .         # builds fx and puts it in ~/.cargo/bin
fx [DIR]
fx path/to/file                # opens its folder with the file selected
man ./docs/fx.1                # the manual page
```

Or run it from the source folder without installing:

```sh
./bin/fx [DIR]                 # builds target/release/fx the first time (and after changes)
ln -s "$PWD/bin/fx" ~/.local/bin/fx   # put it on your PATH
```

### Optional programs

| Program | Adds |
|---|---|
| ImageMagick (`magick` / `convert`) | rare picture formats: HEIC, AVIF, JPEG XL (PNG, JPEG, GIF, WebP, TIFF, BMP, ICO, PNM and TGA are built in) |
| Poppler (`pdftotext`, `pdftoppm`) | better PDF text and page pictures |
| FFmpeg (`ffmpeg`, `ffprobe`, `ffplay`) | video and audio previews and playback |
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
| `B` | the **trash**: newest first; Enter on an item restores it to where it was (or deletes it for good); the first line empties the trash |
| `P` | paste the copied files as **symbolic links** (undo removes them) |
| `Y` | **copy the full path** to the clipboard (several marked: shell-quoted, on one line). Uses `wl-copy`, `xclip` or `xsel`, else asks the terminal (OSC 52) |
| `Ctrl-A` / `*` | **mark everything** in the folder (again: unmark all) / **invert** the marks |
| `O` | **open with…**: the applications installed for the file's type, the default first, then "All applications…" or "A command…" (`{}` stands for the file) |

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

fx reads mouse reports itself (SGR format), including these two buttons, which many terminal libraries mistake for a left click.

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

- **Code** is coloured using the theme's `syn_*` colours, with the grammars of Sublime Text (built in, through syntect); a small built-in highlighter covers languages they don't include (fish, TypeScript, Kotlin).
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
| **sixel** | foot, xterm (`-ti vt340`), WezTerm, Konsole, mlterm, VS Code with `terminal.integrated.enableImages` | real pixels, 255 colours chosen per picture, with dithering |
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
| built in (the `image` crate) | PNG, JPEG, GIF, WebP, TIFF, BMP, ICO, PNM, TGA | used first; EXIF rotation is applied |
| ImageMagick (`magick` / `convert`) | almost all, plus HEIC, AVIF, JPEG XL … if your build supports them | used for formats the built-in decoder can't read |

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
| built-in parser | page count, title, author and text of simple PDFs when Poppler is missing |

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
- In **sixel terminals** (foot, xterm, WezTerm, Konsole…), frames are real pixels too: up to 960×540 at 30 fps, at the terminal's own pixel size. `ffmpeg` picks a palette of 128 colours for each frame and dithers it, and fx encodes each frame to sixel in about 3 ms, so playback starts in about 0.15 s.
- **Everywhere else**, frames are drawn with `▀` half blocks in 24-bit colour (256 colours if the terminal lacks it) at up to 30 fps.

Video formats: `.mp4 .mkv .webm .mov .avi .wmv .flv .mpg .ts .m2ts .3gp .ogv …`. Audio formats: `.mp3 .flac .ogg .opus .m4a .aac .wav .wma .aiff .ape .mka .wv …`. Playback needs FFmpeg (`ffmpeg`, `ffprobe`; `ffplay` for sound). Without it, fx says so, and `o` still works.

## Inside archives

Press **Enter** on an archive to browse it like a folder. The preview pane shows how many files it holds, their total unpacked size, and its top-level contents.

| Kind | Extensions | Needs |
|---|---|---|
| zip family | `.zip .jar .war .apk .whl .epub .cbz .xpi .docx .xlsx .pptx .odt .ods .odp …` | nothing |
| tar family | `.tar .tar.gz .tgz .tar.bz2 .tar.xz .txz .tar.zst` | nothing |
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

The source is in `src/`, one module per job:

| Module | What it does |
|---|---|
| `main.rs` | command-line arguments; sets up the terminal; runs the welcome screen, then the app |
| `app.rs` | top bar and tabs; the main loop; sends keys to the active tab; theme and keymap changes |
| `files.rs` | the Files tab: layout (one or two panes + preview), previews, mouse, and every file action (create, rename, bulk rename, copy/paste, links, trash, undo, compress, jobs, bookmarks, history) |
| `openwith.rs` | Open with…: reads installed `.desktop` applications and matches them to the file's MIME type |
| `pane.rs` | one folder list: location, entries, cursor, marks, filter, archives, history |
| `finder.rs` | the find popup |
| `search.rs` | name index, fuzzy matching, search inside files |
| `bookmarks.rs` | bookmarks and recent folders, saved between runs |
| `trash.rs` | freedesktop.org trash: move to trash, restore, list, empty |
| `jobs.rs` | background copy / move / extract / compress with progress and cancel |
| `bulkrename.rs` | validates and applies bulk renames (two-step, so swaps work) |
| `highlight.rs` | syntax highlighting (syntect, plus a small built-in highlighter); rendered or raw JSON and CSV/TSV |
| `markdown.rs` | the Markdown renderer: blocks, inline styles, word wrap, tables |
| `preview.rs` | preview pane contents: text, hex dumps, folders, archive summaries |
| `textview.rs` | the full-screen reader |
| `gitstatus.rs` | git status read in the background |
| `dirsize.rs` | folder sizes added up in the background |
| `info.rs` | the details shown by the info popup |
| `fishenv.rs` | reads fish's variables and config, caelestia, zoxide and LS_COLORS |
| `caelestia.rs` | follows caelestia scheme changes while fx runs |
| `icons.rs` | Nerd Font icons by file name and extension |
| `keyeditor.rs` | Help tab: shortcut list and key editor (also used by the welcome screen) |
| `settings.rs` | Settings tab: options and the colour list |
| `coloredit.rs` | palette picker and colour editor popups |
| `welcome.rs` | first-run setup screen |
| `ui.rs` | shared drawing, prompts, popups, key capture and picture overlays |
| `screen.rs` | the cell buffer: only changed cells are sent to the terminal |
| `term.rs` | raw mode, the alternate screen, reading keys and SGR mouse reports |
| `termcaps.rs` | asks the terminal at startup what it can draw |
| `hover.rs` | the animated hover highlight, shared by every part of the UI |
| `keys.rs` | actions, key names, presets, the `Keymap` type |
| `themes.rs` | built-in themes, the `StyleSpec` style model, the `Painter` and palette swatches |
| `colors.rs` | colour matching (xterm-256) |
| `config.rs` | loads and saves options, themes and keymap files |
| `ini.rs` | reads INI files and updates them while keeping your comments |
| `fs.rs` | entries, listing, sorting, creating, renaming and deleting files |
| `images.rs` | picture decoding (built in, ImageMagick), sizing, and the background loader every preview uses |
| `graphics.rs` | picture renderers: kitty, inline images, sixel, true-colour quadrant blocks, 256-colour cells |
| `archives.rs` | read-only zip / tar / single-file / 7z access, temporary extraction, creating archives |
| `pdf.rs` | PDF info, text and page pictures (Poppler, Ghostscript or a built-in parser) |
| `pdfview.rs` | PDF preview and the full-screen page viewer |
| `media.rs` | video/audio details (ffprobe), thumbnails, frame decoding and sound processes |
| `player.rs` | the full-screen player: clock, frame dropping, seeking, volume, progress bar |
| `manpage.rs` | the man page, generated from the key tables (`fx --man > docs/fx.1`) |
| `util.rs` | small shared helpers: paths, times, error text, programs |

To add an action, add it to `ACTIONS` and to each preset in `keys.rs`, then handle it in `files_action` in `files.rs`. Then run `cargo run -- --man > docs/fx.1` to update the man page (a test checks it is current). A key the active tab doesn't use goes to the app, which handles the actions for switching tabs and quitting.

## Tests

```sh
cargo test --release
```

- Unit tests live next to the code they test (`#[cfg(test)]` in each module).
- `tests/tui_*.rs` drive the real program in a pseudo-terminal and read the screen with a terminal emulator ([vt100](https://crates.io/crates/vt100)), from key presses and mouse clicks to colours and the bytes of pictures and video frames. They use private config, state and trash folders and never touch yours.
- Tests that need ffmpeg, git or zoxide pass without checking anything when those programs are missing.

## cd into the last directory on quit (fish)

```sh
cp extras/fx.fish ~/.config/fish/functions/
```

With that function, `fx` in fish runs the explorer, and when you quit, your shell `cd`s to the folder you were in. It uses your own `cd`, so with `zoxide init fish --cmd cd` zoxide learns that folder too. The function runs an installed `fx` when there is one, or this repo's `bin/fx` otherwise.
