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
| `q` | quit |

The right pane previews the selected entry: a directory's contents, or the start of a text file.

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
