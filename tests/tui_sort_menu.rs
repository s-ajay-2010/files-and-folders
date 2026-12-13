//! The sort menu (S, or a click on the status bar's sort label) and the default sort.
mod common;
use common::*;

const LABELS: [&str; 9] = [
    "Name (A → Z)",
    "Name (Z → A)",
    "Date modified (newest first)",
    "Date modified (oldest first)",
    "Size (largest first)",
    "Size (smallest first)",
    "Type (by extension)",
    "Type (by extension, reversed)",
    "Make the current order the default",
];

fn setup() -> Tmp {
    let t = Tmp::new();
    // names, sizes and dates in three different orders
    for (name, size, age) in [("apple.txt", 300, 30), ("banana.md", 100, 10), ("cherry.py", 200, 20)] {
        let p = t.write(name, vec![b'x'; size]);
        let when = 1_700_000_000 - age * 86400;
        let c = std::ffi::CString::new(p.to_str().unwrap()).unwrap();
        let ts = [libc::timespec { tv_sec: when, tv_nsec: 0 }, libc::timespec { tv_sec: when, tv_nsec: 0 }];
        unsafe { libc::utimensat(libc::AT_FDCWD, c.as_ptr(), ts.as_ptr(), 0) };
    }
    t
}

fn fx(t: &Tmp) -> Fx {
    Fx::start(t.dir.path(), Opts { home: Some(t.path(".home")), ..Default::default() })
}

/// The three files, in the order the list shows them.
fn order(fx: &Fx) -> Vec<&'static str> {
    let mut found = Vec::new();
    let lines = fx.lines();
    for line in &lines[1..lines.len() - 2] {
        let head: String = line.chars().take(60).collect();
        for n in ["apple.txt", "banana.md", "cherry.py"] {
            if head.contains(n) && !found.contains(&n) {
                found.push(n);
            }
        }
    }
    found
}

/// Open the menu and choose label (the menu opens on the current order, marked ●).
fn pick(fx: &mut Fx, label: &str) {
    fx.press(&["S"]);
    fx.expect("sort by");
    let current = fx.lines().into_iter().find_map(|l| l.split_once("● ").map(|(_, r)| r.to_string())).unwrap();
    let here = LABELS.iter().position(|l| current.starts_with(l)).unwrap() as i32;
    let target = LABELS.iter().position(|l| *l == label).unwrap() as i32;
    for _ in 0..(target - here).abs() {
        fx.press_wait(&[if target > here { "j" } else { "k" }], 0.1);
    }
    fx.press(&["<enter>"]);
}

#[test]
fn menu_sorts_by_date_and_size() {
    let t = setup();
    let mut fx = fx(&t);
    fx.expect("apple.txt");
    assert_eq!(order(&fx), ["apple.txt", "banana.md", "cherry.py"]);
    pick(&mut fx, "Date modified (newest first)");
    fx.expect("Sorted by Date modified (newest first)");
    assert_eq!(order(&fx), ["banana.md", "cherry.py", "apple.txt"]);
    pick(&mut fx, "Size (largest first)");
    fx.expect("Sorted by Size (largest first)");
    assert_eq!(order(&fx), ["apple.txt", "cherry.py", "banana.md"]);
    pick(&mut fx, "Type (by extension)");
    fx.expect("Sorted by Type");
    assert_eq!(order(&fx), ["banana.md", "cherry.py", "apple.txt"]); // md, py, txt
}

#[test]
fn escape_leaves_the_order_alone() {
    let t = setup();
    let mut fx = fx(&t);
    fx.expect("apple.txt");
    fx.press(&["S"]);
    fx.expect("sort by");
    fx.press(&["j", "j", "<esc>"]);
    assert_eq!(order(&fx), ["apple.txt", "banana.md", "cherry.py"]);
    assert!(fx.alive());
}

#[test]
fn click_on_the_sort_label_opens_the_menu() {
    let t = setup();
    let mut fx = fx(&t);
    fx.expect("sort:name");
    let (y, x) = fx.find("sort:name");
    fx.click(x + 2, y, false);
    fx.expect("Date modified (newest first)");
}

#[test]
fn make_default_is_saved_and_used_next_time() {
    let t = setup();
    let text = {
        let mut fx = fx(&t);
        fx.expect("apple.txt");
        pick(&mut fx, "Size (largest first)");
        fx.expect("Sorted by");
        pick(&mut fx, "Make the current order the default");
        fx.expect("Default sort: Size (largest first)");
        fx.config_text()
    };
    assert!(text.contains("sort = size"));
    assert!(text.contains("sort_reverse = yes"));
    let mut fx = Fx::start(t.dir.path(), Opts { config: None, home: Some(t.path(".home")), ..Default::default() });
    fx.expect("cherry.py");
    assert_eq!(order(&fx), ["apple.txt", "cherry.py", "banana.md"]);
}
