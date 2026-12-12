//! `OpenVirtualFolder` and `InsertVirtualFolder` (LuaSongList.cs:404-490), run from Lua against a real `tja-library`
//! scan: the folder's back boxes and random box, the cursor kept for `CloseFolder`, and the inserted box's place.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_library::SongIndex;
use tja_lua::api::songs::SongLibrary;
use tja_lua::lifecycle::Stage;
use tja_lua::{Env, StageHandle, World};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root = std::env::temp_dir().join(format!(
            "tja-lua-virtual-folders-{name}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("songs")).unwrap();
        fs::create_dir_all(root.join("skin")).unwrap();
        write(&root, "songs/Pop/box.def", "#TITLE:Pop\n#GENRE:Pop\n");
        write(&root, "songs/Pop/alpha.tja", ALPHA);
        write(&root, "songs/Pop/beta.tja", BETA);
        Fixture { root }
    }

    fn world(&self) -> Rc<World> {
        let world = World::new(Env::new(self.root.join("skin")));
        let songs = self.root.join("songs");
        world
            .state::<SongLibrary>()
            .set_index(&songs, &SongIndex::scan(&songs));
        world
    }

    fn stage(&self, world: &Rc<World>, name: &str, script: &str) -> StageHandle {
        let dir = self.root.join("skin/Modules/Stages").join(name);
        write(
            &self.root,
            &format!("skin/Modules/Stages/{name}/Script.lua"),
            script,
        );
        Stage::load(world, name, dir, false)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const ALPHA: &str = "TITLE:Alpha\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n";
const BETA: &str = "TITLE:Beta\nCOURSE:Oni\nLEVEL:8\n#START\n1111,\n#END\n";

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|line| line.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

fn run_on_start(stage: &StageHandle) {
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
}

/// The song nodes of the tree, in order, as a Lua prelude: `songs` holds them (1-based).
const COLLECT: &str = r#"
    local list = RequestSongList(GenerateSongListSettings())
    local songs = {}
    local function collect(node)
        if node.IsSong then songs[#songs + 1] = node end
        local kids = node.Children
        for i = 0, kids.Count - 1 do collect(kids[i]) end
    end
    collect(list:GetRoot())
"#;

#[test]
fn an_opened_virtual_folder_starts_on_its_back_box_and_close_returns_the_cursor() {
    let fixture = Fixture::new("open");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "open",
        &format!(
            r#"{COLLECT}
            local before = list:GetSelectedSongNode().Title
            local opened = list:OpenVirtualFolder(nil, {{ songs[1], songs[2] }}, "Favorites")
            debugLog(tostring(opened))
            local first = list:GetSelectedSongNode()
            debugLog(first.Title .. "|" .. tostring(first.IsRandom) .. "|" .. tostring(first.Parent.IsVirtual))
            debugLog(tostring(first.Parent.ChildrenCount))
            list:Move(1)
            debugLog(tostring(list:GetSelectedSongNode().Title == songs[1].Title))
            debugLog(tostring(list:CloseFolder()))
            debugLog(tostring(list:GetSelectedSongNode().Title == before))
            "#
        ),
    );
    run_on_start(&stage);
    for notice in world.drain_notices() {
        eprintln!("NOTICE {notice:?}");
    }
    // back box first (its title names the folder), then the two songs, then the random box at the end; the cursor
    // moves onto the first song, and closing puts it back where it was before the folder opened
    assert_eq!(
        logs(&world),
        vec![
            "true".to_string(),
            "Return (Favorites)|false|true".to_string(),
            "4".to_string(),
            "true".to_string(),
            "true".to_string(),
            "true".to_string(),
        ]
    );
}

#[test]
fn the_back_box_comes_every_sub_back_box_frequency_songs() {
    let fixture = Fixture::new("frequency");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "frequency",
        &format!(
            r#"{COLLECT}
            local settings = GenerateSongListSettings()
            settings.SubBackBoxFrequency = 1
            local every = RequestSongList(settings)
            local kept = {{}}
            local function gather(node)
                if node.IsSong then kept[#kept + 1] = node end
                local kids = node.Children
                for i = 0, kids.Count - 1 do gather(kids[i]) end
            end
            gather(every:GetRoot())
            local folder = every:InsertVirtualFolder(nil, 0, {{ kept[1], kept[2] }}, "Every", "Pop")
            debugLog(tostring(folder.IsVirtual) .. "|" .. tostring(folder.Genre) .. "|" .. tostring(folder.ChildrenCount))
            "#
        ),
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["true|Pop|6".to_string()]);
}

#[test]
fn an_inserted_virtual_box_takes_its_index_in_the_base_folder_and_a_table_of_no_songs_adds_nothing()
{
    let fixture = Fixture::new("insert");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "insert",
        &format!(
            r#"{COLLECT}
            local root = list:GetRoot()
            local top = root.ChildrenCount
            local box = list:InsertVirtualFolder(nil, 0, {{ songs[1] }}, "Featured", "Pop")
            debugLog(tostring(root.Children[0].Title) .. "|" .. tostring(root.ChildrenCount - top))
            debugLog(tostring(box.IsVirtual) .. "|" .. tostring(box.Parent ~= nil))
            debugLog(tostring(list:OpenVirtualFolder(nil, {{}}, "Nothing")))
            debugLog(tostring(list:InsertVirtualFolder(nil, 0, {{}}, "Nothing", nil)))
            "#
        ),
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "Featured|1".to_string(),
            "true|true".to_string(),
            "false".to_string(),
            "nil".to_string(),
        ]
    );
}
