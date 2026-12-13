//! The animated hover highlight, shared by every part of the UI.
//!
//! Whatever is under the mouse is a *target*: a key that names a thing on
//! screen, such as "list:0:4", "tab:help" or "popup:3". Hovering it grows a
//! bar in over a few frames (▏▎▍▌) and then gives it the theme's hover
//! colours; the target the mouse left shrinks its bar back out.

use std::time::Instant;

pub const BAR: [&str; 4] = ["▏", "▎", "▍", "▌"];
pub const FRAME: f64 = 0.03; // seconds per animation frame

pub struct Hover {
    pub target: Option<String>,
    pub since: Instant,
    leaving: Vec<(String, Instant)>,
}

impl Hover {
    pub fn new() -> Hover {
        Hover { target: None, since: Instant::now(), leaving: Vec::new() }
    }

    /// target: what the mouse is over now, or None.
    pub fn set(&mut self, target: Option<String>) {
        if target == self.target {
            return;
        }
        let now = Instant::now();
        if let Some(old) = self.target.take() {
            self.leaving.push((old, now));
        }
        if let Some(t) = &target {
            self.leaving.retain(|(l, _)| l != t); // coming back: no exit animation
        }
        self.target = target;
        self.since = now;
    }

    pub fn reset(&mut self) {
        self.target = None;
        self.leaving.clear();
    }

    /// (bar glyph, fully hovered) for target, or None if it isn't hovered.
    pub fn frame(&self, target: &str) -> Option<(&'static str, bool)> {
        if self.target.as_deref() == Some(target) {
            let step = ((self.since.elapsed().as_secs_f64() / FRAME) as usize).min(BAR.len() - 1);
            return Some((BAR[step], step >= 1));
        }
        for (t, since) in &self.leaving {
            if t == target {
                let gone = (since.elapsed().as_secs_f64() / FRAME) as i64;
                let step = BAR.len() as i64 - 2 - gone;
                return if step >= 0 { Some((BAR[step as usize], false)) } else { None };
            }
        }
        None
    }

    pub fn on(&self, target: &str) -> bool {
        self.frame(target).map_or(false, |f| f.1)
    }

    /// True while a bar is still growing or shrinking (draw again soon).
    pub fn animating(&mut self) -> bool {
        let span = FRAME * BAR.len() as f64;
        self.leaving.retain(|(_, since)| since.elapsed().as_secs_f64() < span);
        if !self.leaving.is_empty() {
            return true;
        }
        self.target.is_some() && self.since.elapsed().as_secs_f64() < span
    }

    pub fn target_kind(&self) -> Option<&str> {
        self.target.as_deref().map(|t| t.split(':').next().unwrap_or(""))
    }
}
