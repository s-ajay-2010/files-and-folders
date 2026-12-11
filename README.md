# fx — terminal file explorer

A small two-pane terminal file explorer. It is one Python file and needs only the standard library (`curses`).

```sh
./fx.py [DIR]
```

Press `?` inside fx to see every key.

| Keys | Action |
|---|---|
| `j`/`k`, arrows, `g`/`G`, PgUp/PgDn | move |
| `l`/Enter/→ | open a directory, or open a file in `$EDITOR` |
| `h`/Backspace/← | go to the parent directory |
| `~` | go to your home directory |
| `/` | filter the list (Esc clears it) |
| `.` | show or hide hidden files |
| `s` | sort by name, size or modified time |
| `r` | reverse the sort order |
| space | mark or unmark an entry |
| `a` / `A` | new file / new directory |
| `R` | rename |
| `D` | delete (asks first) |
| `y` / `x` / `p` | copy / cut / paste (marked entries, or the one under the cursor) |
| `e` | open in `$EDITOR` |
| `o` | open with `xdg-open` |
| `!` | start a shell in the current directory |
| `t` / `T` | next colour theme / choose a theme from a list |
| `q` | quit |

The right pane previews the selected entry: a directory's contents, or the start of a text file.

## Configuration

fx reads `~/.config/fx/config.ini` (or `$XDG_CONFIG_HOME/fx/config.ini`). To start one with every action and the default theme filled in:

```sh
mkdir -p ~/.config/fx && ./fx.py --dump-config > ~/.config/fx/config.ini
```

### Keybindings

```ini
[keys]
down   = n, down        ; setting an action replaces its default keys
quit   = Z, ctrl-q
shell  = none           ; unbind
```

Key names: any single character (case matters), `ctrl-a`…`ctrl-z`, `enter`, `esc`, `space`, `tab`, `shift-tab`, `backspace`, `del`, `ins`, `up`, `down`, `left`, `right`, `home`, `end`, `pgup`, `pgdn`, `f1`…`f12`, `comma`, `semicolon`. Comments start with `;`, either on their own line or after a value. The help screen (`?`) shows the bindings in effect.

### Colour themes

Built-in themes: `default`, `gruvbox`, `nord`, `dracula`, `solarized`, `mono`. Press `t` to cycle through them, or `T` to choose from a list with a live preview. The theme you pick is saved to `[options] theme = …` in the config file.

To make your own theme, start from an existing one and override some roles:

```ini
[theme:ocean]
inherit = nord
dir     = bold 39 on 17
cursor  = underline        ; attributes only: added on top of the row's colours
header  = bold black on bright-cyan
```

A style is `[bold|dim|underline|reverse|italic] [FG] [on BG]`. A colour is `default`, a name (`red`, `bright-blue`, …) or a number from 0 to 255. On a terminal with only 8 colours, numbered colours fall back to one of the 8 basic colours (number mod 8), so they may not match.
Roles: `header`, `status`, `text`, `dir`, `exec`, `link`, `broken`, `marked`, `cursor`, `dim`, `border`, `message`, `error`.

If the config has a mistake, fx shows a warning at startup and carries on.

## cd into the last directory on quit (fish)

```fish
function fx
    set -l tmp (mktemp)
    python3 ~/files-and-folders/fx.py --choosedir $tmp $argv
    set -l dir (cat $tmp)
    rm -f $tmp
    test -d "$dir"; and cd $dir
end
```

Save this as `~/.config/fish/functions/fx.fish`.
