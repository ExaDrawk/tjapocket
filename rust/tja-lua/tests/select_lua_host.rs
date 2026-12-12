//! Host check of the OWM select Lua: load the skin's modules, activate `song_select_core`, run frames and require
//! that it raises no notice (a missing API would be one). Set `TJA_OWM_CONTENT` to the content root to run it.
use std::path::PathBuf;

use mlua::MultiValue;
use tja_library::SongIndex;
use tja_lua::api::songs::SongLibrary;
use tja_lua::modules::ModuleStore;
use tja_lua::{Env, ModuleRegistry, World};
use tja_render::Frame;

#[test]
fn select_lua_probe() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut env = Env::new(root.join("System/Open-World Memories"));
    env.global_dir = Some(root.join("Global"));
    env.resolution = (1920, 1080);
    env.lang = "ja".into();
    let world = World::new(env);
    let songs = root.join("Songs");
    world
        .state::<SongLibrary>()
        .set_index(&songs, &SongIndex::scan(&songs));
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let activity = world
        .state::<ModuleStore>()
        .activity("song_select_core", false);
    let Some(activity) = activity else {
        eprintln!("song_select_core is not an activity of this skin");
        return;
    };
    let lua = activity.borrow().vm.lua.clone();
    let config = lua.create_table().expect("a config table");
    activity.borrow_mut().activate(config);
    let mut pixels = vec![0u32; 1920 * 1080];
    let mut now = 0.0;
    for _ in 0..30 {
        let mut frame = Frame::new(&mut pixels, 1920, 1080);
        world.set_time(now as i64, 1.0 / 60.0);
        world.scope_frame(&mut frame, || {
            activity.borrow_mut().update(MultiValue::new());
            activity.borrow_mut().draw(MultiValue::new());
        });
        now += 16.667;
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    assert!(
        notices.is_empty(),
        "the select Lua raised notices (missing API or error): {notices:#?}"
    );
}
