//! The equipped character's play count (`.character_playcount_<folder>`, CStageResult.cs:711-716) read from the score
//! totals by the Lua characters (Student.lua:195, `save:GetGlobalCounter`).

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use tja_lua::api::savefile::{character_folder_of_skin, SaveFileSource};
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};

struct Layout {
    root: PathBuf,
}

impl Layout {
    fn new(name: &str) -> Layout {
        let root = std::env::temp_dir().join(format!(
            "tja-lua-character-plays-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("System/Skin")).unwrap();
        fs::create_dir_all(root.join("Global")).unwrap();
        Layout { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("System/Skin")
    }
}

impl Drop for Layout {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Runs `script` as a stage module and returns its `debugLog` lines.
fn run(world: &Rc<World>, layout: &Layout, script: &str) -> Vec<String> {
    let dir = layout.skin().join("Modules/Test");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::Stage, "test", dir, false),
    );
    let vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
    assert!(
        !vm.is_crashed(),
        "script crashed: {:?}",
        world.drain_notices()
    );
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

#[test]
fn a_recorded_character_play_reads_back_through_the_save_counter() {
    // the totals sidecar of the score file: the default character ("0", SaveData's default) has three plays
    let layout = Layout::new("read-back");
    fs::write(
        layout.root.join("score_totals.txt"),
        "total_earned=0\nai_playcount=0\nai_wins=0\ncharacter_playcount.0=3\n",
    )
    .unwrap();
    let world = World::new(Env::new(layout.skin()));
    world
        .state::<SaveFileSource>()
        .set_score_store(layout.root.join("score.txt"));
    let logs = run(
        &world,
        &layout,
        r#"
        local save = GetSaveFile(0)
        debugLog(tostring(save:GetGlobalCounter(".character_playcount_0") == 3))
        debugLog(tostring(save:GetGlobalCounter(".character_playcount_Hard") == 0))
        "#,
    );
    assert_eq!(logs, vec!["true".to_string(), "true".to_string()]);
}

#[test]
fn a_skin_without_a_character_selection_counts_its_plays_as_the_default_character() {
    let layout = Layout::new("default-folder");
    assert_eq!(character_folder_of_skin(&layout.skin()), "0");
}
