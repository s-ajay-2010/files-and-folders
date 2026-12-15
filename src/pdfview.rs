//! PDF preview in the Files tab and a full-screen page viewer.
//!
//! The preview shows page 1 as a picture (when the terminal can show
//! pictures and a page renderer is installed) or as text. Enter opens the
//! viewer: ←/→ change page, t switches between page and text, j/k scroll text.

use std::sync::Arc;

use crate::app::App;
use crate::files::Source;
use crate::fs::Entry;
use crate::images::Loaded;
use crate::pdf::PdfInfo;
use crate::term::Event;

pub fn page_mode_possible(app: &App) -> bool {
    app.cfg.image_previews && app.picture_mode().is_some() && crate::pdf::can_render()
}

/// Show page pictures (rather than text) by default? 'auto' only does so
/// with real-pixel renderers: at character-block resolution text is a smudge.
pub fn prefers_pages(app: &App) -> bool {
    let setting = app.cfg.pdf_preview.as_str();
    if setting == "text" || !page_mode_possible(app) {
        return false;
    }
    setting == "page" || matches!(app.picture_mode(), Some("kitty") | Some("iterm") | Some("sixel"))
}

pub fn info_line(info: &PdfInfo, page: usize) -> String {
    let pages = if info.pages > 0 { info.pages.to_string() } else { "?".into() };
    let mut parts = vec![format!("PDF · page {page} of {pages}")];
    if !info.title.is_empty() {
        parts.push(info.title.clone());
    }
    if !info.author.is_empty() {
        parts.push(info.author.clone());
    }
    if info.encrypted {
        parts.push("encrypted".into());
    }
    parts.join("  ·  ")
}

/// Info line + the page's text. Returns the number of text lines (for scrolling).
fn draw_text(app: &mut App, e: &Arc<Entry>, page: usize, area: crate::ui::Rect, scroll: usize) -> usize {
    let (y, x, cols, rows) = area;
    let key = format!("pdf-text\0{}\0{}\0{page}", e.path, e.mtime());
    let ent = e.clone();
    let result = app.files.loader.request(&key, move || {
        let src = match ent.local_path() {
            Ok(s) => s,
            Err(err) => return Loaded::error(err),
        };
        let info = crate::pdf::info(&src);
        let (lines, via) = match crate::pdf::text(&src, page, page) {
            Ok((body, via)) => {
                let body = body.trim_matches('\n');
                if body.trim().is_empty() {
                    (vec![vec![("(no text on this page; it may be a scan)".to_string(), "dim".to_string())]], via)
                } else {
                    (crate::preview::text_lines(body, 10_000, "text"), via)
                }
            }
            Err(err) => (vec![vec![(err, "dim".to_string())]], "-"),
        };
        Loaded { lines, info: format!("{}  ·  text via {via}", info_line(&info, page)), ..Default::default() }
    });
    let dim = app.ui.style("dim");
    let Some(r) = result else {
        app.ui.put(y, x, "reading PDF…", dim, Some(cols));
        return 0;
    };
    if let Some(err) = &r.error {
        app.ui.put(y, x, &format!("no preview: {err}"), dim, Some(cols));
        return 0;
    }
    app.ui.put(y, x, &r.info, dim, Some(cols));
    for (i, line) in r.lines.iter().skip(scroll).take((rows - 2).max(0) as usize).enumerate() {
        app.ui.put_row(y + 2 + i as i32, x, line, cols);
    }
    r.lines.len()
}

pub fn draw_preview(app: &mut App, e: &Arc<Entry>, y: i32, x: i32, cols: i32, rows: i32) {
    if prefers_pages(app) {
        app.draw_picture(e, (y, x, cols, rows), false, Source::PdfPage(1));
    } else {
        draw_text(app, e, 1, (y, x, cols, rows), 0);
    }
}

/// Full-screen viewer. Returns when the user presses another key.
pub fn view(app: &mut App, e: &Arc<Entry>) {
    let pages = match e.local_path() {
        Ok(p) => crate::pdf::info(&p).pages.max(1),
        Err(err) => {
            app.files_error(format!("Cannot open PDF: {err}"));
            return;
        }
    };
    let (mut page, mut scroll) = (1usize, 0usize);
    let mut page_mode = prefers_pages(app);
    loop {
        let (busy0, before) = (app.files.loader.busy(), app.files.loader.version());
        app.ui.begin_frame();
        app.ui.erase();
        let (h, w) = app.ui.size();
        app.ui.bar(0, &format!(" {}   page {page}/{pages}   ({})", e.name, if page_mode { "page" } else { "text" }), "header");
        let mut total = 0;
        if page_mode {
            app.draw_picture(e, (2, 0, w, h - 3), true, Source::PdfPage(page));
        } else {
            total = draw_text(app, e, page, (2, 2, w - 4, h - 3), scroll);
        }
        let hint = format!(" ←/→ page   g/G first/last   t page/text{}   any other key: back", if page_mode { "" } else { "   j/k scroll" });
        app.ui.bar(h - 1, &hint, "status");
        app.ui.present();
        let busy = busy0 || app.files.loader.busy() || app.files.loader.version() != before;
        let Some(ev) = app.ui.read_key(if busy { Some(150) } else { None }, false) else { continue };
        let name = match ev {
            Event::Key { name, .. } => name,
            _ => continue,
        };
        let own = app.cfg.keymap.action(&name).map(|s| s.to_string());
        match name.as_str() {
            "right" | "l" | "space" | "pgdn" => {
                page = (page + 1).min(pages);
                scroll = 0;
            }
            "left" | "h" | "backspace" | "pgup" => {
                page = page.saturating_sub(1).max(1);
                scroll = 0;
            }
            "g" | "home" => {
                page = 1;
                scroll = 0;
            }
            "G" | "end" => {
                page = pages;
                scroll = 0;
            }
            "t" => {
                if !page_mode && !page_mode_possible(app) {
                    app.files_error("Page pictures need picture previews on and poppler installed");
                    continue;
                }
                page_mode = !page_mode;
            }
            _ if name == "down" || name == "j" || own.as_deref() == Some("down") => {
                if page_mode {
                    page = (page + 1).min(pages);
                    scroll = 0;
                } else {
                    scroll = (scroll + 1).min(total.saturating_sub((h - 5).max(0) as usize));
                }
            }
            _ if name == "up" || name == "k" || own.as_deref() == Some("up") => {
                if page_mode {
                    page = page.saturating_sub(1).max(1);
                    scroll = 0;
                } else {
                    scroll = scroll.saturating_sub(1);
                }
            }
            _ => return,
        }
    }
}
