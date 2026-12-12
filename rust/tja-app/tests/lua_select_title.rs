//! Host test of the boot -> title -> dan select chain on the real OWM skin: after `_boot` the
//! `_title` main menu runs (C# enters it on the boot's `Exit("title")`, OpenTaiko.cs:872), and its
//! Fox Dojo entry (`Exit("stage", "dan_select")`, _title Script.lua:69-73) opens the skin's Lua
//! `dan_select` stage. Needs `TJA_OWM_CONTENT` (the OpenTaiko content root) and skips without it,
//! like the other host tests of the OWM skin.

use std::fs;
use std::path::PathBuf;

use tja_app::lua_select::{LuaSelectPaths, LuaSelectScreen};
use tja_lua::api::input::Pad;

/// A minimal skin: the boot hands to the title, the title opens the dan stage on a decide.
struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root =
            std::env::temp_dir().join(format!("tja-select-title-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Test Skin/Modules/Activities/song_select_core"))
            .unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        let skin = root.join("System/Test Skin");
        let write = |stage: &str, script: &str| {
            fs::create_dir_all(skin.join(format!("Modules/Stages/{stage}"))).unwrap();
            fs::write(
                skin.join(format!("Modules/Stages/{stage}/Script.lua")),
                script,
            )
            .unwrap();
        };
        write(
            "_boot",
            "function update() return Exit(\"title\") end\nfunction draw() end\n",
        );
        write(
            "_title",
            "function update() if INPUT:Pressed(\"Decide\") then return Exit(\"stage\", \"dan_select\") end end\nfunction draw() end\n",
        );
        write(
            "dan_select",
            "function activate() debugLog(\"dan activate\") end\nfunction update() end\nfunction draw() end\n",
        );
        fs::write(
            skin.join("Modules/Activities/song_select_core/Script.lua"),
            "function update() end\nfunction draw() end\n",
        )
        .unwrap();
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

#[test]
fn the_boot_enters_the_title_and_its_stage_exit_opens_that_stage() {
    let layout = Layout::new("chain");
    let mut screen = LuaSelectScreen::open_with_paths_and_boot(
        LuaSelectPaths {
            skin: &layout.skin(),
            global: &layout.global(),
            songs_root: None,
            save_path: None,
        },
        "ja",
        false,
        Default::default(),
        true,
    )
    .unwrap();
    let mut pixels = vec![0u32; 480 * 270];
    let mut now = 0.0;
    // The title's own switch (its default transition) has to finish before it takes input.
    for _ in 0..240 {
        screen.render(&mut pixels, 480, 270, now);
        now += 16.667;
    }
    assert_eq!(
        screen.stage_name().as_deref(),
        Some("_title"),
        "the boot's title exit runs the title stage"
    );
    screen.pad(Pad::DECIDE, true);
    screen.render(&mut pixels, 480, 270, now);
    now += 16.667;
    screen.pad(Pad::DECIDE, false);
    for _ in 0..240 {
        screen.render(&mut pixels, 480, 270, now);
        now += 16.667;
    }
    assert_eq!(
        screen.stage_name().as_deref(),
        Some("dan_select"),
        "the title's stage exit switches to dan_select"
    );
    assert!(
        screen.logs().iter().any(|line| line == "dan activate"),
        "the dan stage activated"
    );
    // The test skin has no nameplate ROActivity: that fallback notice is not the chain's.
    let notices: Vec<String> = screen
        .notices()
        .into_iter()
        .filter(|notice| !notice.starts_with("nameplate:"))
        .collect();
    assert!(notices.is_empty(), "the chain raised notices: {notices:#?}");
}

#[test]
fn the_boot_enters_the_title_and_the_dojo_opens_the_lua_dan_select() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut screen = LuaSelectScreen::open_with_paths_and_boot(
        LuaSelectPaths {
            skin: &root.join("System/Open-World Memories"),
            global: &root.join("Global"),
            songs_root: Some(&root.join("Songs")),
            save_path: None,
        },
        "ja",
        false,
        Default::default(),
        true,
    )
    .expect("the select opens");
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0f64;

    fn run(
        screen: &mut LuaSelectScreen,
        pixels: &mut [u32],
        now: &mut f64,
        frames: usize,
        step_ms: f64,
    ) {
        for _ in 0..frames {
            screen.render(pixels, 960, 540, *now);
            *now += step_ms;
        }
    }

    // The boot intro: a decide skips it (_boot Script.lua:222-225). The title then activates behind
    // its transition.
    run(&mut screen, &mut pixels, &mut now, 15, 33.334);
    screen.pad(Pad::DECIDE, true);
    screen.render(&mut pixels, 960, 540, now);
    now += 33.334;
    screen.pad(Pad::DECIDE, false);
    run(&mut screen, &mut pixels, &mut now, 120, 33.334);
    assert_eq!(
        screen.stage_name().as_deref(),
        Some("_title"),
        "the boot enters the title"
    );

    // The menu starts on Performance; walk to the Fox Dojo (the first press after the transition can
    // be swallowed, so two right and one left settle on it either way), then decide.
    for pad in [Pad::RIGHT_CHANGE, Pad::RIGHT_CHANGE, Pad::LEFT_CHANGE] {
        screen.pad(pad, true);
        screen.render(&mut pixels, 960, 540, now);
        now += 33.334;
        screen.pad(pad, false);
        run(&mut screen, &mut pixels, &mut now, 15, 33.334);
    }
    screen.pad(Pad::DECIDE, true);
    screen.render(&mut pixels, 960, 540, now);
    now += 33.334;
    screen.pad(Pad::DECIDE, false);
    // The dan_doors transition closes the doors, activates dan_select and opens them again.
    let mut opened = false;
    for _ in 0..120 {
        screen.render(&mut pixels, 960, 540, now);
        now += 100.0;
        if screen.stage_name().as_deref() == Some("dan_select") {
            opened = true;
            break;
        }
    }
    let notices = screen.notices();
    assert!(notices.is_empty(), "the chain raised notices: {notices:#?}");
    assert!(
        pixels.iter().any(|&p| p != 0),
        "the dan select drew nothing"
    );
    assert!(
        opened,
        "the title did not open the Lua dan select (stage {:?})",
        screen.stage_name()
    );
}
