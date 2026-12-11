# fx — terminal file explorer

A two-pane terminal file explorer with a preview pane, keybindings you can change and colour themes. It needs only Python 3 and its standard library (`curses`).

```sh
./bin/fx [DIR]
# or put it on your PATH:
ln -s "$PWD/bin/fx" ~/.local/bin/fx
```

## First run

The first time you start fx, a welcome screen walks you through three steps:

1. **Keys**: pick a keymap. Each one shows its main shortcuts as you move through the list.
   - `vim`: hjkl to move, single letters for commands
   - `classic`: arrow keys and F-keys (F5 copy, F6 cut, F8 delete, F10 quit)
   - any keymaps you've saved yourself
2. **Theme**: pick a colour theme. The screen changes as you move through the list.
3. **Ready**: choose whether to show hidden files and whether to show the welcome screen every time fx starts. You can also customise keys here, then start fx.

Nothing is saved until you choose **Start fx**. Run `fx --welcome` to see this screen again.

## Help and rebinding keys

Press the help key (`?` with vim, `F1` with classic) to see every shortcut, grouped by what it does. The same screen lets you change them:

| Key | In the help screen |
|---|---|
| `Enter` | rebind the selected action: press the new key and fx records it |
| `a` | add another key to the action |
| `d` | remove a key |
| `u` / `R` | reset this action / reset every action to the keymap's preset |
| `s` / `S` | save / save as a new keymap file |
| `l` | load another keymap |
| `Esc` | close (asks first if you have unsaved changes) |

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

To make your own, start from an existing theme and change some roles:

```ini
[theme:ocean]
inherit = nord
dir     = bold 39 on 17
cursor  = underline        ; attributes only: added on top of the row's colours
```

A style is `[bold|dim|underline|reverse|italic] [FG] [on BG]`. A colour is `default`, a name (`red`, `bright-blue`, …) or a number from 0 to 255. On a terminal with only 8 colours, numbered colours fall back to one of the 8 basic colours (number mod 8).
Roles: `header`, `status`, `text`, `dir`, `exec`, `link`, `broken`, `marked`, `cursor`, `dim`, `border`, `message`, `error`.

If a config or keymap file has a mistake, fx shows a warning and carries on.

## Code layout

| Module | What it does |
|---|---|
| `fx/app.py` | command-line arguments; runs the welcome screen, then the explorer |
| `fx/welcome.py` | first-run setup screen |
| `fx/keyeditor.py` | help screen and key editor |
| `fx/explorer.py` | the two-pane browser and its actions |
| `fx/ui.py` | shared drawing, prompts, popups and key capture |
| `fx/keys.py` | actions, key names, presets, the `Keymap` class |
| `fx/themes.py` | built-in themes, style parsing, the curses `Painter` |
| `fx/config.py` | loads and saves options, themes and keymap files |
| `fx/ini.py` | updates INI files while keeping your comments |
| `fx/fs.py` | listing, copying, moving and deleting files (no curses) |
| `fx/preview.py` | preview pane contents |

To add an action, add it to `ACTIONS` and to each preset in `keys.py`, then write a `do_<action>` method in `explorer.py`.

## cd into the last directory on quit (fish)

```fish
function fx
    set -l tmp (mktemp)
    ~/files-and-folders/bin/fx --choosedir $tmp $argv
    set -l dir (cat $tmp)
    rm -f $tmp
    test -d "$dir"; and cd $dir
end
```

Save this as `~/.config/fish/functions/fx.fish`.
