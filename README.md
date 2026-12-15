# Files and Folders


Its a file explorer written in rust.
![](assets/demo_img.png)
## Features
- **Previews of everything:**
  - Syntax-highlighted code; rendered Markdown, JSON and CSV
  - Hex dumps of binary files
  - Pictures and video rendering in real pixels or colour blocks(advisible to use a graphical terminal like kitty for best experience)
  - PDF rendering, look inside folders and archives without extraction
  - The files next to the cursor are cached before selection, so moving through a folder is instant
- **A picture grid** of any folder's photos and videos, and **side-by-side diffs** of two files.
- **A built-in player** for video and audio, at up to 30 fps in sixel terminals such as foot, with the first frame cached before playback.
- **File management:**
  - trash yo damn .envs
  - background copies with progress(don't save random changes)
  - bulk rename in your editor
  - compress, symlinks, Open with…(just like a FE)
- **Finding things:** fuzzy file search, search inside files (ripgrep), bookmarks, history, zoxide(yes! copied my terminal).
- **Some good functions:**
  - two panes
  - full mouse support, including the side buttons and hover highlights
  - vim or classic (F-key) keymaps, every key rebindable(stole some from hyprmod hehe)
  - colour themes with a live editor
- **Fits your setup:** it picks up fish colours and key bindings, eza icons, `LS_COLORS` and caelestia schemes(use arch to find out).

At the EOD, its just one rust bin and a slowass start up time.
for more info and docs, read [docs](DOCS.md) file

# Demo
![fx demo: the welcome screen, picture previews, the PDF viewer, help and settings](assets/demo.webp)

# Installation
## 1. Prebuilt binary
Download the archive for your machine from the [latest release](https://github.com/s-ajay-2010/files-and-folders/releases/latest). The binaries are static, so they run on any Linux distribution.
### Oneliner:

```sh
arch=$(uname -m)    # x86_64 or aarch64
curl -fsSLO "https://github.com/s-ajay-2010/files-and-folders/releases/download/v0.3.1/fx-0.3.1-$arch-unknown-linux-musl.tar.gz"
tar xzf fx-0.3.1-$arch-unknown-linux-musl.tar.gz
install -Dm755 fx-0.3.1-$arch-unknown-linux-musl/fx ~/.local/bin/fx
```

## 2. Builld from source
- needs rust version ≥1.89
### Oneliner:
```sh
git clone https://github.com/s-ajay-2010/files-and-folders
cd files-and-folders
cargo install --path .        # puts fx in ~/.cargo/bin
```

You can also run it straight from the source folder. `bin/fx` builds the binary the first time you run it, and again whenever the source changes:

```sh
./bin/fx
ln -s "$PWD/bin/fx" ~/.local/bin/fx    # put it on your PATH, so that it can be accessed from anywhere
```

### Usage

```sh
fx                  # the current folder
fx ~/Downloads      # another folder
fx notes/todo.md    # a file: opens its folder with the file selected
fx --welcome        # the setup screen again
fx --dump-config    # it dumps the config duhh
```


## License

MIT: see [LICENSE](LICENSE).

funfact: fx ==File Xplorer