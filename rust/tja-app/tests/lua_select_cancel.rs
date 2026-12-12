//! Host test of a canceled Lua song select: the activity's `"cancel"` answer hands over to the
//! skin's `_title` stage (C# `regular_song_select` Script.lua:29 `Exit("title")`), so the screen does
//! not fall back to the hand-written select. A skin without `_title` keeps the old exit.

use std::fs;
use std::path::PathBuf;

use tja_app::lua_select::{LuaSelectExit, LuaSelectScreen};
use tja_lua::api::input::Pad;

/// A minimal skin: the select activity cancels on the Cancel pad, the title logs its activation.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str, with_title: bool) -> Layout {
        let root =
            std::env::temp_dir().join(format!("tja-select-cancel-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let skin = root.join("System/Test Skin");
        fs::create_dir_all(skin.join("Modules/Activities/song_select_core")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        fs::write(
            skin.join("Modules/Activities/song_select_core/Script.lua"),
            "function update() if INPUT:Pressed(\"Cancel\") then return \"cancel\" end end\nfunction draw() end\n",
        )
        .unwrap();
        if with_title {
            fs::create_dir_all(skin.join("Modules/Stages/_title")).unwrap();
            fs::write(
                skin.join("Modules/Stages/_title/Script.lua"),
                "function activate() debugLog(\"title activate\") end\nfunction update() end\nfunction draw() end\n",
            )
            .unwrap();
        }
        Layout { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("System/Test Skin")
    }

    fn global(&self) -> PathBuf {
        self.root.join("Global")
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn press(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, 480, 270, *now);
    *now += 16.667;
    screen.pad(pad, false);
    screen.render(pixels, 480, 270, *now);
    *now += 16.667;
}

#[test]
fn a_cancel_opens_the_title_instead_of_leaving() {
    let layout = Layout::new("title", true);
    let mut screen =
        LuaSelectScreen::open(&layout.skin(), &layout.global(), None, "ja", false).unwrap();
    let mut pixels = vec![0u32; 480 * 270];
    let mut now = 0.0;
    for _ in 0..10 {
        screen.render(&mut pixels, 480, 270, now);
        now += 16.667;
    }
    press(&mut screen, &mut pixels, &mut now, Pad::CANCEL);
    let mut exit = None;
    for _ in 0..240 {
        exit = exit.or(screen.render(&mut pixels, 480, 270, now));
        now += 16.667;
    }
    assert_eq!(
        screen.stage_name().as_deref(),
        Some("_title"),
        "the cancel runs the title stage"
    );
    assert!(
        screen.logs().iter().any(|line| line == "title activate"),
        "the title activated"
    );
    assert_eq!(exit, None, "the screen does not leave while the title runs");
}

#[test]
fn a_cancel_without_a_title_still_leaves() {
    let layout = Layout::new("no-title", false);
    let mut screen =
        LuaSelectScreen::open(&layout.skin(), &layout.global(), None, "ja", false).unwrap();
    let mut pixels = vec![0u32; 480 * 270];
    let mut now = 0.0;
    for _ in 0..10 {
        screen.render(&mut pixels, 480, 270, now);
        now += 16.667;
    }
    press(&mut screen, &mut pixels, &mut now, Pad::CANCEL);
    let mut exit = None;
    for _ in 0..10 {
        exit = exit.or(screen.render(&mut pixels, 480, 270, now));
        now += 16.667;
    }
    assert_eq!(
        exit,
        Some(LuaSelectExit::Cancel),
        "without a title the screen leaves"
    );
}
