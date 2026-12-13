//! Shared drawing helpers: safe drawing, boxes, prompts, popups and key capture.

use std::collections::HashMap;

use crate::graphics::{Overlay, KITTY_DELETE_ALL, KITTY_FREE_ALL};
use crate::hover::Hover;
use crate::keys::display_key;
use crate::screen::{str_width, Screen, Style, A_BOLD, A_DIM, A_ITALIC, A_REVERSE, A_UNDERLINE};
use crate::term::{Event, MouseKind, Term, Waker};
use crate::termcaps::TermCaps;
use crate::themes::Painter;
use crate::util::{center, ljust};

/// One segment of a rich line: (text, role), where role may carry
/// modifiers: "text+bold+italic".
pub type Seg = (String, String);
pub type Line = Vec<Seg>;

pub fn seg(text: impl Into<String>, role: &str) -> Seg {
    (text.into(), role.to_string())
}

pub fn line_text(l: &Line) -> String {
    l.iter().map(|(t, _)| t.as_str()).collect()
}

pub struct Ui {
    pub term: Term,
    pub screen: Screen,
    pub painter: Painter,
    pub caps: TermCaps,
    pub hover: Hover,
    pub overlays: Vec<Overlay>,          // requested for the frame being drawn
    shown: Vec<(String, (i32, i32, i32, i32), String)>, // (key, rect, mode) on the terminal now
    graphics_dirty: bool,
    pub kitty_ids: HashMap<String, u32>, // picture key -> kitty image id already sent
    pub deferred: i32,                   // > 0: build the screen, don't send it yet
}

impl Ui {
    pub fn new(term: Term, painter: Painter, caps: TermCaps) -> Ui {
        let (rows, cols) = crate::term::size();
        Ui {
            term,
            screen: Screen::new(rows, cols),
            painter,
            caps,
            hover: Hover::new(),
            overlays: Vec::new(),
            shown: Vec::new(),
            graphics_dirty: false,
            kitty_ids: HashMap::new(),
            deferred: 0,
        }
    }

    pub fn waker(&self) -> Waker {
        self.term.waker()
    }

    pub fn size(&self) -> (i32, i32) {
        (self.screen.rows, self.screen.cols)
    }

    pub fn style(&self, role: &str) -> Style {
        self.painter.style(role)
    }

    /// 'role' or 'role+bold+italic' -> style.
    pub fn role_style(&self, role: &str) -> Style {
        let mut parts = role.split('+');
        let mut s = self.style(parts.next().unwrap_or("text"));
        for m in parts {
            s.attrs |= match m {
                "bold" => A_BOLD,
                "italic" => A_ITALIC,
                "underline" => A_UNDERLINE,
                "dim" => A_DIM,
                "reverse" => A_REVERSE,
                _ => 0,
            };
        }
        s
    }

    // ---------- frames and pictures ----------
    pub fn begin_frame(&mut self) {
        self.overlays.clear();
    }

    pub fn erase(&mut self) {
        self.screen.erase();
        self.screen.cursor = None;
    }

    pub fn invalidate_graphics(&mut self) {
        self.graphics_dirty = true;
    }

    /// Repaint every cell on the next refresh (e.g. after another program ran).
    pub fn clear(&mut self) {
        self.screen.invalidate();
        crate::term::write_all(b"\x1b[0m\x1b[H\x1b[2J");
    }

    /// Send the screen (text only).
    pub fn refresh(&mut self) {
        if self.deferred > 0 {
            return;
        }
        let out = self.screen.render();
        if !out.is_empty() {
            crate::term::write_all(&out);
        }
    }

    /// Send the screen, then draw any pictures on top.
    pub fn present(&mut self) {
        if self.deferred > 0 {
            return; // pictures stay hidden while a popup is up
        }
        let current: Vec<_> = self.overlays.iter().map(|o| (o.key.clone(), o.rect, o.mode.clone())).collect();
        let changed = current != self.shown;
        if changed {
            let shown = std::mem::take(&mut self.shown);
            self.repaint_lines(&shown);
        }
        self.refresh();
        if changed || self.graphics_dirty {
            let mut out = Vec::new();
            if self.shown.iter().chain(current.iter()).any(|(_, _, m)| m == "kitty") {
                out.extend_from_slice(KITTY_DELETE_ALL);
            }
            let overlays = std::mem::take(&mut self.overlays);
            for o in &overlays {
                out.extend(o.escape(&mut self.kitty_ids));
            }
            self.overlays = overlays;
            self.write_raw(&out);
        }
        self.shown = current;
        self.graphics_dirty = false;
    }

    /// Before drawing a popup over a picture: take the picture away (the
    /// terminal can't draw text cells over pixels it doesn't know about).
    pub fn hide_graphics(&mut self) {
        if self.shown.iter().any(|(_, _, m)| m == "kitty") {
            self.write_raw(KITTY_DELETE_ALL);
        }
        let shown = std::mem::take(&mut self.shown);
        self.repaint_lines(&shown);
        if !shown.is_empty() {
            self.graphics_dirty = true;
        }
    }

    fn repaint_lines(&mut self, shown: &[(String, (i32, i32, i32, i32), String)]) {
        for (_, (y, _, _, rows), mode) in shown {
            if mode != "kitty" {
                self.screen.invalidate_rows(*y, *rows);
            }
        }
    }

    pub fn close_graphics(&mut self) {
        if !self.kitty_ids.is_empty() {
            self.write_raw(KITTY_FREE_ALL);
        }
    }

    /// Write escape sequences, keeping the cursor and colours intact.
    pub fn write_raw(&self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let mut out = Vec::with_capacity(data.len() + 4);
        out.extend_from_slice(b"\x1b7");
        out.extend_from_slice(data);
        out.extend_from_slice(b"\x1b8");
        crate::term::write_all(&out);
    }

    // ---------- drawing ----------
    /// Text that clips to the screen and never fails.
    pub fn put(&mut self, y: i32, x: i32, s: &str, style: Style, maxw: Option<i32>) {
        self.screen.put(y, x, s, style, maxw);
    }

    pub fn put_role(&mut self, y: i32, x: i32, s: &str, role: &str) {
        let st = self.role_style(role);
        self.screen.put(y, x, s, st, None);
    }

    /// One rich row: segments of (text, role).
    pub fn put_row(&mut self, y: i32, x: i32, row: &Line, maxw: i32) {
        let mut used = 0;
        for (text, role) in row {
            if used >= maxw {
                break;
            }
            let st = self.role_style(role);
            self.screen.put(y, x + used, text, st, Some(maxw - used));
            used += str_width(text) as i32;
        }
    }

    /// A full-width row, e.g. a header or status bar.
    pub fn bar(&mut self, y: i32, text: &str, role: &str) {
        let w = self.screen.cols;
        let st = self.style(role);
        self.put(y, 0, &ljust(text, w as usize), st, None);
    }

    pub fn draw_box(&mut self, y: i32, x: i32, h: i32, w: i32, title: &str, footer: &str) {
        self.hide_graphics();
        let b = self.style("border");
        let inner = (w - 2).max(0) as usize;
        let t = if title.is_empty() { String::new() } else { format!(" {title} ") };
        let f = if footer.is_empty() { String::new() } else { format!(" {footer} ") };
        self.put(y, x, &format!("┌{}┐", center(&t, inner, '─')), b, None);
        for r in 1..h - 1 {
            self.put(y + r, x, "│", b, None);
            self.put(y + r, x + 1, &" ".repeat(inner), Style::default(), None);
            self.put(y + r, x + w - 1, "│", b, None);
        }
        self.put(y + h - 1, x, &format!("└{}┘", center(&f, inner, '─')), b, None);
    }

    pub fn centered_box(&mut self, h: i32, w: i32, title: &str, footer: &str) -> (i32, i32, i32, i32) {
        let (sh, sw) = self.size();
        let (w, h) = (w.min(sw - 2), h.min(sh - 2));
        let (y, x) = (((sh - h) / 2).max(0), ((sw - w) / 2).max(0));
        self.draw_box(y, x, h, w, title, footer);
        (y, x, h, w)
    }

    /// A picture as rows of (fg, bg) 256-colour cells drawn with '▀'.
    pub fn draw_cells(&mut self, y: i32, x: i32, cells: &[Vec<(i16, i16)>]) {
        use crate::screen::Color;
        for (r, row) in cells.iter().enumerate() {
            let mut col = 0;
            while col < row.len() {
                let (fg, bg) = row[col];
                let mut end = col + 1;
                while end < row.len() && row[end] == (fg, bg) {
                    end += 1;
                }
                let ch = if fg == bg { " " } else { "▀" };
                let colour = |c: i16| if c < 0 { Color::Default } else { Color::Idx(c as u8) };
                let st = Style { fg: colour(fg), bg: colour(bg), attrs: 0 };
                self.put(y + r as i32, x + col as i32, &ch.repeat(end - col), st, None);
                col = end;
            }
        }
    }

    // ---------- hover ----------
    /// The hover colours for role when target is fully hovered, else `otherwise`.
    pub fn hover_style(&self, target: &str, role: &str, otherwise: Option<Style>) -> Style {
        if self.hover.on(target) {
            self.painter.hover_style(role)
        } else {
            otherwise.unwrap_or_else(|| self.style(role))
        }
    }

    /// The animated bar at (y, x) while target is hovered or being left.
    pub fn hover_bar(&mut self, target: &str, y: i32, x: i32) {
        if let Some((glyph, _)) = self.hover.frame(target) {
            let st = self.style("hover_accent").with(A_BOLD);
            self.put(y, x, glyph, st, None);
        }
    }

    pub fn message(&mut self, text: &str, error: bool) {
        let h = self.screen.rows;
        let st = self.style(if error { "error" } else { "message" });
        self.put(h - 1, 0, text, st, None);
    }

    // ---------- input ----------
    /// The next key or mouse event; None when the timeout passes (or a
    /// background result wakes the UI). Resize events update the screen.
    pub fn read_key(&mut self, timeout_ms: Option<u64>, motion: bool) -> Option<Event> {
        let ev = self.term.read_event(timeout_ms, motion)?;
        if let Event::Resize = ev {
            let (rows, cols) = crate::term::size();
            self.screen.resize(rows, cols);
            self.caps.refresh_cell_size();
            self.graphics_dirty = true;
            crate::term::write_all(b"\x1b[0m\x1b[H\x1b[2J");
        }
        Some(ev)
    }

    pub fn set_mouse(&mut self, on: bool) {
        self.term.set_mouse(on);
    }

    /// Single-line input on the bottom row. None on Esc.
    pub fn prompt(&mut self, label: &str, initial: &str) -> Option<String> {
        let mut buf: Vec<char> = initial.chars().collect();
        let mut pos = buf.len();
        let label_len = label.chars().count();
        let result = loop {
            let (h, w) = self.size();
            let text: String = buf.iter().collect();
            let start = (label_len + pos).saturating_sub((w - 2).max(0) as usize);
            let shown: String = format!("{label}{text}").chars().skip(start).collect();
            self.put(h - 1, 0, &" ".repeat(w as usize), Style::default(), None);
            let st = self.style("message");
            self.put(h - 1, 0, &shown, st, None);
            self.screen.cursor = Some((h - 1, ((label_len + pos - start) as i32).min(w - 2)));
            self.refresh();
            let Some(ev) = self.read_key(None, false) else { continue };
            let (name, ch) = match ev {
                Event::Key { name, ch } => (name, ch),
                _ => continue,
            };
            match name.as_str() {
                "enter" => break Some(text),
                "esc" => break None,
                "backspace" => {
                    if pos > 0 {
                        buf.remove(pos - 1);
                        pos -= 1;
                    }
                }
                "del" => {
                    if pos < buf.len() {
                        buf.remove(pos);
                    }
                }
                "left" => pos = pos.saturating_sub(1),
                "right" => pos = (pos + 1).min(buf.len()),
                "home" | "ctrl-a" => pos = 0,
                "end" | "ctrl-e" => pos = buf.len(),
                "ctrl-u" => {
                    buf.drain(..pos);
                    pos = 0;
                }
                _ => {
                    if let Some(c) = ch {
                        buf.insert(pos, c);
                        pos += 1;
                    }
                }
            }
        };
        self.screen.cursor = None;
        result
    }

    pub fn confirm(&mut self, question: &str) -> bool {
        match self.prompt(&format!("{question} [y/N] "), "") {
            Some(a) => matches!(a.trim().to_lowercase().as_str(), "y" | "yes"),
            None => false,
        }
    }

    /// Show a box and wait for one key: its name, "resize", "unsupported" or
    /// None if cancelled. Esc cancels; Esc a second time means Esc itself.
    pub fn capture_key(&mut self, title: &str, lines: &[String]) -> Option<String> {
        let width = 44.max(lines.iter().map(|l| l.chars().count() as i32).max().unwrap_or(0) + 6);
        let (y, x, _, w) = self.centered_box(lines.len() as i32 + 5, width, title, "Esc cancels");
        let st = self.style("text");
        for (i, line) in lines.iter().enumerate() {
            self.put(y + 2 + i as i32, x + 3, line, st, Some(w - 6));
        }
        self.refresh();
        let name = loop {
            match self.read_key(None, false) {
                Some(Event::Resize) => return Some("resize".into()),
                Some(Event::Key { name, .. }) => break name,
                _ => continue,
            }
        };
        if name != "esc" {
            return Some(name);
        }
        let (y, x, _, w) = self.centered_box(5, width, title, "");
        self.put(y + 2, x + 3, "Press Esc again to use Esc, any other key to cancel", st, Some(w - 6));
        self.refresh();
        loop {
            match self.read_key(None, false) {
                Some(Event::Key { name, .. }) => return if name == "esc" { Some("esc".into()) } else { None },
                Some(Event::Resize) => return None,
                _ => continue,
            }
        }
    }

    /// A box with a question; the key pressed if it is one of choices, else None.
    pub fn ask_choice(&mut self, title: &str, lines: &[String], choices: &[&str]) -> Option<String> {
        let width = 44.max(lines.iter().map(|l| l.chars().count() as i32).max().unwrap_or(0) + 6);
        let (y, x, _, w) = self.centered_box(lines.len() as i32 + 4, width, title, "");
        let st = self.style("text");
        for (i, line) in lines.iter().enumerate() {
            self.put(y + 2 + i as i32, x + 3, line, st, Some(w - 6));
        }
        self.refresh();
        loop {
            match self.read_key(None, false) {
                Some(Event::Key { name, .. }) => return if choices.contains(&name.as_str()) { Some(name) } else { None },
                Some(Event::Resize) => return None,
                _ => continue,
            }
        }
    }

    /// Wait for any key (a resize counts as one).
    pub fn wait_key(&mut self) -> Option<String> {
        loop {
            match self.read_key(None, false) {
                Some(Event::Key { name, .. }) => return Some(name),
                Some(Event::Resize) => return None,
                _ => continue,
            }
        }
    }
}

/// Something that owns the UI and can redraw the whole screen (for popups).
pub trait Host {
    fn ui(&mut self) -> &mut Ui;
    /// Draw the whole screen into the buffer (not sent: the popup sends it).
    fn repaint(&mut self);
    fn preview_theme(&mut self, _name: &str) {}
}

/// Redraw what's behind a popup without sending it.
pub fn repaint_behind(h: &mut dyn Host) {
    h.ui().deferred += 1;
    h.repaint();
    h.ui().deferred -= 1;
}

/// A list in a box. j/k or arrows move, Enter picks, Esc cancels.
/// theme_preview: names to preview as the highlight moves (the theme picker).
pub fn popup_list(h: &mut dyn Host, title: &str, items: &[String], index: usize, theme_preview: Option<&[String]>) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    h.ui().hover.reset();
    h.ui().hide_graphics();
    let r = popup_loop(h, title, items, index, theme_preview);
    h.ui().hover.reset();
    r
}

fn popup_loop(h: &mut dyn Host, title: &str, items: &[String], mut index: usize, theme_preview: Option<&[String]>) -> Option<usize> {
    let mut background = true;
    loop {
        if background {
            repaint_behind(h);
        }
        background = false;
        let ui = h.ui();
        let (sh, _) = ui.size();
        let rows = (items.len() as i32).min((sh - 6).max(1));
        let widest = items.iter().map(|t| t.chars().count() as i32).max().unwrap_or(0);
        let (y, x, _, w) = ui.centered_box(rows + 2, widest + 8, title, "Enter / Esc");
        let mut first = (index as i32 - rows + 1).min(items.len() as i32 - rows).max(0);
        first = first.min(index as i32);
        for r in 0..rows {
            let i = (first + r) as usize;
            let target = format!("popup:{i}");
            let st = if i == index { ui.painter.cursor(ui.style("text")) } else { ui.hover_style(&target, "text", None) };
            ui.put(y + 1 + r, x + 1, &ljust(&format!(" {}", items[i]), (w - 2) as usize), st, Some(w - 2));
            if i != index {
                ui.hover_bar(&target, y + 1 + r, x + 1);
            }
        }
        ui.refresh();
        let wait = if ui.hover.animating() { Some(30) } else { None };
        let Some(ev) = ui.read_key(wait, true) else { continue };
        let mut moved = false;
        match ev {
            Event::Resize => {
                background = true;
                continue;
            }
            Event::Key { name, .. } => match name.as_str() {
                "enter" => return Some(index),
                "esc" | "q" => return None,
                "down" | "j" | "tab" => {
                    index = (index + 1) % items.len();
                    moved = true;
                }
                "up" | "k" | "shift-tab" => {
                    index = (index + items.len() - 1) % items.len();
                    moved = true;
                }
                _ => {}
            },
            Event::Mouse(m) => {
                let inside = y + 1 <= m.y && m.y < y + 1 + rows && x < m.x && m.x < x + w - 1;
                let over = first + m.y - y - 1;
                match m.kind {
                    MouseKind::Back => return None,
                    MouseKind::Move => {
                        let t = if inside && (over as usize) < items.len() { Some(format!("popup:{over}")) } else { None };
                        h.ui().hover.set(t);
                        continue;
                    }
                    MouseKind::Click | MouseKind::Double if !inside => return None,
                    MouseKind::WheelUp | MouseKind::WheelDown if inside => {
                        let step: i32 = if m.kind == MouseKind::WheelUp { -1 } else { 1 };
                        index = (index as i32 + step).clamp(0, items.len() as i32 - 1) as usize;
                        moved = true;
                    }
                    MouseKind::Click | MouseKind::Double => {
                        if (over as usize) < items.len() && over >= 0 {
                            let picked = over as usize;
                            if m.kind == MouseKind::Double || picked == index {
                                return Some(picked);
                            }
                            index = picked;
                            moved = true;
                        }
                    }
                    _ => {}
                }
            }
        }
        if moved {
            if let Some(names) = theme_preview {
                h.preview_theme(&names[index]);
                background = true; // a theme preview recolours everything
            }
        }
    }
}

pub fn keys_label(keys: &[String], empty: &str) -> String {
    crate::keys::keys_label(keys, empty)
}

#[allow(dead_code)]
pub fn pretty(k: &str) -> String {
    display_key(k)
}
