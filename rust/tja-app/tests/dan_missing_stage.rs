//! A skin without `Modules/Stages/dan_select` must fail the staged dan list, not run an empty
//! screen: the host falls back to the hand-written list (`NativeLuaDanActivity.RESULT_FALLBACK`).

use std::fs;

use tja_app::lua_dan::{LuaDanExit, LuaDanScreen};
use tja_app::lua_process::{self, LuaProcess};

#[test]
fn a_skin_without_dan_select_fails_instead_of_running_a_blank_screen() {
    let root = std::env::temp_dir().join(format!("tja-dan-missing-stage-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let skin = root.join("System").join("Test Skin");
    let global = root.join("Global");
    fs::create_dir_all(&skin).unwrap();
    fs::create_dir_all(&global).unwrap();

    LuaProcess::reset_shared();
    let mut pixels = vec![0u32; 480 * 270];
    let (exit, error) = {
        // The screen owns the shared runtime for its whole life (the JNI path holds this lock).
        let _guard = lua_process::lock();
        let mut screen = LuaDanScreen::open_shared(&skin, &global, None, "ja", false)
            .expect("the staged dan list starts loading");
        let mut now = 0.0;
        let mut exit = None;
        for _ in 0..600 {
            now += 16.0;
            exit = screen.render(&mut pixels, 480, 270, now);
            if exit.is_some() {
                break;
            }
        }
        (exit, screen.error().unwrap_or_default().to_string())
    };
    LuaProcess::reset_shared();
    let _ = fs::remove_dir_all(&root);

    assert_eq!(
        exit,
        Some(LuaDanExit::Failed),
        "the empty screen must not keep running"
    );
    assert!(
        error.contains("dan_select"),
        "the reason names the missing stage: {error}"
    );
}
