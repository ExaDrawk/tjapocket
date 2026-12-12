//! `DANBUILDER` run from Lua against a real `tja-library` scan of a small fixture song folder: the dan is built from
//! the chart files, mounted as the chosen song, and a read-only module cannot mount it (LuaDanBuildFunc.cs:113-131).

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_library::SongIndex;
use tja_lua::api::songs::{SongLibrary, SongMountState};
use tja_lua::lifecycle::Stage;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, StageHandle, World};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root =
            std::env::temp_dir().join(format!("tja-lua-dan-builder-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("songs")).unwrap();
        fs::create_dir_all(root.join("skin")).unwrap();
        write(&root, "songs/Pop/box.def", "#TITLE:Pop\n#GENRE:Pop\n");
        write(&root, "songs/Pop/alpha.tja", ALPHA);
        write(&root, "songs/Pop/beta.tja", BETA);
        Fixture { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }

    fn songs(&self) -> PathBuf {
        self.root.join("songs")
    }

    fn world(&self) -> Rc<World> {
        let world = World::new(Env::new(self.skin()));
        let songs = self.songs();
        world
            .state::<SongLibrary>()
            .set_index(&songs, &SongIndex::scan(&songs));
        world
    }

    fn stage(&self, world: &Rc<World>, name: &str, script: &str) -> StageHandle {
        let dir = self.skin().join("Modules/Stages").join(name);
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

/// `debugLog` lines with the `<Lua Log>: ` prefix removed.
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

#[test]
fn a_dan_of_two_songs_is_built_and_mounted_as_the_chosen_song() {
    let fixture = Fixture::new("mount");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "mount",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local songs = {}
        local function collect(node)
            if node.IsSong then songs[#songs + 1] = node end
            local kids = node.Children
            for i = 0, kids.Count - 1 do collect(kids[i]) end
        end
        collect(list:GetRoot())
        local first, second = songs[1], songs[2]
        DANBUILDER:Clear()
        DANBUILDER:SetTitle("Test Dan")
        DANBUILDER:SetDanTick(3)
        DANBUILDER:SetDanTickColor(255, 0, 0)
        DANBUILDER:SetGlobalExam(1, "g", 90, 95, false)
        DANBUILDER:AddSong(first, 3)
        DANBUILDER:SetPerSongExam(0, 2, "jb", 50, 20, true)
        DANBUILDER:AddSong(second, 3)
        debugLog(tostring(DANBUILDER:SongCount()) .. "|" .. tostring(DANBUILDER:GetSongDiff(1)))
        debugLog(tostring(DANBUILDER:Mount()))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["2|3".to_string(), "true".to_string()]);

    let mounted = world.state::<SongMountState>();
    let song = mounted.chosen_dan_builder().expect("the dan is mounted");
    assert_eq!(song.title, "Test Dan");
    assert_eq!(
        mounted.chosen_difficulty(0),
        6,
        "the Dan difficulty (Difficulty.Dan)"
    );
    assert_eq!(
        mounted.chosen_unique_id(),
        "",
        "a built dan is not a list entry"
    );
    let course = &song.courses[0];
    assert!(course.course.is_dan());
    assert_eq!(course.dan_tick, 3);
    assert_eq!(course.dan_tick_color.rgb(), 0xFF_0000);
    assert_eq!(course.dan_songs.len(), 2);
    let first_part = &course.dan_songs[0];
    assert_eq!(
        first_part.exams.len(),
        2,
        "the global exam and the first song's exam"
    );
    assert!(!first_part.exams[0].individual && first_part.exams[0].slot == 1);
    assert!(
        first_part.exams[1].individual && first_part.exams[1].slot == 2,
        "the per-song exam is individual"
    );
}

#[test]
fn a_read_only_module_cannot_mount_a_dan() {
    let fixture = Fixture::new("read-only");
    let world = fixture.world();
    let dir = fixture.root.join("skin/ro");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("Script.lua"),
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        DANBUILDER:AddSong(list:GetSelectedSongNode(), 3)
        debugLog(tostring(DANBUILDER:Mount()))
        "#,
    )
    .unwrap();
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::ROActivity, "ro", &dir, false),
    );
    let _vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
    assert_eq!(logs(&world), vec!["false".to_string()]);
    assert!(world
        .state::<SongMountState>()
        .chosen_dan_builder()
        .is_none());
}

#[test]
fn a_mount_whose_charts_cannot_be_read_fails_and_mounts_nothing() {
    // C# mounts a dan with no readable part as an empty chart (the file check skips the song, cs:203-204); Pocket
    // returns false instead, so an empty chart never reaches the play
    let fixture = Fixture::new("unreadable");
    let world = fixture.world();
    // the scan saw both charts; they are gone before the script (which runs when its stage loads) reads them
    fs::remove_file(fixture.songs().join("Pop/alpha.tja")).unwrap();
    fs::remove_file(fixture.songs().join("Pop/beta.tja")).unwrap();
    let stage = fixture.stage(
        &world,
        "unreadable",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local songs = {}
        local function collect(node)
            if node.IsSong then songs[#songs + 1] = node end
            local kids = node.Children
            for i = 0, kids.Count - 1 do collect(kids[i]) end
        end
        collect(list:GetRoot())
        DANBUILDER:AddSong(songs[1], 3)
        DANBUILDER:AddSong(songs[2], 3)
        debugLog(tostring(DANBUILDER:Mount()))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["false".to_string()]);
    assert!(world
        .state::<SongMountState>()
        .chosen_dan_builder()
        .is_none());
}

#[test]
fn a_mount_without_songs_fails() {
    let fixture = Fixture::new("empty");
    let world = fixture.world();
    let stage = fixture.stage(&world, "empty", r#"debugLog(tostring(DANBUILDER:Mount()))"#);
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["false".to_string()]);
    assert!(world
        .state::<SongMountState>()
        .chosen_dan_builder()
        .is_none());
}
