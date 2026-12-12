//! The select's stage switch (`Exit("stage", name)`, LuaStageWrapper.cs:154-171): the tower select
//! opens over the song select, draws, and its `Exit("title")` comes back to the select. The shared
//! mechanism lives in `lua_stage.rs` and is the dan list's too (`dan_stage_switch.rs`).
//!
//! The real-skin test needs `TJA_OWM_CONTENT` (the OpenTaiko content root) and skips without it, like
//! the other host tests of the OWM skin.

use std::fs;
use std::path::PathBuf;

use tja_app::lua_select::{LuaSelectExit, LuaSelectScreen};
use tja_lua::api::input::Pad;

const ACTIVITY: &str = r#"
local seen = 0
function activate()
    seen = 0
end
function update()
    seen = seen + 1
    if INPUT:Pressed("Decide") then return "cancel" end
end
function draw() end
"#;

const TOWER: &str = r#"
local entered = false
function activate()
    entered = true
    debugLog("tower activate")
end
function update()
    if INPUT:Pressed("Cancel") then return Exit("title") end
end
function draw() end
function deactivate()
    debugLog("tower deactivate")
end
"#;

struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root =
            std::env::temp_dir().join(format!("tja-select-tower-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Test Skin/Modules/Activities/song_select_core"))
            .unwrap();
        fs::create_dir_all(root.join("System/Test Skin/Modules/Stages/tower_select")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        Layout { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("System/Test Skin")
    }

    fn global(&self) -> PathBuf {
        self.root.join("Global")
    }

    fn activity(&self, script: &str) {
        fs::write(
            self.skin()
                .join("Modules/Activities/song_select_core/Script.lua"),
            script,
        )
        .unwrap();
    }

    fn stage(&self, name: &str, script: &str) {
        fs::write(
            self.skin()
                .join(format!("Modules/Stages/{name}/Script.lua")),
            script,
        )
        .unwrap();
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_select_opens_the_tower_stage_and_returns_to_it_on_title() {
    let layout = Layout::new("switch");
    layout.activity(ACTIVITY);
    layout.stage("tower_select", TOWER);
    let mut screen =
        LuaSelectScreen::open(&layout.skin(), &layout.global(), None, "ja", false).unwrap();
    // the test skin has no nameplate ROActivity; that notice is not the tower's
    let _ = screen.notices();
    let mut pixels = vec![0u32; 480 * 270];
    let mut now = 0.0;
    // the select runs first
    for _ in 0..5 {
        assert_eq!(screen.render(&mut pixels, 480, 270, now), None);
        now += 16.667;
    }
    assert_eq!(screen.stage_name(), None);
    // the host switch opens the tower stage under the default transition (0.5 s out + 0.5 s in)
    assert!(
        screen.switch_stage("tower_select", None),
        "the test skin has the tower stage"
    );
    for _ in 0..90 {
        assert_eq!(
            screen.render(&mut pixels, 480, 270, now),
            None,
            "the tower stage does not leave the select"
        );
        now += 16.667;
    }
    assert_eq!(screen.stage_name().as_deref(), Some("tower_select"));
    let logs = screen.logs();
    assert!(
        logs.iter().any(|line| line == "tower activate"),
        "the tower stage activated: {logs:?}"
    );
    let notices = screen.notices();
    assert!(
        notices.is_empty(),
        "the tower stage raised notices: {notices:#?}"
    );
    // the tower's cancel is `Exit("title")`: back to the select, not out of the screen
    screen.pad(Pad::CANCEL, true);
    assert_eq!(screen.render(&mut pixels, 480, 270, now), None);
    screen.pad(Pad::CANCEL, false);
    now += 16.667;
    for _ in 0..10 {
        assert_eq!(screen.render(&mut pixels, 480, 270, now), None);
        now += 16.667;
    }
    assert_eq!(screen.stage_name(), None, "the tower stage is gone");
    assert!(
        screen.logs().iter().any(|line| line == "tower deactivate"),
        "the tower stage deactivated"
    );
    // the select activity takes input again: its decide is a cancel
    screen.pad(Pad::DECIDE, true);
    assert_eq!(
        screen.render(&mut pixels, 480, 270, now),
        Some(LuaSelectExit::Cancel)
    );
}

#[test]
#[ignore = "tower_select needs the tja-lua 3D API (MODEL:GetBounds): rust/tja-lua is owned by the concurrent worker"]
fn the_real_owm_tower_stage_runs_without_notices_and_returns_to_the_select() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    for _ in 0..30 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
    }
    // the title's towers entry: `Exit("stage", "tower_select", "tower_gate")` (OWM `_title` Script.lua:78)
    assert!(
        screen.switch_stage("tower_select", Some("tower_gate")),
        "OWM has the tower stage"
    );
    for _ in 0..180 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
    }
    let notices = screen.notices();
    let logs = screen.logs();
    assert_eq!(
        screen.stage_name().as_deref(),
        Some("tower_select"),
        "notices: {notices:#?}\nlogs: {logs:#?}"
    );
    assert!(
        pixels.iter().any(|&p| p != 0),
        "the tower stage drew nothing"
    );
    assert!(
        notices.is_empty(),
        "the tower stage raised notices: {notices:#?}"
    );
    // cancel in the tower's mode menu is `Exit("title", nil, "tower_gate_back")`: back to the select
    screen.pad(Pad::CANCEL, true);
    screen.render(&mut pixels, 960, 540, now);
    now += 16.667;
    screen.pad(Pad::CANCEL, false);
    let mut left = false;
    for _ in 0..240 {
        screen.render(&mut pixels, 960, 540, now);
        now += 16.667;
        if screen.stage_name().is_none() {
            left = true;
            break;
        }
    }
    assert!(left, "the tower stage's title exit returns to the select");
    assert!(
        screen.notices().is_empty(),
        "returning raised notices: {:#?}",
        screen.notices()
    );
}
