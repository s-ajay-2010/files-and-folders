//! A cell buffer for the whole terminal. Drawing goes to the back buffer;
//! refresh() sends only the cells that differ from what the terminal shows.

use unicode_width::UnicodeWidthChar;

pub const A_BOLD: u8 = 1;
pub const A_DIM: u8 = 2;
pub const A_UNDERLINE: u8 = 4;
pub const A_REVERSE: u8 = 8;
pub const A_ITALIC: u8 = 16;
pub const A_BLINK: u8 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Color {
    #[default]
    Default,
    Idx(u8),
    Rgb(u8, u8, u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Style {
    pub fg: Color,
    pub bg: Color,
    pub attrs: u8,
}

impl Style {
    pub fn with(mut self, attrs: u8) -> Style {
        self.attrs |= attrs;
        self
    }

    /// The SGR sequence that sets this style from scratch.
    pub fn sgr(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"\x1b[0");
        for (bit, code) in [(A_BOLD, "1"), (A_DIM, "2"), (A_ITALIC, "3"), (A_UNDERLINE, "4"), (A_BLINK, "5"), (A_REVERSE, "7")] {
            if self.attrs & bit != 0 {
                out.push(b';');
                out.extend_from_slice(code.as_bytes());
            }
        }
        color_sgr(out, self.fg, false);
        color_sgr(out, self.bg, true);
        out.push(b'm');
    }
}

fn color_sgr(out: &mut Vec<u8>, c: Color, bg: bool) {
    // the same codes ncurses sends for xterm-256color
    match c {
        Color::Default => {}
        Color::Idx(n) if n < 8 => out.extend_from_slice(format!(";{}{}", if bg { 4 } else { 3 }, n).as_bytes()),
        Color::Idx(n) if n < 16 => out.extend_from_slice(format!(";{}{}", if bg { 10 } else { 9 }, n - 8).as_bytes()),
        Color::Idx(n) => out.extend_from_slice(format!(";{};5;{}", if bg { 48 } else { 38 }, n).as_bytes()),
        Color::Rgb(r, g, b) => out.extend_from_slice(format!(";{};2;{};{};{}", if bg { 48 } else { 38 }, r, g, b).as_bytes()),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String, // one character (wide chars occupy two cells: the second is "")
    pub style: Style,
}

impl Cell {
    fn blank() -> Cell {
        Cell { text: " ".into(), style: Style::default() }
    }
    fn invalid() -> Cell {
        Cell { text: "\u{0}".into(), style: Style::default() }
    }
}

pub struct Screen {
    pub rows: i32,
    pub cols: i32,
    back: Vec<Cell>,
    front: Vec<Cell>,
    pub cursor: Option<(i32, i32)>, // shown at (y, x) after refresh, or hidden
    cursor_shown: bool,
}

/// Characters fx may draw: printable ones, and Nerd Font icons (private use).
pub fn drawable(c: char) -> bool {
    let o = c as u32;
    if (0xE000..=0xF8FF).contains(&o) || o >= 0xF0000 {
        return true;
    }
    !c.is_control() && o != 0xAD && !(0x200B..=0x200F).contains(&o) && !(0x2028..=0x202E).contains(&o)
}

pub fn char_width(c: char) -> usize {
    let o = c as u32;
    if (0xE000..=0xF8FF).contains(&o) || o >= 0xF0000 {
        return 1;
    }
    c.width().unwrap_or(0)
}

/// Display width of a string, as put() lays it out.
pub fn str_width(s: &str) -> usize {
    s.chars().map(|c| if drawable(c) { char_width(c).max(1) } else { 1 }).sum()
}

impl Screen {
    pub fn new(rows: i32, cols: i32) -> Screen {
        let n = (rows.max(1) * cols.max(1)) as usize;
        Screen { rows, cols, back: vec![Cell::blank(); n], front: vec![Cell::invalid(); n], cursor: None, cursor_shown: true }
    }

    pub fn resize(&mut self, rows: i32, cols: i32) {
        *self = Screen::new(rows, cols);
    }

    pub fn erase(&mut self) {
        for c in self.back.iter_mut() {
            *c = Cell::blank();
        }
    }

    /// Repaint every cell on the next refresh.
    pub fn invalidate(&mut self) {
        for c in self.front.iter_mut() {
            *c = Cell::invalid();
        }
    }

    pub fn invalidate_rows(&mut self, y: i32, n: i32) {
        for row in y.max(0)..(y + n).min(self.rows) {
            for x in 0..self.cols {
                self.front[(row * self.cols + x) as usize] = Cell::invalid();
            }
        }
    }

    fn idx(&self, y: i32, x: i32) -> usize {
        (y * self.cols + x) as usize
    }

    pub fn cell(&self, y: i32, x: i32) -> Option<&Cell> {
        if y < 0 || x < 0 || y >= self.rows || x >= self.cols {
            return None;
        }
        Some(&self.back[self.idx(y, x)])
    }

    /// Draw text at (y, x), clipped to the screen and to maxw columns.
    /// Returns the number of columns used.
    pub fn put(&mut self, y: i32, x: i32, s: &str, style: Style, maxw: Option<i32>) -> i32 {
        if y < 0 || y >= self.rows || x < 0 || x >= self.cols {
            return 0;
        }
        let mut limit = self.cols - x;
        if let Some(m) = maxw {
            limit = limit.min(m);
        }
        if limit <= 0 {
            return 0;
        }
        let mut col = x;
        let end = x + limit;
        for c in s.chars() {
            let c = if drawable(c) { c } else { '?' };
            let w = char_width(c) as i32;
            if w == 0 {
                // combining mark: attach to the previous cell
                if col > x {
                    let i = self.idx(y, col - 1);
                    if !self.back[i].text.is_empty() {
                        self.back[i].text.push(c);
                    }
                }
                continue;
            }
            if col + w > end {
                break;
            }
            // overwriting half of a wide character: blank its other half
            let i = self.idx(y, col);
            if self.back[i].text.is_empty() && col > 0 {
                let j = self.idx(y, col - 1);
                self.back[j] = Cell::blank();
            }
            self.back[i] = Cell { text: c.to_string(), style };
            if w == 2 {
                let j = self.idx(y, col + 1);
                self.back[j] = Cell { text: String::new(), style };
            } else if col + 1 < self.cols {
                let j = self.idx(y, col + 1);
                if self.back[j].text.is_empty() {
                    self.back[j] = Cell::blank();
                }
            }
            col += w;
        }
        col - x
    }

    /// Change the style of cells without touching their text.
    #[allow(dead_code)]
    pub fn restyle(&mut self, y: i32, x: i32, n: i32, style: Style) {
        for col in x.max(0)..(x + n).min(self.cols) {
            if y >= 0 && y < self.rows {
                let i = self.idx(y, col);
                self.back[i].style = style;
            }
        }
    }

    /// The bytes that bring the terminal up to date with the back buffer.
    pub fn render(&mut self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4096);
        let mut cur_style: Option<Style> = None;
        let mut pos: Option<(i32, i32)> = None;
        if self.cursor_shown {
            out.extend_from_slice(b"\x1b[?25l");
            self.cursor_shown = false;
        }
        for y in 0..self.rows {
            let mut x = 0;
            while x < self.cols {
                let i = self.idx(y, x);
                if self.back[i] == self.front[i] {
                    x += 1;
                    continue;
                }
                let cell = &self.back[i];
                if cell.text.is_empty() {
                    // second half of a wide char: drawn with the first half
                    x += 1;
                    continue;
                }
                if pos != Some((y, x)) {
                    out.extend_from_slice(format!("\x1b[{};{}H", y + 1, x + 1).as_bytes());
                }
                if cur_style != Some(cell.style) {
                    cell.style.sgr(&mut out);
                    cur_style = Some(cell.style);
                }
                out.extend_from_slice(cell.text.as_bytes());
                let w = cell.text.chars().next().map(char_width).unwrap_or(1).max(1) as i32;
                self.front[i] = cell.clone();
                if w == 2 && x + 1 < self.cols {
                    let j = self.idx(y, x + 1);
                    self.front[j] = self.back[j].clone();
                }
                x += w;
                pos = if x < self.cols { Some((y, x)) } else { None };
            }
        }
        if cur_style.is_some() {
            out.extend_from_slice(b"\x1b[0m");
        }
        if let Some((y, x)) = self.cursor {
            out.extend_from_slice(format!("\x1b[{};{}H\x1b[?25h", y + 1, x + 1).as_bytes());
            self.cursor_shown = true;
        }
        out
    }
}
