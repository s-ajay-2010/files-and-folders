//! Folder sizes measured in one run are shown at once in the next (as "≈"
//! estimates) and replaced when measured again.
mod common;
use common::*;

#[test]
fn folder_sizes_are_remembered_between_runs() {
    let t = Tmp::new();
    t.write("big/a.bin", vec![1u8; 300_000]);
    t.write("big/deep/b.bin", vec![2u8; 200_000]);
    t.write("small/c.txt", "hello");
    let home = t.path(".home");
    let opts = || Opts { home: Some(home.clone()), ..Default::default() };

    let mut fx = Fx::start(t.dir.path(), opts());
    assert!(!fx.text().contains("488.3K"), "sizes shown before measuring");
    fx.press(&["U"]);
    fx.expect("488.3K"); // 500,000 bytes, measured now
    assert!(!fx.text().contains("≈"));
    drop(fx);
    assert!(home.join("cache/fx/dirsizes.json").exists(), "sizes were not saved");

    // next run: the saved totals at once, marked as estimates
    let mut fx = Fx::start(t.dir.path(), opts());
    fx.expect("≈488.3K");
    fx.expect("≈5B");
    // a change deep inside doesn't change big/'s own listing: the estimate is
    // out of date until measured again
    t.write("big/deep/b.bin", vec![2u8; 700_000]);
    fx.press(&["U"]);
    fx.expect("976.6K");
    assert!(!fx.text().contains("≈976.6K") && !fx.text().contains("≈488.3K"));
}
