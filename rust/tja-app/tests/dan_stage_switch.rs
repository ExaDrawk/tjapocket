//! `Exit("stage", name)` from a stage jumps to that stage (LuaStageWrapper.cs:154-171,
//! `ForceSetNextRequestedStage`): the dan menu's pagoda card opens the pagoda stage instead of leaving the
//! dan list (deciding the pagoda card returned to the select screen).

use std::fs;
use std::path::PathBuf;

use tja_app::lua_dan::{LuaDanExit, LuaDanScreen};
use tja_lua::api::input::Pad;

struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root = std::env::temp_dir().join(format!(
            "tja-dan-stage-switch-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Test Skin/Modules/Stages/dan_select")).unwrap();
        fs::create_dir_all(root.join("System/Test Skin/Modules/Stages/pagoda")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        Layout { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("System/Test Skin")
    }

    fn global(&self) -> PathBuf {
        self.root.join("Global")
    }

    fn stage(&self, name: &str, script: &str) {
        fs::write(
            self.skin()
                .join(format!("Modules/Stages/{name}/Script.lua")),
            script,
        )
        .unwrap();
    }

    fn transition(&self, name: &str, script: &str) {
        let dir = self.skin().join(format!("Modules/Transitions/{name}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Script.lua"), script).unwrap();
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn the_stage_switch_plays_the_transitions_fade_out_then_fade_in_with_the_target_activated_between()
{
    let layout = Layout::new("transition");
    layout.stage(
        "dan_select",
        r#"
        local left = false
        function update()
            if not left and INPUT:Pressed("Decide") then
                left = true
                return Exit("stage", "pagoda", "test_trans")
            end
        end
        function draw() end
        "#,
    );
    layout.stage("pagoda", "function activate() debugLog(\"pagoda activate\") end\nfunction update() end\nfunction draw() end");
    // CStageTransition drives the transition module's callbacks (LuaTransitionWrapper.cs:49-56)
    layout.transition(
        "test_trans",
        r#"
        FADE_OUT_SECONDS = 0.2
        FADE_IN_SECONDS = 0.2
        function fadeOut(t) debugLog(string.format("out %.2f", t)) end
        function loading(p, e) debugLog("loading") end
        function fadeIn(t) debugLog(string.format("in %.2f", t)) end
        "#,
    );
    let mut screen =
        LuaDanScreen::open(&layout.skin(), &layout.global(), None, "ja", false).unwrap();
    let mut pixels = vec![0u32; 480 * 270];
    screen.pad(Pad::DECIDE, true);
    assert_eq!(screen.render(&mut pixels, 480, 270, 0.0), None);
    screen.pad(Pad::DECIDE, false);
    let mut now = 16.0;
    for _ in 0..120 {
        if screen.render(&mut pixels, 480, 270, now).is_some() {
            break;
        }
        now += 16.0;
    }
    let logs = screen.logs();
    let shut = logs
        .iter()
        .position(|line| line == "out 1.00")
        .expect("the cover shuts");
    let activate = logs
        .iter()
        .position(|line| line == "pagoda activate")
        .expect("the target activates");
    let first_in = logs
        .iter()
        .position(|line| line.starts_with("in "))
        .expect("fade in ran");
    assert!(
        shut < activate && activate < first_in,
        "fade out, load, fade in: {logs:?}"
    );
    assert!(
        logs.iter()
            .rposition(|line| line.starts_with("out "))
            .unwrap()
            < first_in
    );
    assert!(logs
        .iter()
        .rfind(|line| line.starts_with("in "))
        .is_some_and(|line| line == "in 1.00"));
    // a fast load never shows the loading screen (CStageTransition.cs:179-183): the shut cover is held instead
    assert!(
        !logs.iter().any(|line| line == "loading"),
        "a fast load holds fadeOut(1.0), not loading: {logs:?}"
    );
}

#[test]
fn a_stage_exit_to_the_pagoda_switches_the_stage_instead_of_leaving() {
    let layout = Layout::new("pagoda");
    // the dan menu: the first decide on the pagoda card asks for the pagoda stage (dan_select Script.lua:389-404)
    layout.stage(
        "dan_select",
        r#"
        local left = false
        function update()
            if not left and INPUT:Pressed("Decide") then
                left = true
                return Exit("stage", "pagoda", "dan_doors_back")
            end
        end
        function draw() end
        "#,
    );
    // the pagoda stage: a decide leaves the list (Exit("title") is a leave)
    layout.stage(
        "pagoda",
        r#"
        function update()
            if INPUT:Pressed("Decide") then return Exit("title") end
        end
        function draw() end
        "#,
    );
    let mut screen =
        LuaDanScreen::open(&layout.skin(), &layout.global(), None, "ja", false).unwrap();
    let mut pixels = vec![0u32; 480 * 270];
    // decide on the pagoda card: the screen keeps running, it does not leave the dan list
    screen.pad(Pad::DECIDE, true);
    assert_eq!(
        screen.render(&mut pixels, 480, 270, 0.0),
        None,
        "the pagoda card opens the pagoda stage, it does not leave"
    );
    screen.pad(Pad::DECIDE, false);
    // the stage switch runs under the transition (fade out, load, fade in: 0.5 s + 0.5 s by default)
    let mut now = 16.0;
    let mut exit = None;
    for _ in 0..180 {
        exit = screen.render(&mut pixels, 480, 270, now);
        if exit.is_some() {
            break;
        }
        now += 16.0;
    }
    assert_eq!(
        exit, None,
        "the transition finishes without leaving the dan list"
    );
    // the pagoda stage is the one running now: its decide is a leave
    screen.pad(Pad::DECIDE, true);
    now += 16.0;
    assert_eq!(
        screen.render(&mut pixels, 480, 270, now),
        Some(LuaDanExit::Leave)
    );
}
