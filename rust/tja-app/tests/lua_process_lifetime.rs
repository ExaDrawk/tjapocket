//! The process-wide Lua runtime: the save is the same whichever screen opens first (C# keeps one
//! `SaveFile` for the process, OpenTaiko.cs:362).

use tja_app::lua_process::{self, LuaProcess};
use tja_lua::api::savefile::SaveFileSource;

#[test]
fn the_save_is_the_same_from_the_dan_and_from_the_select() {
    let root = std::env::temp_dir().join(format!("tja-lua-save-{}", std::process::id()));
    let skin = root.join("System").join("Skin");
    let global = root.join("Global");
    std::fs::create_dir_all(&skin).unwrap();
    std::fs::create_dir_all(&global).unwrap();
    let save = root.join("files").join("save").join("scores.dat");
    lua_process::set_save_path(Some(save.clone()));

    // The dan list and the result pass no save path.
    LuaProcess::reset_shared();
    let dan_save = {
        let _guard = lua_process::lock();
        let process = LuaProcess::acquire(&skin, &global, "ja", None);
        process.world.state::<SaveFileSource>().score_store()
    };
    LuaProcess::reset_shared();

    // The select passes the app's save path.
    let select_save = {
        let _guard = lua_process::lock();
        let process = LuaProcess::acquire(&skin, &global, "ja", Some(&save));
        process.world.state::<SaveFileSource>().score_store()
    };
    LuaProcess::reset_shared();
    lua_process::set_save_path(None);
    let _ = std::fs::remove_dir_all(&root);

    assert_eq!(
        dan_save,
        Some(save.clone()),
        "a screen that passes no save uses the host's"
    );
    assert_eq!(select_save, dan_save, "every screen reads the same save");
}
