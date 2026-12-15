//! A grid of the pictures and videos in a folder. Thumbnails are made by a
//! few worker threads, the visible ones first, with the same renderers as
//! previews (videos: a frame from about 10% in, like their preview).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};

use crate::app::App;
use crate::fs::{Entries, Entry};
use crate::graphics::{Overlay, Picture};
use crate::screen::A_BOLD;
use crate::term::{Event, MouseKind};

/// One tile: the picture box plus a line for the name.
const TILE_COLS: i32 = 24;
const TILE_ROWS: i32 = 10;

struct Job {
    key: String,
    path: String,
    video: bool,
    mode: &'static str,
    cols: i32,
    rows: i32,
    cell_px: Option<(u32, u32)>,
    colors: i32,
}

#[derive(Default)]
struct Shared {
    queue: VecDeque<Job>,
    done: HashMap<String, Result<Picture, String>>,
    working: HashSet<String>,
    version: u64,
}

struct Pool {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    stop: Arc<AtomicBool>,
}

impl Pool {
    fn new(waker: crate::term::Waker) -> Pool {
        let shared: Arc<(Mutex<Shared>, Condvar)> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(2).clamp(1, 4);
        for _ in 0..n {
            let (shared, stop) = (shared.clone(), stop.clone());
            std::thread::spawn(move || loop {
                let job = {
                    let mut s = shared.0.lock().unwrap();
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        if let Some(j) = s.queue.pop_front() {
                            s.working.insert(j.key.clone());
                            break j;
                        }
                        s = shared.1.wait(s).unwrap();
                    }
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| thumbnail(&job)))
                    .unwrap_or_else(|_| Err("can't read this picture".into()));
                let mut s = shared.0.lock().unwrap();
                s.working.remove(&job.key);
                s.done.insert(job.key, result);
                s.version += 1;
                drop(s);
                waker.wake();
            });
        }
        Pool { shared, stop }
    }

    /// Replace the queue: these thumbnails, in this order (visible first).
    fn want(&self, jobs: Vec<Job>) {
        let mut s = self.shared.0.lock().unwrap();
        s.queue.clear();
        for j in jobs {
            if !s.done.contains_key(&j.key) && !s.working.contains(&j.key) {
                s.queue.push_back(j);
            }
        }
        self.shared.1.notify_all();
    }

    fn busy(&self) -> bool {
        let s = self.shared.0.lock().unwrap();
        !s.queue.is_empty() || !s.working.is_empty()
    }
}

/// Render a job's thumbnail: a picture as it is, a video by one of its frames.
fn thumbnail(job: &Job) -> Result<Picture, String> {
    let picture = if job.video {
        let (cw, ch) = job.cell_px.unwrap_or((8, 16));
        let long_side = (job.cols as u32 * cw).max(job.rows as u32 * ch);
        let info = crate::media::probe(&job.path)?;
        crate::media::thumbnail(&job.path, &info, long_side)?
    } else {
        job.path.clone()
    };
    crate::graphics::build(&picture, job.mode, job.cols, job.rows, job.cell_px, job.colors)
}

/// What the grid shows: pictures, and videos when FFmpeg is there to read them.
fn in_grid(e: &Entry) -> bool {
    !e.is_dir && !e.broken() && (crate::images::is_image(&e.name) || (crate::media::is_video(&e.name) && crate::media::have_ffmpeg()))
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.shared.0.lock().unwrap().queue.clear();
        self.shared.1.notify_all();
    }
}

struct Grid {
    pics: Entries,
    index: usize,
    top_row: usize,
    pool: Pool,
}

impl Grid {
    /// (columns of tiles, visible rows of tiles, picture box cols, rows).
    /// A tile: frame row, picture rows, name row, frame row.
    fn layout(app: &App) -> (usize, usize, i32, i32) {
        let (h, w) = app.ui.size();
        let across = (w / TILE_COLS).max(1) as usize;
        let down = ((h - 2) / TILE_ROWS).max(1) as usize;
        let tw = (w / across as i32).max(4);
        (across, down, tw - 2, TILE_ROWS - 3)
    }

    fn key(e: &Entry, mode: &str, bw: i32, bh: i32, cell_px: Option<(u32, u32)>, colors: i32) -> String {
        format!("{}\0{}\0{mode}\0{bw}x{bh}\0{cell_px:?}\0{colors}", e.path, e.mtime())
    }

    fn queue_thumbnails(&self, app: &App) {
        let Some(mode) = app.picture_mode() else { return };
        let (across, down, bw, bh) = Self::layout(app);
        let (cell_px, colors) = (app.ui.caps.cell_px, app.ui.painter.colors());
        // the visible tiles, then the next screenful
        let first = self.top_row * across;
        let last = (first + across * down * 2).min(self.pics.len());
        let jobs = self.pics[first..last]
            .iter()
            .filter_map(|e| {
                let path = e.local_path().ok()?;
                let video = crate::media::is_video(&e.name);
                Some(Job { key: Self::key(e, mode, bw, bh, cell_px, colors), path, video, mode, cols: bw, rows: bh, cell_px, colors })
            })
            .collect();
        self.pool.want(jobs);
    }

    fn scroll_to_selection(&mut self, app: &App) {
        let (across, down, _, _) = Self::layout(app);
        let row = self.index / across;
        if row < self.top_row {
            self.top_row = row;
        } else if row >= self.top_row + down {
            self.top_row = row + 1 - down;
        }
    }

    fn draw(&mut self, app: &mut App) {
        self.scroll_to_selection(app);
        let mode = app.picture_mode();
        let (across, down, bw, bh) = Self::layout(app);
        let (cell_px, colors) = (app.ui.caps.cell_px, app.ui.painter.colors());
        app.ui.begin_frame();
        app.ui.erase();
        let (h, w) = app.ui.size();
        let title = format!(" {}   {} of {}", crate::util::short(&app.pane().cwd), self.index + 1, self.pics.len());
        app.ui.bar(0, &title, "header");
        let tw = w / across as i32;
        let dim = app.ui.style("dim");
        let text = app.ui.style("text");
        let accent = app.ui.style("hover_accent").with(A_BOLD);
        let shared = self.pool.shared.clone();
        let done = &shared.0.lock().unwrap().done;
        for slot in 0..across * down {
            let i = self.top_row * across + slot;
            let Some(e) = self.pics.get(i) else { break };
            let (row, col) = ((slot / across) as i32, (slot % across) as i32);
            let (y, x) = (1 + row * TILE_ROWS, col * tw);
            let selected = i == self.index;
            if selected {
                // a frame around the tile (outside the picture: text can't go over pixels)
                let inner = (tw - 2).max(0) as usize;
                app.ui.put(y, x, &format!("╭{}╮", "─".repeat(inner)), accent, None);
                for r in 1..TILE_ROWS - 1 {
                    app.ui.put(y + r, x, "│", accent, None);
                    app.ui.put(y + r, x + tw - 1, "│", accent, None);
                }
                app.ui.put(y + TILE_ROWS - 1, x, &format!("╰{}╯", "─".repeat(inner)), accent, None);
            }
            let label = if crate::media::is_video(&e.name) { format!("▶ {}", e.name) } else { e.name.clone() };
            let name: String = label.chars().take((tw - 4).max(1) as usize).collect();
            let nx = x + ((tw - name.chars().count() as i32) / 2).max(1);
            app.ui.put(y + TILE_ROWS - 2, nx, &name, if selected { accent } else { text }, None);
            let Some(mode) = mode else { continue };
            let key = Self::key(e, mode, bw, bh, cell_px, colors);
            match done.get(&key) {
                None => app.ui.put(y + bh / 2, x + 2, "…", dim, None),
                Some(Err(_)) => app.ui.put(y + bh / 2, x + 2, "can't show", dim, None),
                Some(Ok(pic)) => {
                    let px = x + 1 + ((bw - pic.size.0) / 2).max(0);
                    let py = y + 1 + ((bh - pic.size.1) / 2).max(0);
                    if let Some(cells) = &pic.cells {
                        app.ui.draw_cells(py, px, cells);
                    } else if let Some(payload) = &pic.payload {
                        app.ui.overlays.push(Overlay { mode: mode.to_string(), rect: (py, px, pic.size.0, pic.size.1), payload: payload.clone(), key });
                    }
                }
            }
        }
        let hints = " arrows / hjkl move   Enter view / play   g/G first/last   q back";
        app.ui.bar(h - 1, hints, "status");
        app.ui.present();
    }

    fn tile_at(&self, app: &App, y: i32, x: i32) -> Option<usize> {
        let (across, down, _, _) = Self::layout(app);
        let (_, w) = app.ui.size();
        let tw = w / across as i32;
        if y < 1 || tw <= 0 {
            return None;
        }
        let (row, col) = (((y - 1) / TILE_ROWS) as usize, (x / tw) as usize);
        if row >= down || col >= across {
            return None;
        }
        let i = (self.top_row + row) * across + col;
        (i < self.pics.len()).then_some(i)
    }
}

/// Show the folder's pictures as a grid; returns with the chosen one selected.
pub fn show(app: &mut App) {
    let pics: Entries = app.pane().entries.iter().filter(|e| in_grid(e)).cloned().collect();
    if pics.is_empty() {
        app.files_info("No pictures or videos in this folder");
        return;
    }
    if app.picture_mode().is_none() {
        app.files_error("This terminal can't show pictures");
        return;
    }
    let cur = app.current().map(|c| c.path.clone());
    let index = cur.and_then(|p| pics.iter().position(|e| e.path == p)).unwrap_or(0);
    let mut g = Grid { pics, index, top_row: 0, pool: Pool::new(app.ui.term.waker()) };
    app.ui.hide_graphics();
    app.ui.clear();
    let mut last = (usize::MAX, (0, 0));
    loop {
        let size = app.ui.size();
        if (g.top_row, size) != last {
            g.scroll_to_selection(app);
            g.queue_thumbnails(app);
            last = (g.top_row, size);
        }
        g.draw(app);
        let wait = if g.pool.busy() { Some(100) } else { None };
        let Some(ev) = app.ui.read_key(wait, false) else { continue };
        let (across, down, _, _) = Grid::layout(app);
        let n = g.pics.len();
        match ev {
            Event::Resize => {
                app.ui.clear();
                app.ui.invalidate_graphics();
            }
            Event::Mouse(m) => match m.kind {
                MouseKind::WheelUp => g.index = g.index.saturating_sub(across),
                MouseKind::WheelDown => g.index = (g.index + across).min(n - 1),
                MouseKind::Back => break,
                MouseKind::Click | MouseKind::Double => {
                    if let Some(i) = g.tile_at(app, m.y, m.x) {
                        g.index = i;
                        if m.kind == MouseKind::Double {
                            open(app, &mut g);
                        }
                    }
                }
                _ => {}
            },
            Event::Key { name, .. } => {
                let own = app.cfg.keymap.action(&name).map(|s| s.to_string());
                match name.as_str() {
                    "right" | "l" => g.index = (g.index + 1).min(n - 1),
                    "left" | "h" => g.index = g.index.saturating_sub(1),
                    "down" | "j" => g.index = (g.index + across).min(n - 1),
                    "up" | "k" => g.index = g.index.saturating_sub(across),
                    "pgdn" | "space" => g.index = (g.index + across * down).min(n - 1),
                    "pgup" | "b" => g.index = g.index.saturating_sub(across * down),
                    "g" | "home" => g.index = 0,
                    "G" | "end" => g.index = n - 1,
                    "enter" => open(app, &mut g),
                    "q" | "Q" | "esc" => break,
                    _ if own.as_deref() == Some("quit") => break,
                    _ => {}
                }
            }
        }
    }
    let name = g.pics[g.index].name.clone();
    app.ui.hide_graphics();
    app.ui.clear();
    app.ui.invalidate_graphics();
    app.load(Some(name), false);
}

/// The full-screen viewer (or the player for a video), then back to the grid
/// on the picture it ended on.
fn open(app: &mut App, g: &mut Grid) {
    let e: Arc<Entry> = g.pics[g.index].clone();
    app.ui.hide_graphics();
    if crate::media::is_video(&e.name) {
        crate::player::play(app, &e);
        app.ui.hide_graphics();
        app.ui.clear();
        app.ui.invalidate_graphics();
        return;
    }
    app.view_picture(&e);
    if let Some(cur) = app.current() {
        if let Some(i) = g.pics.iter().position(|p| p.path == cur.path) {
            g.index = i;
        }
    }
    app.ui.hide_graphics();
    app.ui.clear();
    app.ui.invalidate_graphics();
}
