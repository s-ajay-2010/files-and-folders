# Changelog

## 0.3.1 — 2026-12-15

- **Compare two folders** with `=`: what's only on one side, and which files differ by size or content. Enter on a changed file shows its diff.
- The **picture grid** (`I`) shows videos too: a frame from each, and Enter plays it.
- **Open with… → a command** can run in the background, so a window program like `gimp` no longer keeps fx busy. The last command is offered again.
- The **trash browser** (`B`) also lists the trash on other local drives, such as USB disks.
- The test suite runs in about 2 minutes instead of 5.

## 0.3.0 — 2026-12-15

The first release with prebuilt binaries. fx is now a single Rust program, with nothing to install alongside it, that starts in about 10 ms.

### New
- **Picture grid** (`I`): a folder's pictures as thumbnails. Arrows or the mouse move, Enter opens the full-screen viewer.
- **Compare two files** (`=`): a side-by-side diff of two marked files, or of the file selected in each pane. Changed lines are paired, the part that differs is highlighted, and `n`/`N` jump between changes.
- **Folder trees:** folders preview as a tree (`tree_depth`, default 2), and `v` on a folder shows its whole tree full screen, with search.
- **Open with…** (`O`): choose from the applications installed for the file's type, or type a command.
- **Trash browser** (`B`): restore items, delete them for good, or empty the trash.
- **Paste as symbolic links** (`P`), **copy the full path** to the clipboard (`Y`), **mark everything** (`Ctrl-A`) and **invert the marks** (`*`).
- `fx path/to/file` opens the file's folder with the file selected.

### Faster
- The previews next to the cursor are prepared in advance: the next photo appears in about 5 ms (was 110 ms), the next video frame in about 9 ms (was 135 ms).
- Resting on a video starts its decoder, so playback shows the first frame at once (4K: 2 ms, was 110–160 ms).
- Code previews highlight the visible lines first: a 1.5 MB source file shows in 47 ms (was 295 ms), and minified files in 11 ms (was 724 ms).
- Video thumbnails are 2–3× faster (4K: 183 ms, was 543 ms).
- Folder sizes are remembered between runs, shown at once as `≈` estimates and measured again with `U`.

### Fixed
- Closing the terminal or killing fx now stops the audio and video helpers and deletes temporary files. Before, closing the window during playback left the sound playing.
- Ctrl-C in a shell or editor started from fx no longer quits fx.
- fx refuses to run without a terminal, instead of writing escape codes into pipes and files.
- No crash when a popup opens in a very small window.
- A problem in a background preview no longer takes the screen out of fx.
- Upgraded the zip library (6 security advisories in 2.x).

### Other
- Prebuilt static binaries for Linux (x86_64 and ARM64), built by CI.
- CI runs the full test suite, a minimum-Rust-version build (1.89), a man-page check, and `cargo audit` weekly.
- MIT license.
