//! The save and data folders every Lua screen runs with, set once before the skin's modules load:
//! the player's save (`SaveFileSource`) and the writable data folder plus `Lang` (`DataPaths`).

use std::path::Path;

use tja_lua::api::database::DataPaths;
use tja_lua::api::savefile::SaveFileSource;
use tja_lua::World;

/// Points the Lua data APIs at the app's save and data folders. `global` is the content root's
/// `Global`; `save_path` is the app's score store (`<files>/save/scores.dat`). The data root is the
/// save folder, so DATABASE stores (favorites) stay beside the save and survive a restart.
pub(crate) fn install(world: &World, global: &Path, save_path: Option<&Path>) {
    let paths = world.state::<DataPaths>();
    if let Some(root) = global.parent() {
        paths.set_lang_dir(root.join("Lang"));
    }
    if let Some(save) = save_path {
        world.state::<SaveFileSource>().set_score_store(save);
        if let Some(folder) = save.parent() {
            paths.set_root(folder);
        }
    }
}
