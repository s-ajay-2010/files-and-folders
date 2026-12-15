//! The Files tab: folder list(s) on the left, preview on the right, and every
//! action on files (navigation, create/rename/copy/paste/trash, archives,
//! bookmarks, find …).
//!
//! Per-folder state lives in pane::Pane; everything here is a method of App
//! so it can use the UI, the config and the files state together.

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use crate::app::{App, Handled, Msg};
use crate::archives::{create_format, is_archive, open_archive, MemberCache};
use crate::bookmarks::Bookmarks;
use crate::dirsize::DirSizer;
use crate::fs::{human_size, sort_label, DirCache, Entries, Entry, SORT_CHOICES, SORT_MODES};
use crate::gitstatus::{GitTracker, RepoStatus};
use crate::images::{is_image, Loaded, Loader};
use crate::jobs::JobManager;
use crate::keys::display_key;
use crate::pane::{Location, Pane};
use crate::screen::{Style, A_BOLD, A_UNDERLINE};
use crate::term::{Mouse, MouseKind};
use crate::trash;
use crate::ui::{popup_list, repaint_behind, Line};
use crate::util::{basename, dirname, join, ljust, short};

pub const HOVER_SELECT_DELAY: f64 = 0.15;
pub const PREVIEW_BYTES: usize = 256 * 1024;
pub const PREVIEW_LINES: usize = 3000;
/// Makes a text preview of at most n lines (n: what's on screen first, then more).
type LinesBuilder = Arc<dyn Fn(usize) -> Loaded + Send + Sync>;
/// Seconds on a video before its player decoder is started (not for every
/// video scrolled past).
const WARM_DELAY: f64 = 0.35;
const ARCHIVE_TYPES: &str = ".zip  .tar.gz  .tar.xz  .tar.zst  .tar";

pub type UndoFn = Box<dyn FnOnce() -> Result<(), String>>;

/// Where a picture in the preview comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    File,
    PdfPage(usize),
    Media,
}

pub struct Files {
    pub panes: Vec<Pane>,
    pub active: usize,
    pub loader: Loader,
    pub member_cache: Arc<MemberCache>,
    pub dircache: DirCache,
    pub rendered: bool, // Markdown/JSON/CSV rendered (true) or raw
    pub preview_scroll: usize,
    preview_for: String,
    prefetched_for: String, // cursor entry + preview size the prefetch queue was made for
    last_command: String,   // Open with… → A command: offered again next time
    /// the player's decoder, started early for the selected video (key, reader)
    warm_player: Option<(String, crate::media::FrameReader)>,
    /// the selected video and since when: warm up after WARM_DELAY on it
    warm_want: Option<(Arc<Entry>, crate::media::MediaInfo, Instant)>,
    pub preview_total: usize,
    pub preview_rows: usize,
    hover_selected: bool,
    pub git: GitTracker,
    pub sizer: DirSizer,
    sizes_seen: u64,
    pub clipboard: Entries,
    pub clip_op: String,
    pub jobs: JobManager,
    pub undo: Vec<(String, UndoFn)>,
    pub bookmarks: Bookmarks,
    pub msg: Msg,
    sort_span: Option<(i32, i32, i32)>,
    ls_colours: Option<Vec<(String, String)>>,
    dir_preview: Option<(String, Vec<Line>)>,
}

impl Files {
    pub fn new(ui: &crate::ui::Ui, cfg: &crate::config::Config, start: &str) -> Files {
        let waker = Some(ui.waker());
        let mut jobs = JobManager::new();
        jobs.on_done = waker;
        crate::markdown::use_nerd_font(cfg.icons_on());
        Files {
            panes: vec![Pane::new(start, cfg.show_hidden, &cfg.sort, cfg.sort_reverse)],
            active: 0,
            loader: Loader::new(waker),
            member_cache: Arc::new(MemberCache::new()),
            dircache: DirCache::new(),
            rendered: cfg.render_previews,
            preview_scroll: 0,
            preview_for: String::new(),
            prefetched_for: String::new(),
            last_command: String::new(),
            warm_player: None,
            warm_want: None,
            preview_total: 0,
            preview_rows: 1,
            hover_selected: false,
            git: GitTracker::new(waker),
            sizer: DirSizer::new(waker),
            sizes_seen: 0,
            clipboard: Vec::new(),
            clip_op: String::new(),
            jobs,
            undo: Vec::new(),
            bookmarks: Bookmarks::load(),
            msg: Msg::default(),
            sort_span: None,
            ls_colours: None,
            dir_preview: None,
        }
    }
}

fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

impl App {
    // ---------- panes ----------
    pub fn pane(&self) -> &Pane {
        &self.files.panes[self.files.active]
    }

    pub fn pane_mut(&mut self) -> &mut Pane {
        let i = self.files.active;
        &mut self.files.panes[i]
    }

    pub fn list_height(&self) -> usize {
        (self.ui.size().0 - 3).max(1) as usize
    }

    pub fn current(&self) -> Option<Arc<Entry>> {
        self.pane().current()
    }

    pub fn clamp(&mut self) {
        let lh = self.list_height();
        self.pane_mut().clamp(lh);
    }

    pub fn files_error(&mut self, text: impl Into<String>) {
        self.files.msg = Msg { text: text.into(), error: true };
    }

    pub fn files_info(&mut self, text: impl Into<String>) {
        self.files.msg = Msg { text: text.into(), error: false };
    }

    /// Fill a pane's list. fresh: re-read the folder even if a cached listing is valid.
    pub fn load_pane(&mut self, i: usize, select: Option<String>, fresh: bool) {
        let lh = self.list_height();
        let f = &mut self.files;
        let pane = &mut f.panes[i];
        let mode = SORT_MODES[pane.sort_mode];
        let entries = if let Some(loc) = pane.stack.last() {
            let members: Entries = loc
                .archive
                .children(&loc.prefix)
                .into_iter()
                .map(|m| Arc::new(Entry::archive_member(loc.archive.clone(), m, f.member_cache.clone())))
                .collect();
            crate::fs::arrange(&members, pane.show_hidden, &pane.filter, mode, pane.sort_reverse)
        } else {
            let everything = match f.dircache.get(&pane.cwd, fresh) {
                Ok(e) => e,
                Err(e) => {
                    f.msg = Msg { text: e, error: true };
                    Vec::new()
                }
            };
            let mut entries = crate::fs::arrange(&everything, pane.show_hidden, &pane.filter, mode, pane.sort_reverse);
            if mode == "size" {
                // folders sort by their contents' size once it's known
                let folders: Vec<(String, f64)> = entries.iter().filter(|e| e.is_dir).map(|e| (e.path.clone(), e.mtime())).collect();
                f.sizer.request(folders);
                for e in entries.iter().filter(|e| e.is_dir) {
                    // an earlier run's total sorts at once; the new one re-sorts when it arrives
                    e.set_size(f.sizer.size_or_estimate(&e.path, e.mtime()).unwrap_or(0));
                }
                entries = crate::fs::arrange(&entries, true, "", "size", pane.sort_reverse);
            }
            if fresh {
                f.git.invalidate(); // files changed: git marks too
            }
            entries
        };
        let pane = &mut f.panes[i];
        pane.entries = entries;
        let paths: std::collections::HashSet<String> = pane.entries.iter().map(|e| e.path.clone()).collect();
        pane.marked.retain(|p| paths.contains(p));
        pane.select(select.as_deref());
        pane.clamp(lh);
    }

    pub fn load(&mut self, select: Option<String>, fresh: bool) {
        let i = self.files.active;
        self.load_pane(i, select, fresh);
    }

    pub fn reload_keep_pane(&mut self, i: usize, fresh: bool) {
        let cur = self.files.panes[i].current().map(|e| e.name.clone());
        self.load_pane(i, cur, fresh);
    }

    pub fn reload_keep(&mut self) {
        let i = self.files.active;
        self.reload_keep_pane(i, false);
    }

    pub fn chdir(&mut self, path: &str, select: Option<String>, record: bool) -> bool {
        let path = crate::util::abspath(path);
        if !Path::new(&path).is_dir() {
            self.files_error(format!("Not a directory: {path}"));
            return false;
        }
        let c = std::ffi::CString::new(path.as_bytes()).unwrap_or_default();
        if unsafe { libc::access(c.as_ptr(), libc::R_OK | libc::X_OK) } != 0 {
            self.files_error(format!("Permission denied: {path}"));
            return false;
        }
        let pane = self.pane_mut();
        pane.remember_here();
        if record && pane.stack.is_empty() && path != pane.cwd {
            let old = pane.cwd.clone();
            pane.back.push(old);
            pane.forward.clear();
        }
        pane.stack.clear(); // going to a real folder leaves any archive
        pane.cwd = path.clone();
        pane.reset_view();
        self.load(select, false);
        self.visited(&path);
        true
    }

    pub fn visited(&mut self, path: &str) {
        self.files.bookmarks.visit(path);
        if self.cfg.zoxide && crate::util::which("zoxide").is_some() {
            // tell zoxide, so `cd` in fish ranks folders you browse in fx too
            let _ = crate::util::spawn_detached(&["zoxide".into(), "add".into(), "--".into(), path.into()], None);
        }
    }

    pub fn enter_archive(&mut self, entry: &Arc<Entry>) {
        self.ui.message("opening archive…", false);
        self.ui.refresh();
        let opened = entry.local_path().and_then(|p| open_archive(&p));
        let archive = match opened {
            Ok(a) => Arc::new(a),
            Err(e) => {
                self.files_error(format!("Cannot open {}: {e}", entry.name));
                return;
            }
        };
        let display = if entry.in_archive() { format!("{}/{}", self.pane().location_display(), entry.name) } else { join(&self.pane().cwd, &entry.name) };
        let pane = self.pane_mut();
        pane.remember_here();
        pane.stack.push(Location { archive: archive.clone(), display, prefix: String::new(), select: entry.name.clone() });
        pane.reset_view();
        self.load(None, false);
        let (count, total) = archive.summary();
        self.files_info(format!(
            "Inside {} archive: {count} file{}, {} (read-only; copy files out with y and p)",
            archive.kind,
            plural(count),
            human_size(total)
        ));
    }

    pub fn set_prefix(&mut self, prefix: &str, select: Option<String>) {
        let pane = self.pane_mut();
        pane.remember_here();
        if let Some(loc) = pane.stack.last_mut() {
            loc.prefix = prefix.to_string();
        }
        pane.reset_view();
        self.load(select, false);
    }

    pub fn leave_archive(&mut self) {
        let pane = self.pane_mut();
        pane.remember_here();
        let loc = pane.stack.pop();
        pane.reset_view();
        self.load(loc.map(|l| l.select), false);
    }

    fn read_only(&mut self, what: &str) -> bool {
        if self.pane().loc().is_some() {
            self.files_error(format!("Can't {what} inside an archive: it's read-only. Copy files out with y, then p."));
            return true;
        }
        false
    }

    // ---------- background work ----------
    pub fn files_busy(&self) -> bool {
        self.files.loader.busy() || self.files.jobs.busy() || self.files.git.busy() || self.files.sizer.busy() || self.files.warm_want.is_some()
    }

    /// The reader started early for this video, if it matches what the player needs.
    pub fn take_warm_player(&mut self, key: &str) -> Option<crate::media::FrameReader> {
        match self.files.warm_player.take() {
            Some((k, r)) if k == key => Some(r),
            other => {
                self.files.warm_player = other;
                None
            }
        }
    }

    /// The selection is (or isn't) this video: wait, then start its decoder.
    fn want_warm(&mut self, e: Option<(&Arc<Entry>, &crate::media::MediaInfo)>) {
        let same = |p: &str, fx: &Files| {
            fx.warm_want.as_ref().is_some_and(|(w, _, _)| w.path == p) || fx.warm_player.as_ref().is_some_and(|(k, _)| k.split('\0').next() == Some(p))
        };
        match e {
            Some((e, mi)) if mi.has_video && !mi.has_cover => {
                if !same(&e.path, &self.files) {
                    self.drop_warm_player();
                    self.files.warm_want = Some((e.clone(), mi.clone(), Instant::now()));
                }
            }
            _ => {
                self.files.warm_want = None;
                self.drop_warm_player();
            }
        }
    }

    fn drop_warm_player(&mut self) {
        if let Some((_, r)) = self.files.warm_player.take() {
            std::thread::spawn(move || r.stop()); // never make the interface wait for ffmpeg to exit
        }
    }

    pub fn files_progress(&self) -> (u64, u64, u64, usize) {
        (self.files.loader.version(), self.files.git.version(), self.files.sizer.finished(), self.files.jobs.jobs.len())
    }

    /// True while a hover animation (or hover-select wait) needs frames.
    pub fn files_animating(&mut self) -> bool {
        if self.ui.hover.animating() {
            return true;
        }
        let on_row = self.ui.hover.target_kind() == Some("list");
        on_row && self.cfg.hover_selects && !self.files.hover_selected
    }

    /// Per frame: start the selected video's decoder after WARM_DELAY; with
    /// hover-select on, resting on a row selects it.
    pub fn files_tick(&mut self) {
        if let Some((e, mi, since)) = &self.files.warm_want {
            if since.elapsed().as_secs_f64() >= WARM_DELAY {
                let (e, mi) = (e.clone(), mi.clone());
                self.files.warm_want = None;
                if self.current().is_some_and(|c| c.path == e.path) {
                    self.files.warm_player = crate::player::warm_reader(self, &e, &mi);
                }
            }
        }
        let hover = &self.ui.hover;
        if hover.target_kind() == Some("list") && self.cfg.hover_selects && !self.files.hover_selected
            && hover.since.elapsed().as_secs_f64() >= HOVER_SELECT_DELAY
        {
            let parts: Vec<usize> = hover.target.as_deref().unwrap_or("").split(':').skip(1).filter_map(|s| s.parse().ok()).collect();
            if let [pi, y] = parts[..] {
                if pi < self.files.panes.len() {
                    let pane = &mut self.files.panes[pi];
                    let row = pane.top + y - 1;
                    if row < pane.entries.len() {
                        self.files.active = pi;
                        pane.cursor = row;
                    }
                }
            }
            self.files.hover_selected = true;
        }
    }

    fn set_list_hover(&mut self, target: Option<(usize, i32)>) {
        let before = self.ui.hover.target.clone();
        self.ui.hover.set(target.map(|(p, y)| format!("list:{p}:{y}")));
        if self.ui.hover.target != before {
            self.files.hover_selected = false;
        }
    }

    // ---------- small helpers for drawing ----------
    fn icon(&self, e: &Entry) -> String {
        if !self.cfg.icons_on() {
            return String::new();
        }
        format!("{} ", crate::icons::icon_for(e))
    }

    /// How to draw an entry's name: LS_COLORS when set (and on), else the theme.
    fn entry_style(&mut self, e: &Entry, role: &str) -> Style {
        let base = self.ui.style(role);
        if role == "marked" || !self.cfg.ls_colors || (e.in_archive() && !e.is_dir) {
            return base;
        }
        if self.files.ls_colours.is_none() {
            self.files.ls_colours = Some(self.cfg.shell.ls_colors());
        }
        let colours = self.files.ls_colours.as_ref().unwrap();
        match crate::fishenv::ls_colour_for(colours, e) {
            Some(spec) => self.ui.painter.spec_style(&spec, base),
            None => base,
        }
    }

    pub fn size_label(&self, e: &Entry) -> String {
        if !e.is_dir {
            return human_size(e.size());
        }
        if e.in_archive() {
            return String::new();
        }
        match self.files.sizer.size(&e.path, e.mtime()) {
            Some(total) => human_size(total),
            None => match self.files.sizer.estimate(&e.path, e.mtime()) {
                // measured by an earlier run: may be out of date until measured again
                Some(total) => format!("≈{}", human_size(total)),
                None if self.files.sizer.queued(&e.path) => "…".into(),
                None => String::new(),
            },
        }
    }

    fn repo_status(&mut self, folder: &str) -> Option<Arc<RepoStatus>> {
        if !self.cfg.git_status {
            return None;
        }
        self.files.git.lookup(folder)
    }

    pub fn git_state(&mut self, e: &Entry) -> Option<&'static str> {
        if e.in_archive() {
            return None;
        }
        let repo = self.repo_status(&dirname(&e.path))?;
        repo.state_of(&e.path, e.is_dir)
    }

    // ---------- drawing ----------
    /// [(pane index, x, width)] for the lists, and the preview's x (or None).
    fn layout(&self) -> (Vec<(usize, i32, i32)>, Option<i32>) {
        let w = self.ui.size().1;
        if self.files.panes.len() == 2 {
            let half = w / 2;
            return (vec![(0, 0, half), (1, half + 1, w - half - 1)], None);
        }
        let list_w = if w < 60 { w } else { 30.max(w * 45 / 100) };
        (vec![(0, 0, list_w)], if list_w < w { Some(list_w) } else { None })
    }

    pub fn draw_files(&mut self) {
        let (h, w) = self.ui.size();
        self.poll_jobs(0.0);
        let finished = self.files.sizer.finished();
        if finished != self.files.sizes_seen {
            // new folder sizes: re-sort if sorting by size
            self.files.sizes_seen = finished;
            for i in 0..self.files.panes.len() {
                if self.files.panes[i].sort_name() == "size" {
                    self.reload_keep_pane(i, false);
                }
            }
        }
        let lh = self.list_height();
        let (lists, preview_x) = self.layout();
        let single = self.files.panes.len() == 1;
        for &(i, x, width) in &lists {
            let active = i == self.files.active || single;
            self.draw_pane(i, x, width, lh, active);
        }
        if lists.len() == 2 {
            let st = self.ui.style("border");
            for y in 1..=lh as i32 {
                self.ui.put(y, lists[1].1 - 1, "│", st, None);
            }
        }
        if let Some(px) = preview_x {
            self.draw_preview(px, w, lh as i32);
        }
        self.draw_status(h, w);
        self.draw_message();
    }

    fn draw_pane(&mut self, pi: usize, x0: i32, width: i32, lh: usize, active: bool) {
        let lhu = lh;
        self.files.panes[pi].clamp(lhu);
        let pane = &self.files.panes[pi];
        if pane.entries.is_empty() {
            let text = if pane.filter.is_empty() { "(empty)" } else { "(no matches)" };
            let st = self.ui.style("dim");
            self.ui.put(1, x0 + 1, text, st, None);
        }
        let rows: Vec<(usize, Arc<Entry>)> = (0..lh).filter_map(|r| pane.entries.get(pane.top + r).map(|e| (r, e.clone()))).collect();
        let (cursor, top) = (pane.cursor, pane.top);
        for (row, e) in rows {
            let i = top + row;
            let y = 1 + row as i32;
            let marked = self.files.panes[pi].marked.contains(&e.path);
            let mark = if marked { "*" } else { " " };
            let suffix = if e.is_dir { "/" } else if e.is_link { "@" } else { "" };
            let mut name = format!("{}{}{}", self.icon(&e), e.name, suffix);
            let size = self.size_label(&e);
            let avail = (width - 3 - size.chars().count() as i32 - 1).max(1) as usize;
            if name.chars().count() > avail {
                name = format!("{}…", crate::util::cut(&name, avail.saturating_sub(1).max(1)));
            }
            let role = self.files.panes[pi].entry_role(&e);
            let style = self.entry_style(&e, role);
            let badge = self.git_state(&e).and_then(crate::gitstatus::mark);
            let target = format!("list:{pi}:{y}");
            let hover = self.ui.hover.frame(&target);
            if i == cursor {
                let line = format!("{mark} {} {size}", ljust(&name, avail));
                // the inactive pane in dual mode only underlines its cursor row
                let st = if active { self.ui.painter.cursor(style) } else { style.with(A_UNDERLINE) };
                self.ui.put(y, x0, &ljust(&line, (width - 1).max(0) as usize), st, Some(width - 1));
            } else if hover.is_some_and(|h| h.1) {
                let over = self.ui.painter.hover_style(if marked { "marked" } else { role });
                let line = format!("{mark} {} {size}", ljust(&name, avail));
                self.ui.put(y, x0, &ljust(&line, (width - 1).max(0) as usize), over, Some(width - 1));
            } else {
                self.ui.put(y, x0, &format!("{mark} {name}"), style, Some(width - 1));
                let dim = self.ui.style("dim");
                self.ui.put(y, x0 + width - 1 - size.chars().count() as i32, &size, dim, None);
            }
            if let Some((text, role)) = badge {
                let st = self.ui.style(role);
                self.ui.put(y, x0 + 1, text, st, None); // one character after the mark column
            }
            if let Some((glyph, _)) = hover {
                if !marked {
                    let st = self.ui.style("hover_accent").with(A_BOLD);
                    self.ui.put(y, x0, glyph, st, None); // the animated bar, in the mark column
                }
            }
        }
    }

    fn draw_preview(&mut self, list_w: i32, w: i32, lh: i32) {
        let px = list_w + 1;
        let border = self.ui.style("border");
        for y in 1..=lh {
            self.ui.put(y, list_w, "│", border, None);
        }
        let Some(cur) = self.current() else { return };
        let cols = w - px - 1;
        self.draw_preview_of(&cur, px, cols, lh);
        // after this file's own request, so the neighbours never get in its way
        let sig = format!("{}\0{cols}\0{lh}\0{}\0{}", cur.path, self.files.rendered, self.ui.painter.name);
        if sig != self.files.prefetched_for {
            self.files.prefetched_for = sig;
            self.prefetch_around(cols, lh);
        }
    }

    fn draw_preview_of(&mut self, cur: &Arc<Entry>, px: i32, cols: i32, lh: i32) {
        let cur = cur.clone();
        if cur.is_dir || cur.in_archive() || !crate::media::is_media(&cur.name) {
            self.want_warm(None);
        }
        if self.can_show_picture(&cur) {
            self.draw_picture(&cur, (1, px, cols, lh), false, Source::File);
        } else if !cur.is_dir && crate::pdf::is_pdf(&cur.name) {
            crate::pdfview::draw_preview(self, &cur, 1, px, cols, lh);
        } else if !cur.is_dir && crate::media::is_media(&cur.name) {
            self.draw_media_preview(&cur, 1, px, cols, lh);
        } else if !cur.is_dir && is_archive(&cur.name) {
            let key = format!("archive\0{}\0{}\0{lh}", cur.path, cur.mtime());
            let e = cur.clone();
            let h = lh as usize;
            self.draw_lines(&key, move || match e.local_path().and_then(|p| open_archive(&p)) {
                Ok(a) => Loaded::lines(crate::preview::archive_lines(&a, h)),
                Err(err) => Loaded::error(err),
            }, 1, px, cols, lh);
        } else if cur.in_archive() && cur.is_dir {
            let m = cur.member.as_ref().unwrap();
            let mut kids: Vec<(bool, String)> = m.archive.children(&m.name).iter().map(|k| (k.is_dir, basename(&k.name))).collect();
            kids.sort_by_key(|a| (!a.0, a.1.to_lowercase()));
            let lines: Vec<(String, &str)> = if kids.is_empty() {
                vec![("(empty)".into(), "dim")]
            } else {
                kids.iter().take(lh as usize).map(|(d, n)| (format!("{n}{}", if *d { "/" } else { "" }), if *d { "dir" } else { "text" })).collect()
            };
            for (row, (text, role)) in lines.iter().enumerate() {
                let st = self.ui.style(role);
                self.ui.put(1 + row as i32, px, text, st, Some(cols));
            }
        } else if cur.in_archive() || (!cur.is_dir && !cur.broken() && cur.is_regular()) {
            let (key, build) = self.text_job(&cur, cols);
            self.draw_scrolled(&cur, &key, build, (1, px, cols, lh));
        } else {
            let depth = self.cfg.tree_depth;
            let key = format!("{}\0{}\0{lh}\0{}\0{depth}", cur.path, cur.mtime(), self.pane().show_hidden);
            if self.files.dir_preview.as_ref().map(|(k, _)| k != &key).unwrap_or(true) {
                let lines = crate::preview::build_preview(&cur, lh as usize, self.pane().show_hidden, depth);
                self.files.dir_preview = Some((key, lines));
            }
            let lines = self.files.dir_preview.as_ref().unwrap().1.clone();
            for (row, line) in lines.iter().enumerate() {
                self.ui.put_row(1 + row as i32, px, line, cols);
            }
        }
    }

    /// The loader key and a builder (taking how many lines to make) for a text preview.
    fn text_job(&self, e: &Arc<Entry>, cols: i32) -> (String, LinesBuilder) {
        let (hl, rendered) = (self.cfg.highlight, self.files.rendered);
        let key = format!("text\0{}\0{}\0{hl}\0{cols}\0{rendered}", e.path, e.mtime());
        let e = e.clone();
        let build = Arc::new(move |n: usize| match e.head(PREVIEW_BYTES) {
            Ok(data) => Loaded::lines(crate::preview::rich_preview(&data, e.size(), &e.name, n, hl, cols as usize, rendered)),
            Err(err) => Loaded::lines(vec![vec![(err, "error".into())]]),
        });
        (key, build)
    }

    fn media_info_job(e: &Arc<Entry>) -> (String, crate::images::Build) {
        let key = format!("media-info\0{}\0{}", e.path, e.mtime());
        let ent = e.clone();
        let job = move || match ent.local_path().and_then(|p| crate::media::probe(&p)) {
            Ok(mi) => Loaded { media: Some(mi), ..Default::default() },
            Err(err) => Loaded::error(err),
        };
        (key, Box::new(job))
    }

    /// Build the previews of the entries around the cursor while idle, so
    /// moving to them shows a finished preview (pictures, video frames, text).
    fn prefetch_around(&mut self, cols: i32, lh: i32) {
        let pane = self.pane();
        let n = pane.entries.len();
        if n == 0 {
            return;
        }
        let c = pane.cursor;
        let mut around: Vec<Arc<Entry>> = Vec::new();
        for i in [c + 1, c.wrapping_sub(1), c + 2] {
            if i < n {
                around.push(pane.entries[i].clone());
            }
        }
        let mut jobs: Vec<(String, crate::images::Build)> = Vec::new();
        for e in around {
            if e.is_dir || e.broken() || e.in_archive() || !e.is_regular() {
                continue;
            }
            if self.can_show_picture(&e) {
                jobs.extend(self.picture_job(&e, cols, lh, Source::File));
            } else if crate::pdf::is_pdf(&e.name) || is_archive(&e.name) {
                continue; // their previews are cheap or have their own caches
            } else if crate::media::is_media(&e.name) {
                jobs.push(Self::media_info_job(&e));
                if self.cfg.image_previews && self.picture_mode().is_some() {
                    jobs.extend(self.picture_job(&e, cols, lh, Source::Media));
                }
            } else {
                let (key, build) = self.text_job(&e, cols);
                let rows = lh.max(1) as usize * 2; // the same first part draw_scrolled asks for
                jobs.push((format!("{key}\0quick"), Box::new(move || build(rows))));
            }
        }
        self.files.loader.prefetch(jobs);
    }

    fn draw_media_preview(&mut self, e: &Arc<Entry>, y: i32, x: i32, cols: i32, rows: i32) {
        let (key, job) = Self::media_info_job(e);
        let info = self.files.loader.request(&key, job);
        let Some(info) = info else {
            let st = self.ui.style("dim");
            self.ui.put(y, x, "reading…", st, Some(cols));
            return;
        };
        if let Some(mi) = &info.media {
            self.want_warm(Some((e, mi)));
            if mi.has_video && self.cfg.image_previews && self.picture_mode().is_some() {
                self.draw_picture(e, (y, x, cols, rows), false, Source::Media);
                return;
            }
        }
        let lines = match (&info.error, &info.media) {
            (Some(err), _) => vec![(format!("no preview: {err}"), "dim")],
            (None, Some(mi)) => media_lines(mi),
            _ => vec![],
        };
        for (row, (text, role)) in lines.iter().take(rows as usize).enumerate() {
            let st = self.ui.style(role);
            self.ui.put(y + row as i32, x, text, st, Some(cols));
        }
    }

    /// A text preview that can scroll; the last row says where you are and,
    /// for Markdown/JSON/CSV, whether it's rendered or raw.
    /// A scrollable text preview. The lines on screen are built first (fast,
    /// even for slow highlighting), then the rest of the file in the background.
    fn draw_scrolled(&mut self, e: &Entry, key: &str, build: LinesBuilder, area: crate::ui::Rect) {
        let (y, x, cols, rows) = area;
        if e.path != self.files.preview_for {
            self.files.preview_for = e.path.clone();
            self.files.preview_scroll = 0;
        }
        let quick_key = format!("{key}\0quick");
        let quick_n = rows.max(1) as usize * 2;
        let mut partial = false;
        let result = match self.files.loader.peek(key) {
            Some(full) => Some(full),
            None => match self.files.loader.peek(&quick_key) {
                Some(q) if q.lines.len() < quick_n || q.error.is_some() => Some(q), // that was the whole file
                Some(q) => {
                    partial = true;
                    let b = build.clone();
                    self.files.loader.request(key, move || b(PREVIEW_LINES)).or(Some(q))
                }
                None => {
                    let b = build.clone();
                    self.files.loader.request(&quick_key, move || b(quick_n))
                }
            },
        };
        let Some(result) = result else {
            let st = self.ui.style("dim");
            self.ui.put(y, x, "reading…", st, Some(cols));
            return;
        };
        let partial = partial && result.lines.len() <= quick_n;
        let lines: Vec<Line> = match &result.error {
            Some(err) => vec![vec![(format!("no preview: {err}"), "dim".into())]],
            None => result.lines.clone(),
        };
        let kind = crate::highlight::rendered_kind(&e.name);
        let status = lines.len() > rows as usize || kind.is_some();
        let body = if status { rows - 1 } else { rows }.max(0) as usize;
        self.files.preview_total = lines.len();
        self.files.preview_rows = body;
        let max_scroll = lines.len().saturating_sub(body);
        self.files.preview_scroll = self.files.preview_scroll.min(max_scroll);
        let start = self.files.preview_scroll;
        for (row, line) in lines.iter().skip(start).take(body).enumerate() {
            self.ui.put_row(y + row as i32, x, line, cols);
        }
        if status {
            let mut left = String::new();
            if let Some(k) = kind {
                let keys = self.cfg.keymap.keys_for("toggle_render");
                let (now, other) = if self.files.rendered { ("rendered", "raw") } else { ("raw", "rendered") };
                left = format!("{k} · {now}");
                if let Some(k0) = keys.first() {
                    left += &format!(" ({}: {other})", display_key(k0));
                }
            }
            let mut right = String::new();
            if lines.len() > body {
                let end = lines.len().min(start + body);
                let more = if partial || lines.len() >= PREVIEW_LINES { "+" } else { "" };
                right = format!("{}–{end} of {}{more}", start + 1, lines.len());
            }
            let gap = (cols as usize).saturating_sub(left.chars().count() + right.chars().count()).max(1);
            let text = crate::util::cut(&format!("{left}{}{right}", " ".repeat(gap)), cols as usize);
            let st = self.ui.style("dim");
            self.ui.put(y + rows - 1, x, &text, st, None);
        }
    }

    /// Text built in the background (archive listings).
    fn draw_lines(&mut self, key: &str, build: impl FnOnce() -> Loaded + Send + 'static, y: i32, x: i32, cols: i32, rows: i32) {
        let Some(result) = self.files.loader.request(key, build) else {
            let st = self.ui.style("dim");
            self.ui.put(y, x, "reading…", st, Some(cols));
            return;
        };
        let lines: Vec<Line> = match &result.error {
            Some(err) => vec![vec![(format!("no preview: {err}"), "dim".into())]],
            None => result.lines.clone(),
        };
        for (row, line) in lines.iter().take(rows as usize).enumerate() {
            self.ui.put_row(y + row as i32, x, line, cols);
        }
    }

    // ---------- pictures ----------
    /// The renderer to use: the setting, or the best the terminal supports.
    pub fn picture_mode(&self) -> Option<&'static str> {
        let mode = match self.cfg.image_renderer.as_str() {
            "auto" => self.ui.caps.best(),
            "kitty" => "kitty",
            "iterm" => "iterm",
            "sixel" => "sixel",
            "truecolor" => "truecolor",
            _ => "256",
        };
        if mode == "256" && self.ui.painter.colors() == 0 {
            return None;
        }
        Some(mode)
    }

    pub fn can_show_picture(&self, e: &Entry) -> bool {
        self.cfg.image_previews && !e.is_dir && !e.broken() && is_image(&e.name) && self.picture_mode().is_some()
    }

    /// The loader key and job for a picture preview of e in a cols x rows box.
    fn picture_job(&self, e: &Arc<Entry>, cols: i32, rows: i32, source: Source) -> Option<(String, crate::images::Build)> {
        if cols < 2 || rows < 2 {
            return None;
        }
        let mode = self.picture_mode()?;
        let cell_px = self.ui.caps.cell_px;
        let colors = self.ui.painter.colors();
        let (bw, bh) = (cols, rows - 1);
        let key = format!("pic\0{}\0{}\0{mode}\0{bw}x{bh}\0{cell_px:?}\0{colors}\0{source:?}", e.path, e.mtime());
        let ent = e.clone();
        let src = source.clone();
        let job = move || {
            let path = match ent.local_path() {
                Ok(p) => p,
                Err(err) => return Loaded::error(err),
            };
            let (cw, ch) = cell_px.unwrap_or((8, 16));
            let long_side = (bw as u32 * cw).max(bh as u32 * ch);
            let (pic_path, info) = match src {
                Source::File => (path.clone(), None),
                Source::PdfPage(page) => match crate::pdf::render_page(&path, page, long_side) {
                    Ok(png) => (png, Some(crate::pdfview::info_line(&crate::pdf::info(&path), page))),
                    Err(err) => return Loaded::error(err),
                },
                Source::Media => match crate::media::probe(&path).and_then(|mi| crate::media::thumbnail(&path, &mi, long_side).map(|t| (t, mi))) {
                    Ok((thumb, mi)) => {
                        let kind = if mi.has_cover { "♪ audio" } else { "▶ video" };
                        (thumb, Some(format!("{kind}  ·  {}  ·  Enter to play", mi.summary())))
                    }
                    Err(err) => return Loaded::error(err),
                },
            };
            match crate::graphics::build(&pic_path, mode, bw, bh, cell_px, colors) {
                Ok(mut pic) => {
                    if let Some(i) = info {
                        pic.info = i;
                    }
                    Loaded { picture: Some(pic), ..Default::default() }
                }
                Err(err) => Loaded::error(err),
            }
        };
        Some((key, Box::new(job)))
    }

    /// An info line, then the picture below it (decoded in the background).
    pub fn draw_picture(&mut self, e: &Arc<Entry>, area: crate::ui::Rect, center: bool, source: Source) {
        let (y, x, cols, rows) = area;
        let Some(mode) = self.picture_mode() else { return };
        let Some((key, job)) = self.picture_job(e, cols, rows, source.clone()) else { return };
        let result = self.files.loader.request(&key, job);
        let dim = self.ui.style("dim");
        match result {
            None => self.ui.put(y, x, "loading picture…", dim, Some(cols)),
            Some(r) if r.error.is_some() => {
                self.ui.put(y, x, &format!("no preview: {}", r.error.as_deref().unwrap_or("")), dim, Some(cols));
                self.ui.put(y + 1, x, &human_size(e.size()), dim, Some(cols));
            }
            Some(r) => {
                let pic = r.picture.clone().unwrap();
                let info = if source == Source::File { format!("{}  ·  {}", pic.info, human_size(e.size())) } else { pic.info.clone() };
                let ix = if center { x + ((cols - info.chars().count() as i32) / 2).max(0) } else { x };
                self.ui.put(y, ix, &info, dim, Some(cols));
                let left = if center { x + ((cols - pic.size.0) / 2).max(0) } else { x };
                if let Some(cells) = &pic.cells {
                    self.ui.draw_cells(y + 1, left, cells);
                } else if let Some(payload) = &pic.payload {
                    self.ui.overlays.push(crate::graphics::Overlay {
                        mode: mode.to_string(),
                        rect: (y + 1, left, pic.size.0, pic.size.1),
                        payload: payload.clone(),
                        key,
                    });
                }
            }
        }
    }

    /// Full-screen picture view. ←/→ (or j/k, Space) step through the
    /// pictures in this directory; any other key goes back.
    pub fn view_picture(&mut self, entry: &Arc<Entry>) {
        let pics: Entries = self.pane().entries.iter().filter(|e| !e.is_dir && is_image(&e.name)).cloned().collect();
        let mut index = pics.iter().position(|e| e.path == entry.path).unwrap_or(0);
        loop {
            let pic = pics[index].clone();
            let (busy0, before) = (self.files.loader.busy(), self.files.loader.version());
            self.ui.begin_frame();
            self.ui.erase();
            let (h, w) = self.ui.size();
            self.ui.bar(0, &format!(" {}   ({}/{})", pic.name, index + 1, pics.len()), "header");
            self.draw_picture(&pic, (2, 0, w, h - 3), true, Source::File);
            self.ui.bar(h - 1, " ←/→ previous / next picture    any other key: back", "status");
            self.ui.present();
            let busy = busy0 || self.files.loader.busy() || self.files.loader.version() != before;
            let Some(ev) = self.ui.read_key(if busy { Some(150) } else { None }, false) else { continue };
            let name = ev.name().to_string();
            if name == "resize" || name == "mouse" {
                continue;
            }
            let own = self.cfg.keymap.action(&name).map(|s| s.to_string());
            if ["right", "l", "space", "pgdn"].contains(&name.as_str()) || own.as_deref() == Some("down") {
                index = (index + 1) % pics.len();
            } else if ["left", "h", "backspace", "pgup"].contains(&name.as_str()) || own.as_deref() == Some("up") {
                index = (index + pics.len() - 1) % pics.len();
            } else {
                break;
            }
        }
        let name = pics[index].name.clone();
        self.load(Some(name), false);
    }

    fn draw_status(&mut self, h: i32, w: i32) {
        let cur = self.current();
        let mut left = String::new();
        if let Some(c) = &cur {
            let perms = if c.mode() != 0 { crate::fs::filemode(c.mode()) } else { "?".into() };
            let mtime = if c.mtime() > 0.0 { crate::util::strftime("%Y-%m-%d %H:%M", c.mtime()) } else { String::new() };
            left = format!(" {perms}  {mtime}  {}", self.size_label(c));
        }
        let cwd = self.pane().cwd.clone();
        let repo = if self.pane().loc().is_none() { self.repo_status(&cwd) } else { None };
        if let Some(r) = repo {
            left = format!(" ⎇ {} {left}", r.branch);
        }
        let p = self.pane();
        let n = p.entries.len();
        let mut right = format!(
            "{}/{n}  sort:{}{}",
            if n > 0 { p.cursor + 1 } else { 0 },
            p.sort_name(),
            if p.sort_reverse { "↓" } else { "" }
        );
        if p.show_hidden {
            right += "  +hidden";
        }
        if !self.files.clipboard.is_empty() {
            right += &format!("  clip:{}({})", self.files.clipboard.len(), self.files.clip_op);
        }
        if let Some(loc) = p.loc() {
            right += &format!("  [{}, read-only]", loc.archive.kind);
        }
        let jobs = self.jobs_status();
        if !jobs.is_empty() {
            right = format!("{jobs}  {right}");
        }
        right += &format!("  {} ", self.ui.painter.name);
        let rlen = right.chars().count() as i32;
        let start = (w - rlen).max(0);
        let line = crate::util::cut(&format!("{}{right}", ljust(&left, start as usize)), w as usize);
        self.ui.bar(h - 2, &line, "status");
        // the sort label: clicking it opens the sort menu
        if let Some(at) = right.find("sort:") {
            let at_chars = right[..at].chars().count() as i32;
            let label: String = right[at..].split("  ").next().unwrap_or("").to_string();
            let x0 = start + at_chars;
            let x1 = x0 + label.chars().count() as i32;
            self.files.sort_span = Some((h - 2, x0, x1));
            if x0 < w {
                let st = self.ui.hover_style("sort", "status", None);
                self.ui.put(h - 2, x0, &label, st, Some(w - x0));
                self.ui.hover_bar("sort", h - 2, x0 - 1);
            }
        } else {
            self.files.sort_span = None;
        }
    }

    // ---------- keys ----------
    /// Run the action for the key; tab, help, settings and quit are left to the shell.
    pub fn files_key(&mut self, name: &str) -> Handled {
        let action = self.cfg.keymap.action(name).map(|s| s.to_string());
        let Some(action) = action else { return Handled::NotUsed };
        if action == "quit" && name == "esc" && (!self.pane().filter.is_empty() || !self.pane().marked.is_empty()) {
            // a stray Esc after filtering or marking shouldn't close fx
            self.do_clear();
            self.files_info("Cleared filter and marks; press Esc again to quit");
            return Handled::Used;
        }
        if !self.files_action(&action) {
            return Handled::NotUsed;
        }
        self.clamp();
        Handled::Used
    }

    fn files_action(&mut self, action: &str) -> bool {
        let lh = self.list_height();
        match action {
            "down" => {
                let n = self.pane().entries.len();
                let p = self.pane_mut();
                p.cursor = (p.cursor + 1).min(n.saturating_sub(1));
            }
            "up" => {
                let p = self.pane_mut();
                p.cursor = p.cursor.saturating_sub(1);
            }
            "top" => self.pane_mut().cursor = 0,
            "bottom" => {
                let n = self.pane().entries.len();
                self.pane_mut().cursor = n.saturating_sub(1);
            }
            "page_down" => {
                let n = self.pane().entries.len();
                let p = self.pane_mut();
                p.cursor = (p.cursor + lh).min(n.saturating_sub(1));
            }
            "page_up" => {
                let p = self.pane_mut();
                p.cursor = p.cursor.saturating_sub(lh);
            }
            "open" => self.do_open(),
            "parent" => self.do_parent(),
            "home" => {
                self.chdir(&crate::util::home(), None, true);
            }
            "back" => {
                if !self.go_back() {
                    self.files_info("No earlier folder");
                }
            }
            "forward" => {
                if !self.go_forward() {
                    self.files_info("No later folder");
                }
            }
            "find" => crate::finder::find(self, "name"),
            "grep" => crate::finder::find(self, "grep"),
            "add_bookmark" => self.do_add_bookmark(),
            "bookmarks" => self.do_bookmarks(),
            "jump" => self.do_jump(),
            "filter" => {
                let current = self.pane().filter.clone();
                let f = self.ui.prompt("/", &current);
                self.pane_mut().filter = f.unwrap_or_default();
                self.load(None, false);
            }
            "clear" => self.do_clear(),
            "toggle_hidden" => {
                let p = self.pane_mut();
                p.show_hidden = !p.show_hidden;
                self.reload_keep();
            }
            "view" => {
                if let Some(cur) = self.current() {
                    if !(cur.is_dir && cur.in_archive()) {
                        crate::textview::view(self, &cur); // a folder: its tree
                    }
                }
            }
            "toggle_render" => self.do_toggle_render(),
            "preview_down" => self.scroll_preview(1),
            "preview_up" => self.scroll_preview(-1),
            "preview_page_down" => self.scroll_preview(self.files.preview_rows.saturating_sub(1).max(1) as i64),
            "preview_page_up" => self.scroll_preview(-(self.files.preview_rows.saturating_sub(1).max(1) as i64)),
            "sort_menu" => self.do_sort_menu(),
            "sort" => {
                let p = self.pane_mut();
                p.sort_mode = (p.sort_mode + 1) % SORT_MODES.len();
                self.reload_keep();
                let label = sort_label(self.pane().sort_name(), self.pane().sort_reverse);
                self.files_info(format!("Sorted by {label}"));
            }
            "reverse" => {
                let p = self.pane_mut();
                p.sort_reverse = !p.sort_reverse;
                self.reload_keep();
                let label = sort_label(self.pane().sort_name(), self.pane().sort_reverse);
                self.files_info(format!("Sorted by {label}"));
            }
            "next_theme" => {
                let names = self.cfg.theme_names();
                let i = names.iter().position(|n| *n == self.ui.painter.name).map(|i| i as i64).unwrap_or(-1);
                let next = names[((i + 1) as usize) % names.len()].clone();
                self.set_theme(&next);
            }
            "pick_theme" => self.do_pick_theme(),
            "info" => self.do_info(),
            "dir_sizes" => self.do_dir_sizes(),
            "other_pane" => {
                if self.files.panes.len() == 2 {
                    self.files.active = 1 - self.files.active;
                } else {
                    self.do_toggle_dual();
                    self.files.active = 1;
                }
            }
            "toggle_dual" => self.do_toggle_dual(),
            "mark" => {
                if let Some(cur) = self.current() {
                    let p = self.pane_mut();
                    if !p.marked.remove(&cur.path) {
                        p.marked.insert(cur.path.clone());
                    }
                    self.files_action("down");
                }
            }
            "new_file" => {
                if !self.read_only("create files") {
                    self.create("New file: ", true);
                }
            }
            "new_dir" => {
                if !self.read_only("create folders") {
                    self.create("New directory: ", false);
                }
            }
            "rename" => self.do_rename(),
            "copy" => self.yank("copy"),
            "cut" => {
                if !self.read_only("cut (move) files") {
                    self.yank("cut");
                }
            }
            "paste" => self.do_paste(),
            "delete" => self.do_delete(),
            "delete_forever" => self.do_delete_forever(),
            "undo" => self.do_undo(),
            "compress" => self.do_compress(),
            "jobs" => self.do_jobs(),
            "mark_all" => self.do_mark_all(),
            "invert_marks" => self.do_invert_marks(),
            "paste_link" => self.do_paste_link(),
            "copy_path" => self.do_copy_path(),
            "trash_bin" => self.do_trash_bin(),
            "open_with" => self.do_open_with(),
            "diff" => self.do_diff(),
            "gallery" => crate::gallery::show(self),
            "edit" => {
                if let Some(cur) = self.current() {
                    if !cur.is_dir {
                        if let Some(p) = self.local_copy(&cur) {
                            self.edit(&p);
                        }
                    } else {
                        self.edit(&cur.path);
                    }
                }
            }
            "open_system" => self.do_open_system(),
            "shell" => {
                let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
                self.run_external(&[sh]);
            }
            _ => return false,
        }
        true
    }

    // ---------- actions ----------
    pub fn local_copy(&mut self, e: &Entry) -> Option<String> {
        if !e.in_archive() {
            return Some(e.path.clone());
        }
        match e.local_path() {
            Ok(p) => {
                self.files_info(format!("Opened a read-only temporary copy of {}", e.name));
                Some(p)
            }
            Err(err) => {
                self.files_error(format!("Cannot extract {}: {err}", e.name));
                None
            }
        }
    }

    fn do_open(&mut self) {
        let Some(e) = self.current() else { return };
        if e.is_dir {
            if let Some(m) = &e.member {
                let name = m.name.clone();
                self.set_prefix(&name, None);
            } else {
                self.chdir(&e.path, None, true);
            }
        } else if is_archive(&e.name) {
            self.enter_archive(&e);
        } else if self.can_show_picture(&e) {
            self.view_picture(&e);
        } else if crate::pdf::is_pdf(&e.name) {
            crate::pdfview::view(self, &e);
        } else if crate::media::is_media(&e.name) {
            crate::player::play(self, &e);
        } else if crate::highlight::rendered_kind(&e.name).is_some() {
            crate::textview::view(self, &e); // Markdown, JSON, CSV: read it (e edits)
        } else if let Some(p) = self.local_copy(&e) {
            self.edit(&p);
        }
    }

    pub fn do_parent(&mut self) {
        let loc = self.pane().loc().map(|l| l.prefix.clone());
        match loc {
            Some(prefix) if !prefix.is_empty() => {
                let parent = match prefix.rfind('/') {
                    Some(i) => prefix[..i].to_string(),
                    None => String::new(),
                };
                self.set_prefix(&parent, Some(basename(&prefix)));
            }
            Some(_) => self.leave_archive(),
            None => {
                let cwd = self.pane().cwd.clone();
                let parent = dirname(&cwd);
                if parent != cwd && !parent.is_empty() {
                    self.chdir(&parent, Some(basename(&cwd)), true);
                }
            }
        }
    }

    fn go_back(&mut self) -> bool {
        let Some(target) = self.pane_mut().back.pop() else { return false };
        let cwd = self.pane().cwd.clone();
        self.pane_mut().forward.push(cwd);
        self.chdir(&target, None, false)
    }

    fn go_forward(&mut self) -> bool {
        let Some(target) = self.pane_mut().forward.pop() else { return false };
        let cwd = self.pane().cwd.clone();
        self.pane_mut().back.push(cwd);
        self.chdir(&target, None, false)
    }

    fn do_clear(&mut self) {
        if !self.pane().filter.is_empty() {
            self.pane_mut().filter.clear();
            self.load(None, false);
        }
        self.pane_mut().marked.clear();
    }

    fn scroll_preview(&mut self, step: i64) {
        let limit = self.files.preview_total.saturating_sub(self.files.preview_rows) as i64;
        self.files.preview_scroll = (self.files.preview_scroll as i64 + step).clamp(0, limit.max(0)) as usize;
    }

    fn do_toggle_render(&mut self) {
        self.files.rendered = !self.files.rendered;
        self.files.preview_scroll = 0;
        let kind = self.current().and_then(|c| crate::highlight::rendered_kind(&c.name));
        let what = kind.map(|k| format!("{k} ")).unwrap_or_else(|| "Markdown, JSON and CSV ".into());
        let how = if self.files.rendered { "rendered" } else { "as raw source" };
        self.files_info(format!("{what}now shown {how}"));
    }

    fn do_sort_menu(&mut self) {
        let current = (self.pane().sort_name(), self.pane().sort_reverse);
        let default = (self.cfg.sort.clone(), self.cfg.sort_reverse);
        let mut labels: Vec<String> = SORT_CHOICES
            .iter()
            .map(|(m, r, label)| {
                let dot = if (*m, *r) == current { "● " } else { "  " };
                let def = if *m == default.0 && *r == default.1 { "  (default)" } else { "" };
                format!("{dot}{label}{def}")
            })
            .collect();
        labels.push("  ★ Make the current order the default".into());
        let start = SORT_CHOICES.iter().position(|(m, r, _)| (*m, *r) == current).unwrap_or(0);
        let Some(i) = popup_list(self, "sort by", &labels, start, None) else { return };
        if i == SORT_CHOICES.len() {
            let (m, r) = (current.0.to_string(), current.1);
            let saved = self.cfg.save_options(&[("sort", m.clone()), ("sort_reverse", if r { "yes" } else { "no" }.into())]);
            match saved {
                Ok(()) => self.files_info(format!("Default sort: {}", sort_label(&m, r))),
                Err(e) => self.files_error(format!("Not saved: {}", crate::util::strerror(&e))),
            }
            return;
        }
        let (mode, reverse, label) = SORT_CHOICES[i];
        let p = self.pane_mut();
        p.sort_mode = SORT_MODES.iter().position(|m| *m == mode).unwrap_or(0);
        p.sort_reverse = reverse;
        self.reload_keep();
        self.files_info(format!("Sorted by {label}"));
    }

    fn do_pick_theme(&mut self) {
        let names = self.cfg.theme_names();
        let current = names.iter().position(|n| *n == self.ui.painter.name).unwrap_or(0);
        match popup_list(self, "themes", &names, current, Some(&names.clone())) {
            None => self.restore_theme(),
            Some(i) => {
                self.set_theme(&names[i]);
            }
        }
    }

    fn do_toggle_dual(&mut self) {
        if self.files.panes.len() == 2 {
            let keep = self.files.panes.remove(self.files.active);
            self.files.panes = vec![keep];
            self.files.active = 0;
            self.files_info("One pane");
            return;
        }
        let p = self.pane();
        let other = Pane::new(&p.cwd, p.show_hidden, &self.cfg.sort, self.cfg.sort_reverse);
        self.files.panes.push(other);
        self.load_pane(1, None, false);
        let keys = self.cfg.keymap.keys_for("other_pane");
        let hint = keys.first().map(|k| format!(" · {} switches between them", display_key(k))).unwrap_or_default();
        self.files_info(format!("Two panes{hint}"));
    }

    fn do_dir_sizes(&mut self) {
        let folders: Vec<(String, f64)> = self.pane().entries.iter().filter(|e| e.is_dir && !e.in_archive()).map(|e| (e.path.clone(), e.mtime())).collect();
        if folders.is_empty() {
            self.files_info("No folders here to measure");
            return;
        }
        let n = folders.len();
        self.files.sizer.request(folders);
        self.files_info(format!("Measuring {n} folder(s) in the background…"));
    }

    fn do_info(&mut self) {
        let Some(cur) = self.current() else { return };
        if cur.is_dir && !cur.in_archive() && self.files.sizer.size(&cur.path, cur.mtime()).is_none() {
            self.files.sizer.request([(cur.path.clone(), cur.mtime())]);
        }
        let rows = crate::info::describe(self, &cur);
        let width = rows.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0) + 2;
        repaint_behind(self);
        let sw = self.ui.size().1;
        let longest = rows.iter().map(|(k, v)| width.max(k.chars().count()) + v.chars().count()).max().unwrap_or(0) as i32;
        let (y, x, _, w) = self.ui.centered_box(rows.len() as i32 + 4, (sw - 4).min(48.max(longest + 6)), "info", "any key closes");
        let (dim, text) = (self.ui.style("dim"), self.ui.style("text"));
        for (i, (k, v)) in rows.iter().enumerate() {
            self.ui.put(y + 2 + i as i32, x + 3, k, dim, None);
            self.ui.put(y + 2 + i as i32, x + 3 + width as i32, v, text, Some(w - 6 - width as i32));
        }
        self.ui.refresh();
        self.ui.wait_key();
        self.ui.invalidate_graphics();
    }

    fn do_open_system(&mut self) {
        let Some(cur) = self.current() else { return };
        let opener = if cfg!(target_os = "linux") { "xdg-open" } else { "open" };
        if crate::util::which(opener).is_none() {
            self.files_error(format!("{opener} not found"));
            return;
        }
        if cur.in_archive() && cur.is_dir {
            self.files_error("Can't open a folder inside an archive with another program");
            return;
        }
        let Some(path) = self.local_copy(&cur) else { return };
        let _ = crate::util::spawn_detached(&[opener.into(), path], None);
        self.files_info(format!("Opened {}", cur.name));
    }

    // ---------- create / rename ----------
    fn undo_hint(&self) -> String {
        self.cfg.keymap.keys_for("undo").first().map(|k| format!(" · {} to undo", display_key(k))).unwrap_or_default()
    }

    fn push_undo(&mut self, label: String, f: UndoFn) {
        self.files.undo.push((label, f));
        if self.files.undo.len() > 50 {
            drop(self.files.undo.remove(0)); // the oldest change can no longer be undone
        }
    }

    fn create(&mut self, label: &str, file: bool) {
        let Some(name) = self.ui.prompt(label, "") else { return };
        if let Some(err) = crate::fs::check_name(&name) {
            self.files_error(err);
            return;
        }
        let cwd = self.pane().cwd.clone();
        let r = if file { crate::fs::make_file(&cwd, &name) } else { crate::fs::make_dir(&cwd, &name) };
        match r {
            Ok(()) => {
                let path = join(&cwd, &name);
                self.push_undo(format!("create {name}"), Box::new(move || trash::trash(&path).map(|_| ())));
                self.files_info(format!("Created {name}{}", if file { "" } else { "/" }));
            }
            Err(e) => self.files_error(e),
        }
        self.load(Some(name), true);
    }

    fn do_rename(&mut self) {
        if self.read_only("rename") {
            return;
        }
        if self.pane().marked.len() >= 2 {
            self.bulk_rename();
            return;
        }
        let Some(e) = self.current() else { return };
        let Some(name) = self.ui.prompt("Rename to: ", &e.name) else { return };
        if name == e.name {
            return;
        }
        if let Some(err) = crate::fs::check_name(&name) {
            self.files_error(err);
            return;
        }
        match crate::fs::rename(&e.path, &name) {
            Ok(()) => {
                let (old, new) = (e.path.clone(), join(&self.pane().cwd, &name));
                self.push_undo(format!("rename to {name}"), Box::new(move || crate::fs::rename(&new, &basename(&old))));
                self.files_info(format!("Renamed to {name}"));
            }
            Err(err) => self.files_error(err),
        }
        self.load(Some(name), true);
    }

    /// Edit the marked names in $EDITOR, one per line, then rename them all.
    fn bulk_rename(&mut self) {
        let names: Vec<String> = self.pane().selection().iter().map(|e| e.name.clone()).collect();
        let tmp = match tempfile::Builder::new().prefix("fx-rename-").suffix(".txt").tempfile() {
            Ok(t) => t,
            Err(e) => {
                self.files_error(format!("Error: {}", crate::util::strerror(&e)));
                return;
            }
        };
        let _ = fs::write(tmp.path(), names.join("\n") + "\n");
        let path = tmp.path().to_string_lossy().into_owned();
        self.edit(&path);
        let new_names = crate::bulkrename::parse(&fs::read_to_string(&path).unwrap_or_default());
        drop(tmp);
        let dir = self.pane().cwd.clone();
        let pairs = match crate::bulkrename::plan(&dir, &names, &new_names).and_then(|pairs| {
            if pairs.is_empty() {
                Ok(pairs)
            } else {
                crate::bulkrename::apply(&dir, &pairs).map(|_| pairs)
            }
        }) {
            Ok(p) => p,
            Err(e) => {
                self.files_error(format!("Nothing renamed: {e}"));
                return;
            }
        };
        if pairs.is_empty() {
            self.files_info("No names changed");
            return;
        }
        let back: Vec<(String, String)> = pairs.iter().map(|(o, n)| (n.clone(), o.clone())).collect();
        let d = dir.clone();
        self.push_undo(format!("rename {} items", pairs.len()), Box::new(move || crate::bulkrename::apply(&d, &back)));
        self.pane_mut().marked.clear();
        self.load(Some(pairs[0].1.clone()), true);
        let hint = self.undo_hint();
        self.files_info(format!("Renamed {} item(s){hint}", pairs.len()));
    }

    // ---------- clipboard ----------
    fn yank(&mut self, op: &str) {
        let entries = self.pane().selection();
        if entries.is_empty() {
            return;
        }
        let n = entries.len();
        self.files.clipboard = entries;
        self.files.clip_op = op.into();
        self.pane_mut().marked.clear();
        let hint = self.cfg.keymap.keys_for("paste").first().map(|k| format!(" — press {} to paste", display_key(k))).unwrap_or_default();
        self.files_info(format!("{} {n} item(s){hint}", if op == "copy" { "Copied" } else { "Cut" }));
    }

    fn start_job(&mut self, (kind, label, work): (String, String, crate::jobs::Work)) {
        self.files.jobs.start(&kind, label, work);
    }

    fn do_paste(&mut self) {
        if self.files.clipboard.is_empty() {
            self.files_error("Clipboard is empty");
            return;
        }
        if self.read_only("paste") {
            return;
        }
        let dest = self.pane().cwd.clone(); // the active pane: copy, switch pane, paste
        let real: Vec<String> = self.files.clipboard.iter().filter(|e| !e.in_archive()).map(|e| e.path.clone()).collect();
        let members: Entries = self.files.clipboard.iter().filter(|e| e.in_archive()).cloned().collect();
        let mv = self.files.clip_op == "cut";
        if !real.is_empty() {
            self.start_job(crate::jobs::copy_job(real, dest.clone(), mv));
        }
        if !members.is_empty() {
            self.start_job(crate::jobs::extract_job(members, dest));
        }
        if mv {
            self.files.clipboard.clear();
            self.files.clip_op.clear();
        }
        self.poll_jobs(0.3); // small pastes finish right away
    }

    // ---------- deleting ----------
    fn do_delete(&mut self) {
        if self.read_only("delete") {
            return;
        }
        if !self.cfg.trash {
            self.do_delete_forever();
            return;
        }
        let paths: Vec<String> = self.pane().selection().iter().map(|e| e.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        let (mut items, mut errors) = (Vec::new(), Vec::new());
        for p in &paths {
            match trash::trash(p) {
                Ok(i) => items.push(i),
                Err(e) => errors.push(format!("{}: {e}", basename(p))),
            }
        }
        self.pane_mut().marked.clear();
        let n = items.len();
        if n > 0 {
            self.push_undo(format!("trash {n} item(s)"), Box::new(move || {
                for item in items.iter().rev() {
                    trash::restore(item)?;
                }
                Ok(())
            }));
        }
        let msg = format!("Moved {n} item(s) to trash{}", if n > 0 { self.undo_hint() } else { String::new() });
        if let Some(first) = errors.first() {
            let hint = self.cfg.keymap.keys_for("delete_forever").first().map(|k| format!(" (press {} to delete for good)", display_key(k))).unwrap_or_default();
            self.files_error(format!("{msg}; {first}{hint}"));
        } else {
            self.files_info(msg);
        }
        self.load(None, true);
    }

    fn do_delete_forever(&mut self) {
        if self.read_only("delete") {
            return;
        }
        let paths: Vec<String> = self.pane().selection().iter().map(|e| e.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        let what = if paths.len() == 1 { basename(&paths[0]) } else { format!("{} items", paths.len()) };
        if !self.ui.confirm(&format!("Delete {what} permanently? This can't be undone")) {
            self.files_info("Cancelled");
            return;
        }
        let failed = crate::fs::delete_paths(&paths);
        self.pane_mut().marked.clear();
        let msg = format!("Deleted {} item(s)", paths.len() - failed);
        if failed > 0 {
            self.files_error(format!("{msg}, {failed} failed"));
        } else {
            self.files_info(msg);
        }
        self.load(None, true);
    }

    // ---------- compress ----------
    fn do_compress(&mut self) {
        if self.read_only("create archives") {
            return;
        }
        let entries = self.pane().selection();
        if entries.is_empty() {
            return;
        }
        let mut base = if entries.len() == 1 {
            entries[0].name.clone()
        } else {
            let b = basename(&self.pane().cwd);
            if b.is_empty() {
                "archive".into()
            } else {
                b
            }
        };
        if entries.len() == 1 && !entries[0].is_dir {
            base = base.split('.').next().unwrap_or("").to_string();
        }
        let Some(name) = self.ui.prompt(&format!("Archive name ({ARCHIVE_TYPES}): "), &format!("{base}.zip")) else { return };
        let name = name.trim().to_string();
        if name.is_empty() {
            return;
        }
        if create_format(&name).is_none() {
            self.files_error(format!("Name must end in one of: {ARCHIVE_TYPES}"));
            return;
        }
        let dest = join(&self.pane().cwd, &name);
        if let Some(err) = crate::fs::check_name(&name) {
            self.files_error(err);
            return;
        }
        if crate::fs::exists(Path::new(&dest)) {
            self.files_error(format!("{name} already exists"));
            return;
        }
        self.pane_mut().marked.clear();
        let paths = entries.iter().map(|e| e.path.clone()).collect();
        self.start_job(crate::jobs::compress_job(paths, dest));
        self.poll_jobs(0.3);
    }

    // ---------- jobs ----------
    /// Handle jobs that have finished (optionally waiting briefly for them).
    pub fn poll_jobs(&mut self, wait: f64) {
        if wait > 0.0 {
            let end = Instant::now() + std::time::Duration::from_secs_f64(wait);
            while self.files.jobs.busy() && Instant::now() < end {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        for i in self.files.jobs.finished() {
            self.job_finished(i);
        }
        self.files.jobs.prune();
    }

    fn job_finished(&mut self, i: usize) {
        let (kind, state, created, moved, errors) = {
            let j = &self.files.jobs.jobs[i];
            (
                j.kind.clone(),
                j.st.state(),
                j.st.created.lock().unwrap().clone(),
                j.st.moved.lock().unwrap().clone(),
                j.st.errors.lock().unwrap().clone(),
            )
        };
        let n = created.len() + moved.len();
        let hint = self.undo_hint();
        if state == "cancelled" {
            self.files_info(format!("Cancelled {kind}; {n} item(s) finished before that"));
        } else if kind == "compress" && !created.is_empty() {
            let c = created[0].clone();
            let size = fs::metadata(&c).map(|m| m.len()).unwrap_or(0);
            let c2 = c.clone();
            self.push_undo(format!("create {}", basename(&c)), Box::new(move || trash::trash(&c2).map(|_| ())));
            self.files_info(format!("Created {} ({}){hint}", basename(&c), human_size(size)));
        } else {
            let msg = format!("Pasted {n} item(s)");
            if !created.is_empty() {
                let c = created.clone();
                self.push_undo(format!("paste {} item(s)", c.len()), Box::new(move || {
                    for p in c.iter().rev() {
                        if crate::fs::exists(Path::new(p)) {
                            trash::trash(p)?;
                        }
                    }
                    Ok(())
                }));
            }
            if !moved.is_empty() {
                let m = moved.clone();
                self.push_undo(format!("move {} item(s)", m.len()), Box::new(move || {
                    for (old, new) in m.iter().rev() {
                        fs::rename(new, old).map_err(|e| crate::util::strerror(&e))?;
                    }
                    Ok(())
                }));
            }
            if let Some(e) = errors.first() {
                self.files_error(format!("{msg}; error: {e}"));
            } else {
                self.files_info(format!("{msg}{}", if n > 0 { hint } else { String::new() }));
            }
        }
        let last = created.last().cloned().or_else(|| moved.last().map(|(_, n)| n.clone()));
        for pi in 0..self.files.panes.len() {
            let p = &self.files.panes[pi];
            match &last {
                Some(l) if p.stack.is_empty() && dirname(l) == p.cwd => self.load_pane(pi, Some(basename(l)), true),
                _ => self.reload_keep_pane(pi, true),
            }
        }
    }

    pub fn jobs_status(&self) -> String {
        let running = self.files.jobs.running();
        match running.first() {
            None => String::new(),
            Some(first) => {
                let more = if running.len() > 1 { format!(" +{}", running.len() - 1) } else { String::new() };
                format!("⟳ {}{more}", first.status())
            }
        }
    }

    fn do_jobs(&mut self) {
        if self.files.jobs.jobs.is_empty() {
            self.files_info("No background jobs");
            return;
        }
        let labels: Vec<String> = self.files.jobs.jobs.iter().map(|j| format!("{:<9} {:>3}%  {}", j.st.state(), j.percent(), j.label)).collect();
        let ids: Vec<u64> = self.files.jobs.jobs.iter().map(|j| j.id).collect();
        let Some(i) = popup_list(self, "jobs · Enter cancels a running job", &labels, 0, None) else { return };
        let Some(job) = self.files.jobs.jobs.iter().find(|j| j.id == ids[i]) else { return };
        let (active, label, state, err) = (job.active(), job.label.clone(), job.st.state(), job.st.errors.lock().unwrap().first().cloned());
        if active {
            repaint_behind(self);
            if self.ui.confirm(&format!("Cancel: {label}?")) {
                if let Some(job) = self.files.jobs.jobs.iter().find(|j| j.id == ids[i]) {
                    job.cancel();
                }
                self.files_info("Cancelling…");
            }
        } else {
            self.files_info(format!("{label}: {state}{}", err.map(|e| format!(" ({e})")).unwrap_or_default()));
        }
    }

    // ---------- marks, links, clipboard ----------
    fn do_mark_all(&mut self) {
        let p = self.pane_mut();
        let all: Vec<String> = p.entries.iter().map(|e| e.path.clone()).collect();
        if !all.is_empty() && all.iter().all(|x| p.marked.contains(x)) {
            p.marked.clear();
            self.files_info("Unmarked everything");
        } else {
            let n = all.len();
            p.marked.extend(all);
            self.files_info(format!("Marked {n} item(s)"));
        }
    }

    fn do_invert_marks(&mut self) {
        let p = self.pane_mut();
        let all: Vec<String> = p.entries.iter().map(|e| e.path.clone()).collect();
        for x in all {
            if !p.marked.remove(&x) {
                p.marked.insert(x);
            }
        }
        let n = p.marked.len();
        self.files_info(format!("{n} item(s) marked"));
    }

    fn do_paste_link(&mut self) {
        let targets: Vec<String> = self.files.clipboard.iter().filter(|e| !e.in_archive()).map(|e| e.path.clone()).collect();
        if targets.is_empty() {
            self.files_error(if self.files.clipboard.is_empty() { "Clipboard is empty" } else { "Can't link to files inside an archive" });
            return;
        }
        if self.read_only("make links") {
            return;
        }
        let dest = self.pane().cwd.clone();
        let (mut made, mut errors) = (Vec::new(), Vec::new());
        for t in &targets {
            let link = crate::fs::unique_dest(&dest, &basename(t));
            match std::os::unix::fs::symlink(t, &link) {
                Ok(()) => made.push(link),
                Err(e) => errors.push(format!("{}: {}", basename(t), crate::util::strerror(&e))),
            }
        }
        let n = made.len();
        let first = made.first().map(|p| p.file_name().unwrap_or_default().to_string_lossy().into_owned());
        if n > 0 {
            self.push_undo(format!("link {n} item(s)"), Box::new(move || {
                for l in &made {
                    if std::fs::symlink_metadata(l).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                        std::fs::remove_file(l).map_err(|e| crate::util::strerror(&e))?;
                    }
                }
                Ok(())
            }));
        }
        self.reload_keep_pane(self.files.active, true);
        if first.is_some() {
            self.pane_mut().select(first.as_deref());
        }
        let msg = format!("Linked {n} item(s){}", if n > 0 { self.undo_hint() } else { String::new() });
        match errors.first() {
            Some(e) => self.files_error(format!("{msg}; {e}")),
            None => self.files_info(msg),
        }
    }

    fn do_copy_path(&mut self) {
        let sel = self.pane().selection();
        if sel.is_empty() {
            return;
        }
        let paths: Vec<String> = sel.iter().map(|e| e.path.clone()).collect();
        let text = if paths.len() == 1 { paths[0].clone() } else { paths.iter().map(|p| crate::util::shell_quote(p)).collect::<Vec<_>>().join(" ") };
        let what = if paths.len() == 1 { crate::util::short(&paths[0]) } else { format!("{} paths", paths.len()) };
        match crate::util::copy_to_clipboard(&text) {
            Some(_) => self.files_info(format!("Copied {what}")),
            None => {
                // no clipboard program: ask the terminal (OSC 52; foot, kitty, WezTerm, xterm…)
                crate::term::write_all(crate::util::osc52(&text).as_bytes());
                self.files_info(format!("Copied {what} (through the terminal)"));
            }
        }
    }

    // ---------- trash ----------
    fn do_trash_bin(&mut self) {
        loop {
            let items = trash::list();
            if items.is_empty() {
                self.files_info("The trash is empty");
                return;
            }
            let mut labels = vec![format!("Empty the trash ({} item(s))", items.len())];
            for (it, when) in &items {
                let when = when.replace('T', " ");
                labels.push(format!("{}   {}   {}", basename(&it.original), crate::util::short(&dirname(&it.original)), when.get(..16).unwrap_or(&when)));
            }
            let title = "trash · Enter: restore or delete";
            let Some(i) = popup_list(self, title, &labels, 1.min(labels.len() - 1), None) else { return };
            repaint_behind(self);
            if i == 0 {
                if self.ui.confirm(&format!("Delete all {} item(s) in the trash for good?", items.len())) {
                    let errors = items.iter().filter(|(it, _)| trash::purge(it).is_err()).count();
                    if errors > 0 {
                        self.files_error(format!("Emptied the trash; {errors} item(s) could not be deleted"));
                    } else {
                        self.files_info("Emptied the trash");
                    }
                }
                return;
            }
            let (item, _) = &items[i - 1];
            let name = basename(&item.original);
            let choices = vec![format!("Restore to {}", crate::util::short(&dirname(&item.original))), "Delete forever".into()];
            let pick = popup_list(self, &name, &choices, 0, None);
            repaint_behind(self);
            match pick {
                Some(0) => {
                    match trash::restore(item) {
                        Ok(()) => {
                            let back_here = dirname(&item.original) == self.pane().cwd;
                            for p in 0..self.files.panes.len() {
                                self.reload_keep_pane(p, true);
                            }
                            if back_here {
                                self.pane_mut().select(Some(&name));
                            }
                            self.files_info(format!("Restored {name} to {}", crate::util::short(&dirname(&item.original))));
                        }
                        Err(e) => self.files_error(format!("Couldn't restore {name}: {e}")),
                    }
                    return;
                }
                Some(_) if self.ui.confirm(&format!("Delete {name} for good?")) => match trash::purge(item) {
                    Ok(()) => self.files_info(format!("Deleted {name}")),
                    Err(e) => self.files_error(format!("Couldn't delete {name}: {e}")),
                },
                _ => {}
            }
        }
    }

    // ---------- compare ----------
    /// Two marked files; else the selected file in each of two panes; else
    /// one marked file and the one under the cursor.
    fn do_diff(&mut self) {
        let pane = self.pane();
        let marked: Vec<Arc<Entry>> = pane.entries.iter().filter(|e| pane.marked.contains(&e.path)).cloned().collect();
        let pair: Option<(Arc<Entry>, Arc<Entry>)> = if marked.len() == 2 {
            Some((marked[0].clone(), marked[1].clone()))
        } else if marked.len() == 1 && self.current().is_some_and(|c| c.path != marked[0].path) {
            Some((marked[0].clone(), self.current().unwrap()))
        } else if marked.is_empty() && self.files.panes.len() == 2 {
            let (a, b) = (self.files.panes[0].current(), self.files.panes[1].current());
            a.zip(b)
        } else {
            None
        };
        let Some((a, b)) = pair else {
            let space = self.cfg.keymap.keys_for("mark").first().map(|k| display_key(k)).unwrap_or_else(|| "Space".into());
            self.files_error(format!("Mark two files with {space} (or open two panes) to compare them"));
            return;
        };
        if a.is_dir != b.is_dir {
            self.files_error("Compare two files or two folders, not one of each");
            return;
        }
        if a.is_dir && (a.in_archive() || b.in_archive()) {
            self.files_error("Folders inside archives can't be compared");
            return;
        }
        if a.path == b.path {
            self.files_info("That's the same file twice");
            return;
        }
        let (Some(pa), Some(pb)) = (self.local_copy(&a), self.local_copy(&b)) else { return };
        let label = |e: &Entry, other: &Entry| if e.name == other.name { crate::util::short(&e.path) } else { e.name.clone() };
        let (na, nb) = (label(&a, &b), label(&b, &a));
        if a.is_dir {
            crate::diffview::compare_folders(self, (&pa, &na), (&pb, &nb));
        } else {
            crate::diffview::compare(self, (&pa, &na), (&pb, &nb));
        }
    }

    // ---------- open with ----------
    fn do_open_with(&mut self) {
        let sel = self.pane().selection();
        let Some(first) = sel.first().cloned() else { return };
        if first.in_archive() && first.is_dir {
            self.files_error("Can't open a folder inside an archive with another program");
            return;
        }
        let mut paths = Vec::new();
        for e in &sel {
            if let Some(p) = self.local_copy(e) {
                paths.push(p);
            }
        }
        if paths.is_empty() {
            return;
        }
        let mime = crate::openwith::mime_type(&paths[0]).unwrap_or_default();
        let all = crate::openwith::all_apps();
        let (apps, default) = crate::openwith::apps_for(&mime, &all);
        let mut labels: Vec<String> = apps
            .iter()
            .map(|a| format!("{}{}", a.name, if default.as_deref() == Some(a.id.as_str()) { "   (default)" } else { "" }))
            .collect();
        labels.push("All applications…".into());
        labels.push("A command, in this terminal…".into());
        labels.push("A command, in the background…".into());
        let title = format!("open {} with{}", if paths.len() == 1 { first.name.clone() } else { format!("{} files", paths.len()) }, if mime.is_empty() { String::new() } else { format!(" · {mime}") });
        let Some(i) = popup_list(self, &title, &labels, 0, None) else { return };
        let app = if i < apps.len() {
            apps[i].clone()
        } else if i == apps.len() {
            let names: Vec<String> = all.iter().map(|a| a.name.clone()).collect();
            repaint_behind(self);
            let Some(j) = popup_list(self, "all applications", &names, 0, None) else { return };
            all[j].clone()
        } else {
            // a terminal program (less, vim) gets the terminal and fx waits; a
            // window program (gimp) runs on its own and fx stays usable
            let background = i == apps.len() + 2;
            repaint_behind(self);
            let last = self.files.last_command.clone();
            let Some(cmd) = self.ui.prompt("Command (the file goes at the end, or where {} is): ", &last) else { return };
            if cmd.trim().is_empty() {
                return;
            }
            self.files.last_command = cmd.clone();
            let quoted: Vec<String> = paths.iter().map(|p| crate::util::shell_quote(p)).collect();
            let line = if cmd.contains("{}") { cmd.replace("{}", &quoted.join(" ")) } else { format!("{cmd} {}", quoted.join(" ")) };
            let sh = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
            if background {
                let cwd = self.pane().cwd.clone();
                match crate::util::spawn_detached(&[sh, "-c".into(), line], Some(&cwd)) {
                    Ok(()) => self.files_info(format!("Started: {}", cmd.trim())),
                    Err(e) => self.files_error(format!("Couldn't start {}: {}", cmd.trim(), crate::util::strerror(&e))),
                }
            } else {
                self.run_external(&[sh, "-c".into(), line]);
            }
            return;
        };
        let cwd = self.pane().cwd.clone();
        let mut failed = None;
        for argv in crate::openwith::command_lines(&app, &paths) {
            if argv.is_empty() {
                continue;
            }
            if app.terminal {
                self.run_external(&argv);
            } else if let Err(e) = crate::util::spawn_detached(&argv, Some(&cwd)) {
                failed = Some(crate::util::strerror(&e));
            }
        }
        match failed {
            Some(e) => self.files_error(format!("Couldn't start {}: {e}", app.name)),
            None => self.files_info(format!("Opened {} with {}", if paths.len() == 1 { first.name.clone() } else { format!("{} files", paths.len()) }, app.name)),
        }
    }

    fn do_undo(&mut self) {
        let Some((label, reverse)) = self.files.undo.pop() else {
            self.files_info("Nothing to undo");
            return;
        };
        match reverse() {
            Ok(()) => self.files_info(format!("Undid: {label}")),
            Err(e) => self.files_error(format!("Couldn't undo: {e}")),
        }
        for i in 0..self.files.panes.len() {
            self.reload_keep_pane(i, true);
        }
    }

    // ---------- zoxide, bookmarks ----------
    fn do_jump(&mut self) {
        if crate::util::which("zoxide").is_none() {
            self.files_error("zoxide isn't installed");
            return;
        }
        let Some(query) = self.ui.prompt("zoxide: ", "") else { return };
        if query.trim().is_empty() {
            return;
        }
        let cwd = self.pane().cwd.clone();
        let out = std::process::Command::new("zoxide")
            .args(["query", "--list", "--exclude", &cwd, "--"])
            .args(query.split_whitespace())
            .stderr(std::process::Stdio::null())
            .output();
        let out = match out {
            Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
            Err(e) => {
                self.files_error(format!("zoxide failed: {}", crate::util::strerror(&e)));
                return;
            }
        };
        let folders: Vec<String> = out.lines().filter(|p| Path::new(p).is_dir()).map(|s| s.to_string()).collect();
        if folders.is_empty() {
            self.files_info(format!("zoxide knows no folder matching '{query}'"));
            return;
        }
        if folders.len() == 1 || !query.ends_with(' ') {
            self.jump(&folders[0]);
            if folders.len() > 1 {
                self.files_info(format!(
                    "Jumped to {} · end the words with a space to choose from {} matches",
                    short(&folders[0]),
                    folders.len()
                ));
            }
            return;
        }
        let labels: Vec<String> = folders.iter().take(30).map(|p| short(p)).collect();
        if let Some(i) = popup_list(self, "zoxide matches", &labels, 0, None) {
            self.jump(&folders[i].clone());
        }
    }

    pub fn jump(&mut self, path: &str) {
        if !Path::new(path).is_dir() {
            self.files_error(format!("{} no longer exists", short(path)));
            return;
        }
        if self.chdir(path, None, true) {
            self.files_info(format!("Jumped to {}", short(path)));
        }
    }

    fn do_add_bookmark(&mut self) {
        if self.pane().loc().is_some() {
            self.files_error("Bookmarks are for real folders, not places inside archives");
            return;
        }
        let folder = self.pane().cwd.clone();
        let current = self.files.bookmarks.key_for(&folder).map(|s| s.to_string());
        let lines = vec![
            format!("Bookmark {}", short(&folder)),
            "Press a letter to use as its key.".into(),
            current.as_ref().map(|c| format!("Currently: {c}")).unwrap_or_else(|| "Not bookmarked yet.".into()),
            "Backspace removes its bookmark.".into(),
        ];
        repaint_behind(self);
        let key = self.ui.capture_key("Bookmark", &lines);
        match key.as_deref() {
            Some("backspace") | Some("del") => {
                let removed = self.files.bookmarks.remove_folder(&folder);
                self.files_info(if removed { "Bookmark removed" } else { "This folder had no bookmark" });
            }
            Some(k) if k.chars().count() == 1 && k.chars().all(|c| c.is_alphabetic()) => {
                let old = self.files.bookmarks.get(k).map(|s| s.to_string());
                self.files.bookmarks.set(k, &folder);
                let go = self.cfg.keymap.keys_for("bookmarks");
                let hint = go.first().map(|g| format!(" · {}{k} to come back", display_key(g))).unwrap_or_default();
                let replaced = old.filter(|o| *o != folder).map(|o| format!(" (replaced {})", short(&o))).unwrap_or_default();
                self.files_info(format!("Bookmarked as {k}{replaced}{hint}"));
            }
            None | Some("resize") => {}
            Some(_) => self.files_error("Use a letter for bookmarks"),
        }
    }

    /// A box of bookmarks (by letter) and recent folders (1-9).
    fn do_bookmarks(&mut self) {
        let mut marks = self.files.bookmarks.marks.clone();
        marks.sort();
        let cwd = self.pane().cwd.clone();
        let recent: Vec<String> = self.files.bookmarks.recent.iter().filter(|p| **p != cwd).take(9).cloned().collect();
        let mut lines: Vec<String> = marks.iter().map(|(k, p)| format!("{k}  {}", short(p))).collect();
        if lines.is_empty() {
            lines.push("(no bookmarks yet: press m in a folder)".into());
        }
        lines.push(String::new());
        lines.push("Recent:".into());
        lines.extend(recent.iter().enumerate().map(|(i, p)| format!("{}  {}", i + 1, short(p))));
        lines.push(String::new());
        lines.push("Press a letter or number · Enter: full list · Esc: cancel".into());
        repaint_behind(self);
        let widest = lines.iter().map(|l| l.chars().count() as i32).max().unwrap_or(0);
        let (y, x, _, w) = self.ui.centered_box(lines.len() as i32 + 4, 50.max(widest + 8), "Go to", "");
        for (i, line) in lines.iter().enumerate() {
            let role = if line.is_empty() || line.starts_with("Recent") || line.starts_with("Press") || line.starts_with("(no") { "dim" } else { "text" };
            let st = self.ui.style(role);
            self.ui.put(y + 2 + i as i32, x + 3, line, st, Some(w - 6));
        }
        self.ui.refresh();
        let key = self.ui.wait_key().unwrap_or_default();
        self.ui.invalidate_graphics();
        if let Some(p) = self.files.bookmarks.get(&key).map(|s| s.to_string()) {
            self.jump(&p);
        } else if let Ok(n) = key.parse::<usize>() {
            if (1..=recent.len()).contains(&n) {
                self.jump(&recent[n - 1]);
            }
        } else if key == "enter" {
            let mut places: Vec<String> = marks.iter().map(|(_, p)| p.clone()).collect();
            for p in &self.files.bookmarks.recent {
                if !places.contains(p) {
                    places.push(p.clone());
                }
            }
            if places.is_empty() {
                self.files_info("No bookmarks or recent folders yet");
                return;
            }
            let labels: Vec<String> = places
                .iter()
                .map(|p| match self.files.bookmarks.key_for(p) {
                    Some(k) => format!("{k}  {}", short(p)),
                    None => format!("   {}", short(p)),
                })
                .collect();
            if let Some(i) = popup_list(self, "bookmarks and recent folders", &labels, 0, None) {
                self.jump(&places[i].clone());
            }
        }
    }

    // ---------- mouse ----------
    /// The forward button: into the folder (or archive) under the pointer,
    /// or else the selected one.
    fn mouse_forward(&mut self, m: Mouse) {
        let lh = self.list_height() as i32;
        if 1 <= m.y && m.y <= lh {
            for (i, x, width) in self.layout().0 {
                let pane = &self.files.panes[i];
                let row = pane.top + (m.y - 1) as usize;
                if x <= m.x && m.x < x + width && row < pane.entries.len() {
                    let e = pane.entries[row].clone();
                    if e.is_dir || is_archive(&e.name) {
                        self.files.active = i;
                        self.files.panes[i].cursor = row;
                        self.do_open();
                        return;
                    }
                }
            }
        }
        match self.current() {
            Some(c) if c.is_dir || is_archive(&c.name) => self.do_open(),
            _ => self.files_info("Nothing to go into here: point at a folder"),
        }
    }

    /// Click selects (and focuses that pane), double-click opens, wheel
    /// scrolls, moving the mouse over a row animates a hover highlight.
    pub fn files_mouse(&mut self, m: Mouse) -> Handled {
        let lh = self.list_height() as i32;
        match m.kind {
            MouseKind::Back => {
                self.do_parent(); // out of this folder (or archive), selecting where we were
                return Handled::Used;
            }
            MouseKind::Forward => {
                self.mouse_forward(m);
                return Handled::Used;
            }
            MouseKind::Move | MouseKind::Click | MouseKind::Double | MouseKind::WheelUp | MouseKind::WheelDown => {}
            _ => return Handled::Used,
        }
        let on_sort = self.files.sort_span.is_some_and(|(y, x0, x1)| m.y == y && x0 <= m.x && m.x < x1);
        if on_sort && matches!(m.kind, MouseKind::Click | MouseKind::Double) {
            self.do_sort_menu();
            return Handled::Used;
        }
        if m.kind == MouseKind::Move {
            let mut target = None;
            if 1 <= m.y && m.y <= lh {
                for (i, x, width) in self.layout().0 {
                    let pane = &self.files.panes[i];
                    if x <= m.x && m.x < x + width && pane.top + ((m.y - 1) as usize) < pane.entries.len() {
                        target = Some((i, m.y));
                    }
                }
            }
            if target.is_none() && on_sort {
                self.ui.hover.set(Some("sort".into())); // the status bar's sort label opens a menu
                return Handled::Used;
            }
            self.set_list_hover(target);
            return Handled::Used;
        }
        if !(1 <= m.y && m.y <= lh) {
            return Handled::Used;
        }
        let (lists, preview_x) = self.layout();
        if let Some(px) = preview_x {
            if m.x > px && matches!(m.kind, MouseKind::WheelUp | MouseKind::WheelDown) {
                self.scroll_preview(if m.kind == MouseKind::WheelUp { -3 } else { 3 }); // wheel over the preview
                return Handled::Used;
            }
        }
        for (i, x, width) in lists {
            if x <= m.x && m.x < x + width {
                self.files.active = i;
                let lhu = lh as usize;
                let pane = &mut self.files.panes[i];
                match m.kind {
                    MouseKind::WheelUp => pane.cursor = pane.cursor.saturating_sub(3),
                    MouseKind::WheelDown => pane.cursor += 3,
                    _ => {
                        let row = pane.top + (m.y - 1) as usize;
                        if row < pane.entries.len() {
                            pane.cursor = row;
                            if m.kind == MouseKind::Double {
                                pane.clamp(lhu);
                                self.do_open();
                            }
                        }
                    }
                }
                let i2 = self.files.active;
                self.files.panes[i2].clamp(lhu);
                return Handled::Used;
            }
        }
        Handled::Used
    }
}

pub fn media_lines(mi: &crate::media::MediaInfo) -> Vec<(String, &'static str)> {
    let kind = if mi.has_video && !mi.has_cover { "▶ video" } else { "♪ audio" };
    let mut out = vec![(format!("{kind}  ·  {}", mi.summary()), "dim"), (String::new(), "text")];
    for k in ["title", "artist", "album", "date", "genre", "comment"] {
        if let Some(v) = mi.tag(k) {
            let label = format!("{}{}", k[..1].to_uppercase(), &k[1..]);
            out.push((format!("{label:<8} {v}"), "text"));
        }
    }
    out.push((String::new(), "text"));
    out.push(("Enter to play  ·  o to open in your desktop player".into(), "dim"));
    out
}
