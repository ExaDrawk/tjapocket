//! Host probe on the real Open-World Memories skin: after the modules are loaded, the stage runs a few
//! frames, and no ROActivity reports an error. Before the update gate, `cutscene/Script.lua:52` raised
//! `attempt to compare nil with number` on the first frame, because every ROActivity was updated
//! whether or not its owner had activated it (CStageCutScene.Draw is the only caller of cutscene's update).
//! Skipped when the skin folder is not present on this machine.

use std::path::PathBuf;
use std::rc::Rc;

use tja_lua::{Env, ModuleRegistry, World};

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}

fn skin_paths() -> Option<(PathBuf, PathBuf)> {
    let root = pc_reference_dir();
    let skin = root.join("System").join("Open-World Memories");
    let global = root.join("Global");
    (skin.is_dir() && global.is_dir()).then_some((skin, global))
}

#[test]
fn no_roactivity_errors_on_the_first_frames_of_the_real_skin() {
    let Some((skin, global)) = skin_paths() else {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    };
    let mut env = Env::new(skin);
    env.global_dir = Some(global);
    env.resolution = (1920, 1080);
    env.lang = "ja".to_string();
    let world: Rc<World> = World::new(env);
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();

    let stage = registry
        .stage("dan_select", false)
        .expect("dan_select is a stage of the skin");
    stage.borrow_mut().activate();
    registry.propagate_after_song_enum();
    for _ in 0..5 {
        stage.borrow_mut().draw_frame();
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    for notice in &notices {
        eprintln!("notice: {notice}");
    }
    let ro_errors: Vec<&String> = notices
        .iter()
        .filter(|n| n.contains("ROActivit") || n.contains("cutscene"))
        .collect();
    assert!(ro_errors.is_empty(), "ROActivity errors: {ro_errors:?}");
}
