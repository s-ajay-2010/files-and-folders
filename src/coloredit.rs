//! Popups for editing colours: a palette picker and a per-role style editor.
//!
//! Both redraw the screen behind them so it shows the latest colours, and the
//! style editor applies every change at once so the rest of the UI updates live.

use crate::app::App;
use crate::screen::Style;
use crate::themes::{color_label, StyleSpec};
use crate::ui::repaint_behind;

const EDIT_ATTRS: [&str; 5] = ["bold", "dim", "underline", "reverse", "italic"];

/// Choose a colour from the terminal's palette: a colour number, -1 for the
/// terminal default, or None if cancelled.
pub fn pick_color(app: &mut App, title: &str, current: i32) -> Option<i32> {
    let n = app.ui.painter.colors();
    if n == 0 {
        return None;
    }
    let cols = if n >= 16 { 16 } else { 8 };
    let mut idx = if (0..n).contains(&current) { current } else { 0 };
    loop {
        repaint_behind(app);
        let rows = (n + cols - 1) / cols;
        let (sh, _) = app.ui.size();
        let visible = rows.min(sh - 8).max(1);
        let first_row = (idx / cols - visible / 2).min(rows - visible).max(0);
        let footer = "arrows move  Enter pick  d default  n number  Esc cancel";
        let ui = &mut app.ui;
        let (y, x, _, w) = ui.centered_box(visible + 6, (cols * 3 + 6).max(footer.chars().count() as i32 + 6), title, footer);
        let x0 = x + (w - cols * 3) / 2;
        for r in 0..visible {
            let row = first_row + r;
            for c in 0..cols {
                let i = row * cols + c;
                if i >= n {
                    break;
                }
                let cell = if i == idx { "[ ]" } else { "   " };
                let st = ui.painter.swatch(i).unwrap_or_else(|| ui.style("text"));
                ui.put(y + 2 + r, x0 + c * 3, cell, st, None);
            }
        }
        let label = color_label(idx);
        let name = if label == idx.to_string() { label } else { format!("{idx} ({label})") };
        let text = ui.style("text");
        ui.put(y + 3 + visible, x + 3, &crate::util::ljust(&format!("Colour {name}"), (w - 6).max(0) as usize), text, None);
        if let Some(sample) = ui.painter.swatch(idx) {
            ui.put(y + 3 + visible, x + w - 12, " sample ", sample, None);
        }
        ui.refresh();
        let key = ui.wait_key().unwrap_or_default();
        match key.as_str() {
            "enter" | "space" => return Some(idx),
            "esc" | "q" => return None,
            "d" => return Some(-1),
            "n" => {
                let t = app.ui.prompt(&format!("Colour number (0-{}): ", n - 1), "");
                if let Some(v) = t.and_then(|t| t.trim().parse::<i32>().ok()).filter(|v| (0..n).contains(v)) {
                    return Some(v);
                }
                continue;
            }
            _ => {}
        }
        let mv = match key.as_str() {
            "left" | "h" => -1,
            "right" | "l" => 1,
            "up" | "k" => -cols,
            "down" | "j" => cols,
            "pgup" => -cols * visible,
            "pgdn" => cols * visible,
            "home" => -n,
            "end" => n,
            _ => 0,
        };
        idx = (idx + mv).clamp(0, n - 1);
    }
}

/// Edit one role's style: foreground, background and attributes. The new
/// style string, or None if cancelled (the caller restores the old one).
pub fn edit_style(app: &mut App, role: &str, label: &str, spec_text: &str) -> Option<String> {
    let mut spec = StyleSpec::parse(spec_text).unwrap_or_default();
    let original = spec.to_string();
    let fields: Vec<&str> = ["fg", "bg"].into_iter().chain(EDIT_ATTRS).chain(["done"]).collect();
    let mut index = 0usize;
    let n = app.ui.painter.colors();
    loop {
        repaint_behind(app);
        let ui = &mut app.ui;
        let (y, x, h, w) = ui.centered_box(fields.len() as i32 + 8, 54, &format!("Colour: {label}"), "Enter done  Esc cancel");
        let top = y + 2;
        for (i, field) in fields.iter().enumerate() {
            let selected = i == index;
            let st = if selected { ui.painter.cursor(ui.style("text")) } else { ui.style("text") };
            let yy = top + i as i32;
            match *field {
                "fg" | "bg" => {
                    let value = if *field == "fg" { spec.fg } else { spec.bg };
                    let name = if *field == "fg" { "Foreground" } else { "Background" };
                    let text = format!("{name:<12} ◂ {:<16} ▸", color_label(value));
                    ui.put(yy, x + 3, &text, st, None);
                    let sw = if value >= 0 { ui.painter.swatch(value) } else { None };
                    let (s, t): (Style, &str) = match sw {
                        Some(s) => (s, "    "),
                        None => (ui.style("dim"), "term"),
                    };
                    ui.put(yy, x + 3 + text.chars().count() as i32 + 2, t, s, None);
                }
                "done" => ui.put(yy + 1, x + 3, "  Done  ", st, None),
                attr => {
                    let mut cap = attr.to_string();
                    cap[..1].make_ascii_uppercase();
                    let text = format!("[{}] {cap}", if spec.has_attr(attr) { "x" } else { " " });
                    ui.put(yy, x + 3, &crate::util::ljust(&text, 16), st, None);
                }
            }
        }
        let sample_y = top + fields.len() as i32 + 2;
        let dim = ui.style("dim");
        ui.put(sample_y, x + 3, "Preview: ", dim, None);
        let rs = ui.style(role);
        ui.put(sample_y, x + 12, &format!("  {label} sample  "), rs, None);
        ui.put(sample_y + 1, x + 3, &crate::util::cut(&format!("Style:   {spec}"), (w - 6).max(0) as usize), dim, None);
        let hint = if ["fg", "bg"].contains(&fields[index]) { "←→ change  Enter palette  d default" } else { "Space/Enter toggle" };
        ui.put(y + h - 2, x + 3, hint, dim, None);
        ui.refresh();
        let key = ui.wait_key().unwrap_or_default();
        let field = fields[index];
        match key.as_str() {
            "esc" | "q" => {
                crate::settings::set_role(app, role, &original);
                return None;
            }
            "down" | "j" | "tab" => index = (index + 1) % fields.len(),
            "up" | "k" | "shift-tab" => index = (index + fields.len() - 1) % fields.len(),
            "enter" | "space" if field == "done" => return Some(spec.to_string()),
            _ if field == "fg" || field == "bg" => {
                let mut value = if field == "fg" { spec.fg } else { spec.bg };
                match key.as_str() {
                    "left" | "h" | "right" | "l" if n > 0 => {
                        let step = if matches!(key.as_str(), "left" | "h") { -1 } else { 1 };
                        value = (value + 1 + step).rem_euclid(n + 1) - 1; // cycles default, 0..n-1
                    }
                    "enter" => {
                        let title = if field == "fg" { "Foreground" } else { "Background" };
                        if let Some(p) = pick_color(app, title, value) {
                            value = p;
                        }
                    }
                    "d" => value = -1,
                    _ => continue,
                }
                if field == "fg" {
                    spec.fg = value;
                } else {
                    spec.bg = value;
                }
                crate::settings::set_role(app, role, &spec.to_string());
            }
            "enter" | "space" => {
                spec.toggle_attr(field);
                crate::settings::set_role(app, role, &spec.to_string());
            }
            _ => {}
        }
    }
}
