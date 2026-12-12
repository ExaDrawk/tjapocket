//! Song list API (`RequestSongList`, song nodes, charts, dan handles) and `SONGMOUNT`, run from Lua
//! against a real `tja-library` scan of a small fixture song folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_library::SongIndex;
use tja_lua::api::savefile::SaveFileSource;
use tja_lua::api::songs::{SongLibrary, SongMountState};
use tja_lua::lifecycle::Stage;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, StageHandle, World};

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Fixture {
        let root =
            std::env::temp_dir().join(format!("tja-lua-songs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("songs")).unwrap();
        fs::create_dir_all(root.join("skin")).unwrap();
        // Pop: two songs; dan: the Dan course behind the genre box; tower: one Tower course.
        fixture_write(&root, "songs/Pop/box.def", "#TITLE:Pop\n#GENRE:Pop\n");
        fixture_write(&root, "songs/Pop/alpha.tja", ALPHA);
        fixture_write(&root, "songs/Pop/beta.tja", BETA);
        fixture_write(&root, "songs/dan/box.def", "#TITLE:Dan\n#GENRE:段位道場\n");
        fixture_write(&root, "songs/dan/dan1.tja", DAN);
        // A folder without box.def is not a box: its chart sits in the parent box (dan).
        fixture_write(&root, "songs/dan/plain/plain1.tja", PLAIN);
        fixture_write(&root, "songs/tower/tower1.tja", TOWER);
        Fixture { root }
    }

    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }

    fn songs(&self) -> PathBuf {
        self.root.join("songs")
    }

    fn write(&self, rel: &str, text: &str) {
        fixture_write(&self.root, rel, text);
    }

    /// A world with the fixture scan installed as the song library.
    fn world(&self) -> Rc<World> {
        let world = World::new(Env::new(self.skin()));
        let songs = self.songs();
        world
            .state::<SongLibrary>()
            .set_index(&songs, &SongIndex::scan(&songs));
        world
    }

    /// A stage `name` whose `onStart` runs `script` (its folder is the calling script's folder).
    fn stage(&self, world: &Rc<World>, name: &str, script: &str) -> StageHandle {
        let dir = self.skin().join("Modules/Stages").join(name);
        self.write(&format!("skin/Modules/Stages/{name}/Script.lua"), script);
        Stage::load(world, name, dir, false)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn fixture_write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

const ALPHA: &str = "TITLE:Alpha\nMAKER:Maker A\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n";
const BETA: &str = "TITLE:Beta\nCOURSE:Easy\nLEVEL:2\n#START\n1111,\n#END\nCOURSE:Oni\nLEVEL:8\n#START\n1111,\n#END\n";
const DAN: &str = "TITLE:Dan1\nCOURSE:Dan\nLEVEL:5\n#START\n1111,\n#END\n";
const TOWER: &str =
    "TITLE:Tower1\nCOURSE:Tower\nLEVEL:3\nLIFE:3\nTOWERTYPE:Big\n#START\n1111,\n#END\n";
const PLAIN: &str = "TITLE:Plain1\nCOURSE:Oni\nLEVEL:4\n#START\n1111,\n#END\n";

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

/// Runs `script` as a read-only (ROActivity) module: `Script.lua` in its folder, so the VM enters it
/// the way the host does.
fn ro_module(world: &Rc<World>, dir: &Path, script: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let ctx = Ctx::new(
        world.clone(),
        ScriptInfo::new(ScriptKind::ROActivity, "ro", dir, false),
    );
    let _vm = ScriptVm::new(ctx, &[], "", |_, _| Ok(()));
}

// ---- settings and genre / difficulty filters ----------------------------------------------------

#[test]
fn song_list_settings_defaults_match_csharp() {
    let fixture = Fixture::new("defaults");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "defaults",
        r#"
        local s = GenerateSongListSettings()
        debugLog(table.concat({
            tostring(s.AppendMainRandomBox), tostring(s.AppendSubRandomBoxes), tostring(s.SubBackBoxFrequency),
            tostring(s.HideEmptyFolders), tostring(s.FlattenOpenedFolders), tostring(s.MandatoryDifficultyMatchAll),
            tostring(s.ExcludeHiddenSongs), tostring(s.ExcludeLockedSongs), tostring(s.IgnoreUnlockables),
            tostring(s.ModuloPagination), tostring(s.ModuloMovement),
        }, ","))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["true,true,7,true,true,true,true,false,false,true,true".to_string()]
    );
}

#[test]
fn dan_course_is_difficulty_six_and_tower_is_five() {
    let fixture = Fixture::new("difficulty-map");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "difficulty-map",
        r#"
        local s = GenerateSongListSettings()
        local list = RequestSongList(s)
        local dan = list:SearchFirstSongByPredicate(function(n) return n.Title == "Dan1" end)
        local tower = list:SearchFirstSongByPredicate(function(n) return n.Title == "Tower1" end)
        local dc = dan:GetChart(6)
        debugLog(table.concat({
            tostring(dc ~= nil), tostring(dc.Level), tostring(dan:GetChart(5)),
            tostring(tower:GetChart(5) ~= nil), tostring(tower:GetChart(6)),
            tostring(dc.DanTick), tostring(dc.IsPlus), tostring(dc.IsMinus),
        }, ","))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["true,5,nil,true,nil,0,false,false".to_string()]
    );
}

#[test]
fn tower_chart_exposes_its_life_and_tower_type() {
    let fixture = Fixture::new("tower-fields");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "tower-fields",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local tower = list:SearchFirstSongByPredicate(function(n) return n.Title == "Tower1" end)
        local dan = list:SearchFirstSongByPredicate(function(n) return n.Title == "Dan1" end)
        local tc = tower:GetChart(5)
        local dc = dan:GetChart(6)
        debugLog(table.concat({ tostring(tc.Life), tostring(tc.TowerType), tostring(dc.Life), tostring(dc.TowerType), tostring(tc.TotalFloorCount), tostring(dc.TotalFloorCount) }, ","))
        "#,
    );
    run_on_start(&stage);
    // LIFE:3 and TOWERTYPE:Big on the tower; a dan chart names neither (Life 0, TowerType nil; CSongManager.cs:622, 624).
    // The tower's one measure gives TotalFloorCount 2 (one more than its largest bar-line number, CSongManager.cs:629-637);
    // the dan course is not a tower, so 0 (the value stays at 0 outside Tower difficulties)
    assert_eq!(logs(&world), vec!["3,Big,0,nil,2,0".to_string()]);
}

#[test]
fn genre_folder_exclusion_and_mandatory_difficulty_filter() {
    let fixture = Fixture::new("filters");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "filters",
        r#"
        local function titles(list)
            local out = {}
            local found = list:SearchSongsByPredicate(function(n) return n.IsSong end)
            for i = 0, found.Count - 1 do
                out[#out + 1] = found[i].Title
            end
            table.sort(out)
            return table.concat(out, "|")
        end
        -- no filter: all four charts
        debugLog(titles(RequestSongList(GenerateSongListSettings())))
        -- the dan genre folder excluded: Dan1 is gone
        local s = GenerateSongListSettings()
        s:SetExcludedGenreFolders({ "段位道場" })
        debugLog(titles(RequestSongList(s)))
        -- Easy (0) mandatory: only Beta has an Easy chart
        local e = GenerateSongListSettings()
        e:SetMandatoryDifficultyList({ 0 })
        debugLog(titles(RequestSongList(e)))
        -- OR matching: Easy or Dan (6) keeps Beta and Dan1
        local o = GenerateSongListSettings()
        o:SetMandatoryDifficultyList({ 0, 6 })
        o.MandatoryDifficultyMatchAll = false
        debugLog(titles(RequestSongList(o)))
        -- AND matching of Easy and Oni keeps Beta only
        local a = GenerateSongListSettings()
        a:SetMandatoryDifficultyList({ 0, 3 })
        debugLog(titles(RequestSongList(a)))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "Alpha|Beta|Dan1|Plain1|Tower1".to_string(),
            "Alpha|Beta|Tower1".to_string(),
            "Beta".to_string(),
            "Beta|Dan1".to_string(),
            "Beta".to_string(),
        ]
    );
}

#[test]
fn dan_and_tower_charts_stay_out_of_the_regular_list_but_the_dan_list_has_them() {
    // The dan/tower content: Songs/S1 Dan-i Dojo (box.def, dan charts), Songs/S2 Taiko Towers (box.def, tower
    // charts), Songs/tendan (a dan chart, no box.def) and a normal song. The regular OWM select excludes the
    // 段位道場/太鼓タワー genres and requires Easy..Edit (song_select_core/Script.lua:564-569, C# LuaSongList
    // settings), so only the normal song shows; the dan select (standard_dan.lua:294-297) lists the dan charts.
    let fixture = Fixture::new("dan_tower");
    fixture.write(
        "songs/S1 Dan-i Dojo/box.def",
        "#TITLE:Dan-i Dojo\n#GENRE:段位道場\n",
    );
    fixture.write(
        "songs/S1 Dan-i Dojo/ReiDan.tja",
        "TITLE:ReiDan\nCOURSE:Dan\nLEVEL:10\n#START\n1111,\n#END\n",
    );
    fixture.write(
        "songs/S2 Taiko Towers/box.def",
        "#TITLE:Taiko Towers\n#GENRE:太鼓タワー\n",
    );
    fixture.write(
        "songs/S2 Taiko Towers/tower.tja",
        "TITLE:TowerRun\nCOURSE:Tower\nLEVEL:3\n#START\n1111,\n#END\n",
    );
    fixture.write(
        "songs/tendan/tendan.tja",
        "TITLE:Tendan\nCOURSE:Dan\nLEVEL:10\n#START\n1111,\n#END\n",
    );
    fixture.write(
        "songs/Sample Score/sample.tja",
        "TITLE:Sample Score\nCOURSE:Oni\nLEVEL:8\n#START\n1111,\n#END\n",
    );
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "dan_tower",
        r#"
        local function titles(list)
            local out = {}
            local found = list:SearchSongsByPredicate(function(n) return n.IsSong end)
            for i = 0, found.Count - 1 do out[#out + 1] = found[i].Title end
            table.sort(out)
            return table.concat(out, "|")
        end
        -- the regular select (song_select_core/Script.lua:564-569)
        local s = GenerateSongListSettings()
        s:SetExcludedGenreFolders({ "段位道場", "太鼓タワー" })
        s:SetMandatoryDifficultyList({ 0, 1, 2, 3, 4 })
        s.MandatoryDifficultyMatchAll = false
        debugLog(titles(RequestSongList(s)))
        -- the dan select (standard_dan.lua:294-297)
        local d = GenerateSongListSettings()
        d:SetTreeSongPredicate(function(node) return node:GetChart(6) ~= nil end)
        d:SetTreeFolderPredicate(function(folder, depth) return depth == 0 and folder.Genre == "段位道場" end)
        d:SetExcludedGenreFolders({ "Favorite", "SearchD", "SearchT" })
        d:SetMandatoryDifficultyList({ 6 })
        debugLog(titles(RequestSongList(d)))
        "#,
    );
    run_on_start(&stage);
    // the fixture also has Pop/Alpha and Pop/Beta (normal songs), so the regular list keeps those and the sample
    assert_eq!(
        logs(&world),
        vec![
            "Alpha|Beta|Sample Score".to_string(),
            "Dan1|ReiDan|Tendan".to_string()
        ]
    );
}

#[test]
fn dan_tree_predicates_list_dan_songs_at_the_top() {
    let fixture = Fixture::new("tree");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "tree",
        r#"
        local s = GenerateSongListSettings()
        s:SetTreeSongPredicate(function(node) return node:GetChart(6) ~= nil end)
        s:SetTreeFolderPredicate(function(folder, depth) return depth == 0 and folder.Genre == "段位道場" end)
        s:SetExcludedGenreFolders({ "Favorite", "SearchD", "SearchT" })
        s:SetMandatoryDifficultyList({ 6 })
        local list = RequestSongList(s)
        local root = list:GetRoot()
        local tops = {}
        local kids = root.Children
        for i = 0, kids.Count - 1 do
            local child = kids[i]
            tops[#tops + 1] = (child.IsSong and "song:" or "box:") .. tostring(child.Title)
        end
        debugLog(table.concat(tops, "|"))
        local selected = list:GetSelectedSongNode()
        debugLog(selected.Title .. "," .. tostring(selected.IsSong) .. "," .. tostring(selected.IsRandom))
        "#,
    );
    run_on_start(&stage);
    // Only the dan chart is shown, placed on the top level; the random box follows it.
    assert_eq!(
        logs(&world),
        vec![
            "song:Dan1|box:Random Song (/)".to_string(),
            "Dan1,true,false".to_string()
        ]
    );
}

/// C# `LuaSongList.GetSelectedSongNode` returns the same `LuaSongNode` object each call
/// (LuaSongList.cs:326-328); the skin's throttled preview cancels itself when the node changed
/// (`navigation.lua:48,101,108`), so two calls for the unchanged selection must compare equal.
#[test]
fn the_selected_song_node_compares_equal_to_itself_across_calls() {
    let fixture = Fixture::new("node-identity");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "node-identity",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local a = list:GetSelectedSongNode()
        local b = list:GetSelectedSongNode()
        debugLog(tostring(a == b) .. "," .. tostring(a ~= b))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["true,false".to_string()]);
}

#[test]
fn charts_in_one_folder_share_a_unique_id_and_only_the_first_is_listed() {
    // C#: both charts read the same folder uniqueID.json (CTja.cs:1101), so they share one id, and
    // `LuaSongList.GatherTree` (LuaSongList.cs:115-137) lists the first in path order only.
    let fixture = Fixture::new("same-folder");
    fixture.write("songs/dan2/a.tja", &DAN.replace("TITLE:Dan1", "TITLE:DanA"));
    fixture.write("songs/dan2/b.tja", &DAN.replace("TITLE:Dan1", "TITLE:DanB"));
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "same-folder",
        r#"
        local s = GenerateSongListSettings()
        s:SetTreeSongPredicate(function(node) return node:GetChart(6) ~= nil end)
        local list = RequestSongList(s)
        local shown = {}
        local function walk(node)
            local kids = node.Children
            for i = 0, kids.Count - 1 do
                local child = kids[i]
                if child.IsSong then
                    shown[#shown + 1] = child.Title .. "@" .. child.UniqueId
                elseif not child.IsRandom and not child.IsReturn then
                    walk(child)
                end
            end
        end
        walk(list:GetRoot())
        debugLog(table.concat(shown, "|"))
        "#,
    );
    run_on_start(&stage);
    let dan = fixture.songs().join("dan").to_string_lossy().into_owned();
    let dan2 = fixture.songs().join("dan2").to_string_lossy().into_owned();
    // DanB is hidden: it shares DanA's id, and DanA comes first in path order.
    assert_eq!(logs(&world), vec![format!("Dan1@{dan}|DanA@{dan2}")]);
}

#[test]
fn unique_id_is_the_folders_unique_id_json_id() {
    // C#: CSongListNode.tGetUniqueId() is CSongUniqueID.data.id (CSongListNode.cs:115-117), the id
    // featured_boxes.json lists. A folder without uniqueID.json keeps the Pocket path fallback.
    let fixture = Fixture::new("unique-id");
    fixture.write(
        "songs/Pop/alpha/uniqueID.json",
        r#"{"id":"spRyuto","url":""}"#,
    );
    fixture.write("songs/Pop/alpha/alpha.tja", ALPHA);
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "unique-id",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local alpha = list:SearchFirstSongByPredicate(function(n) return n.Title == "Alpha" end)
        debugLog(alpha.UniqueId)
        debugLog(tostring(list:GetSongByUniqueId("spRyuto") ~= nil))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["spRyuto".to_string(), "true".to_string()]
    );
}

#[test]
fn dan_chart_has_no_songs_and_unset_global_exams() {
    let fixture = Fixture::new("dan-chart");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "dan-chart",
        r#"
        local s = GenerateSongListSettings()
        s:SetMandatoryDifficultyList({ 6 })
        local dan = RequestSongList(s):SearchFirstSongByPredicate(function(n) return n.Title == "Dan1" end)
        local chart = dan:GetChart(6)
        debugLog(tostring(chart.DanSongs.Length))
        debugLog(tostring(chart:GetSongExam(0, 1).IsSet) .. "|" .. tostring(chart:GetSongExam(-1, 1).IsSet))
        local exams = chart.DanExams
        local set = 0
        for i = 0, exams.Length - 1 do if exams[i].IsSet then set = set + 1 end end
        debugLog(exams.Length .. "|" .. set)
        "#,
    );
    run_on_start(&stage);
    // LuaDanBuildFunc.cs:585 exposes `output.List_DanSongs`, and CTja.cs:2504-2567
    // adds a DanSongs entry only on #NEXTSONG: this dan has no medley songs in
    // 0.7.0.7, so `chart.DanSongs.Length` is 0.
    assert_eq!(
        logs(&world),
        vec![
            "0".to_string(),
            "false|false".to_string(),
            "7|0".to_string()
        ]
    );
}

// ---- SONGMOUNT and Mount ------------------------------------------------------------------------

#[test]
fn mount_chooses_song_and_reports_through_songmount() {
    let fixture = Fixture::new("mount");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "mount",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local alpha = list:SearchFirstSongByPredicate(function(n) return n.Title == "Alpha" end)
        debugLog(tostring(alpha:Mount(3)))
        debugLog(tostring(SONGMOUNT:ChosenDifficulty()))
        debugLog(SONGMOUNT:ChosenSongNode().Title)
        debugLog(SONGMOUNT:ChosenUniqueId())
        "#,
    );
    run_on_start(&stage);
    // The unique id is the chart's folder (CTja.cs:1101 reads the folder's uniqueID.json), not the file.
    let folder = fixture.songs().join("Pop").to_string_lossy().into_owned();
    assert_eq!(
        logs(&world),
        vec![
            "true".to_string(),
            "3".to_string(),
            "Alpha".to_string(),
            folder
        ]
    );
    let mount = world.state::<SongMountState>();
    assert_eq!(mount.chosen_difficulty(0), 3);
    assert!(mount.chosen_song_path().unwrap().ends_with("alpha.tja"));
}

#[test]
fn mount_with_a_missing_difficulty_changes_nothing() {
    let fixture = Fixture::new("mount-missing");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "mount-missing",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local alpha = list:SearchFirstSongByPredicate(function(n) return n.Title == "Alpha" end)
        debugLog(tostring(alpha:Mount(3)))
        -- Alpha has no Easy chart (0): refused, the previous choice stays
        debugLog(tostring(alpha:Mount(0)))
        -- out of range
        debugLog(tostring(alpha:Mount(9)))
        -- a folder is never a song
        debugLog(tostring(list:GetRoot().Children[0]:Mount(0)))
        debugLog(tostring(SONGMOUNT:ChosenDifficulty()))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "true".to_string(),
            "false".to_string(),
            "false".to_string(),
            "false".to_string(),
            "3".to_string()
        ]
    );
}

#[test]
fn mount_in_read_only_module_is_blocked() {
    let fixture = Fixture::new("mount-ro");
    let world = fixture.world();
    ro_module(
        &world,
        &fixture.skin().join("Modules/ROActivities/ro"),
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local alpha = list:SearchFirstSongByPredicate(function(n) return n.Title == "Alpha" end)
        debugLog(tostring(alpha:Mount(3)))
        "#,
    );
    assert_eq!(logs(&world), vec!["false".to_string()]);
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|notice| notice.message)
        .collect();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].contains("read-only"), "{notices:?}");
    assert_eq!(world.state::<SongMountState>().chosen_difficulty(0), 0);
}

#[test]
fn set_backgrounds_resolves_folders_with_a_script() {
    let fixture = Fixture::new("backgrounds");
    fixture.write("skin/Modules/Stages/bg_up/Script.lua", "-- up");
    fixture.write("skin/Modules/Stages/bg_down/Script.lua", "-- down");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "backgrounds",
        r#"
        debugLog(tostring(SONGMOUNT:SetBackgrounds("../bg_up", "../bg_down")))
        debugLog(tostring(SONGMOUNT:SetBackgrounds("../bg_up", "../missing")))
        debugLog(tostring(SONGMOUNT:SetBackgrounds()))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["true".to_string(), "false".to_string(), "true".to_string()]
    );
    // The last call passed nil for both layers: both keep the usual pick.
    let (up, down) = world.state::<SongMountState>().background_dirs();
    assert_eq!((up, down), (None, None));
}

// ---- navigation and search ---------------------------------------------------------------------

#[test]
fn folders_open_and_close_with_flattened_pages() {
    let fixture = Fixture::new("navigation");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "navigation",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        s.AppendSubRandomBoxes = false
        s.SubBackBoxFrequency = 0
        local list = RequestSongList(s)
        -- closed folders are the page: one entry per folder
        local first = list:GetSelectedSongNode()
        debugLog(tostring(first.IsFolder) .. "|" .. tostring(list:GetSongNodeAtOffset(1) ~= nil))
        -- open it: the cursor goes to its first child (a song)
        debugLog(tostring(list:OpenFolder()) .. "|" .. tostring(list:GetSelectedSongNode().IsSong))
        -- closing returns to the folder
        debugLog(tostring(list:CloseFolder()) .. "|" .. tostring(list:GetSelectedSongNode().IsFolder))
        -- the root level has no parent folder to close
        debugLog(tostring(list:CloseFolder()))
        -- moving back from the first entry wraps to the last one (ModuloMovement)
        local last = list:GetSongNodeAtOffset(-1)
        list:Move(-1)
        debugLog(tostring(list:GetSelectedSongNode().Title == last.Title))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "true|true".to_string(),
            "true|true".to_string(),
            "true|true".to_string(),
            "false".to_string(),
            "true".to_string()
        ]
    );
}

/// `CSongManager.tSongSearchListCreate`: only a folder with box.def is a box. A folder without it (the
/// dan course folder "99. 例段" on the device) adds its charts to the parent box, under the chart's own
/// title, and shows no folder entry of its own.
#[test]
fn plain_folder_charts_belong_to_the_parent_box() {
    let fixture = Fixture::new("plain-folder");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "plain-folder",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        s.AppendSubRandomBoxes = false
        s.SubBackBoxFrequency = 0
        local list = RequestSongList(s)
        local root = list:GetRoot()
        local dan
        for i = 0, root.Children.Count - 1 do
            if root.Children[i].Title == "Dan" then dan = root.Children[i] end
        end
        debugLog(tostring(dan ~= nil) .. "|" .. tostring(dan and dan.IsFolder))
        local titles = {}
        for i = 0, dan.Children.Count - 1 do
            table.insert(titles, dan.Children[i].Title .. ":" .. tostring(dan.Children[i].IsFolder))
        end
        table.sort(titles)
        debugLog(table.concat(titles, ","))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "true|true".to_string(),
            "Dan1:false,Plain1:false".to_string()
        ]
    );
}

#[test]
fn random_node_in_folder_picks_a_song_and_search_counts_songs() {
    let fixture = Fixture::new("random");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "random",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local root = list:GetRoot()
        local pick = list:GetRandomNodeInFolder(root.Children[0], true)
        debugLog(tostring(pick ~= nil) .. "|" .. tostring(pick and pick.IsSong))
        local all = list:SearchSongsByPredicate(function(n) return n.IsSong end)
        local nodes = list:SearchNodesByPredicate(function(n) return n.IsFolder end)
        debugLog(all.Count .. "|" .. (nodes.Count > 0 and "folders" or "none"))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec!["true|true".to_string(), "5|folders".to_string()]
    );
}

#[test]
fn search_predicate_error_is_a_notice_and_an_empty_result() {
    let fixture = Fixture::new("predicate-error");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "predicate-error",
        r#"
        local list = RequestSongList(GenerateSongListSettings())
        local found = list:SearchSongsByPredicate(function(n) error("boom") end)
        debugLog(tostring(found.Count))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["0".to_string()]);
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|notice| notice.message)
        .collect();
    assert!(
        !notices.is_empty() && notices.iter().all(|n| n.contains("boom")),
        "{notices:?}"
    );
}

#[test]
fn empty_library_has_no_selection_without_the_random_box() {
    let fixture = Fixture::new("empty");
    let world = fixture.world();
    world.state::<SongLibrary>().clear();
    let stage = fixture.stage(
        &world,
        "empty",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        local list = RequestSongList(s)
        debugLog(tostring(list:GetSelectedSongNode()) .. "|" .. tostring(list:GetRoot().ChildrenCount))
        debugLog(tostring(list:GetSongNodeAtOffset(0)))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["nil|0".to_string(), "nil".to_string()]);
}

#[test]
fn dan_best_play_handle_reads_exam_slots_and_reports_a_missing_record() {
    let lua = mlua::Lua::new();
    let with_record =
        tja_lua::api::songs::dan_best_play_value(&lua, Some(vec![vec![90, 85], vec![], vec![7]]))
            .unwrap();
    let without = tja_lua::api::songs::dan_best_play_value(&lua, None).unwrap();
    lua.globals().set("record", with_record).unwrap();
    lua.globals().set("none", without).unwrap();
    let values: (bool, bool, i64, i64, i64, i64) = lua
        .load(
            "return record.HasRecord, none.HasRecord, record:GetExam(1)[1], record:GetExam(3)[0], \
             record:GetExam(2).Length, record:GetExam(9).Length",
        )
        .eval()
        .unwrap();
    assert_eq!(values, (true, false, 85, 7, 0, 0));
}

#[test]
fn song_speed_multiplier_is_one_at_the_default_speed() {
    // Shortcuts.speed() / standard_dan's speed notice read this path (CONFIG.SONGSPEED from config.rs).
    let fixture = Fixture::new("speed");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "speed",
        r#"
        debugLog(string.format("%.1f", CONFIG.SONGSPEED:ToActual(CONFIG.SongSpeed)))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["1.0".to_string()]);
}

/// `Children` and `Siblings` are the live `List<LuaSongNode>` of C#: sort.lua rebuilds a folder with
/// `Clear` / `Add` / `Insert`, and reads it back with `Count` and `[i]` (0-based).
#[test]
fn children_and_siblings_are_live_lists_that_a_skin_can_rebuild() {
    let fixture = Fixture::new("live-children");
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "live",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        s.AppendSubRandomBoxes = false
        s.SubBackBoxFrequency = 0
        local list = RequestSongList(s)
        local node = list:GetSelectedSongNode()
        local parent = node.Parent
        local kids = parent.Children
        debugLog(tostring(node.Siblings.Count == kids.Count))
        local first = kids[0]
        local all = {}
        for i = 0, kids.Count - 1 do all[#all + 1] = kids[i] end
        local n = #all
        kids:Clear()
        debugLog(tostring(parent.Children.Count == 0))
        for i = n, 1, -1 do kids:Add(all[i]) end
        debugLog(tostring(parent.Children.Count == n))
        debugLog(tostring(kids:IndexOf(first) == n - 1))
        debugLog(tostring(kids[n - 1].Title == first.Title))
        debugLog(tostring(kids:Remove(first)))
        debugLog(tostring(kids.Count == n - 1) .. "," .. tostring(kids:Contains(first)))
        debugLog(tostring(pcall(function() kids:Insert(kids.Count + 1, first) end)))
        debugLog(tostring(pcall(function() kids:RemoveAt(kids.Count) end)))
        debugLog(tostring(pcall(function() return kids[kids.Count] end)))
        kids:Insert(0, first)
        debugLog(tostring(kids[0].Title == first.Title) .. "," .. tostring(kids.Count == n))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "true",
            "true",
            "true",
            "true",
            "true",
            "true",
            "true,false",
            "false",
            "false",
            "false",
            "true,true"
        ]
    );
}

/// `.KEY` headers: before the first COURSE they are the song's (SongNode.GetCustomCommand), after it the
/// chart's (SongChart.GetCustomCommand).
#[test]
fn custom_commands_come_from_the_song_or_the_chart_scope() {
    let fixture = Fixture::new("custom-commands");
    fixture.write("songs/Vault/box.def", "#TITLE:Vault\n#GENRE:Vault\n");
    fixture.write(
        "songs/Vault/vault.tja",
        ".VAULT_NAME:Global\nTITLE:Vaulted\nCOURSE:Oni\n.VAULT_NAME:Oni name\nLEVEL:6\n#START\n1111,\n#END\n",
    );
    let world = fixture.world();
    let stage = fixture.stage(
        &world,
        "commands",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        s.AppendSubRandomBoxes = false
        s.SubBackBoxFrequency = 0
        local list = RequestSongList(s)
        local siblings = list:GetSelectedSongNode().Siblings
        local vault
        for i = 0, siblings.Count - 1 do
            if siblings[i].Title == "Vault" then vault = siblings[i] end
        end
        local song
        local kids = vault.Children
        for i = 0, kids.Count - 1 do
            if kids[i].Title == "Vaulted" then song = kids[i] end
        end
        local chart = song:GetChart(3)
        local n = 0
        for _ in pairs(chart:GetCustomCommands()) do n = n + 1 end
        debugLog(tostring(song:GetCustomCommand(".VAULT_NAME")) .. "|" .. tostring(chart:GetCustomCommand(".VAULT_NAME"))
            .. "|" .. tostring(chart:GetCustomCommand(".MISSING")) .. "|" .. tostring(n))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(logs(&world), vec!["Global|Oni name|nil|1".to_string()]);
}

/// A chart's best figures come from the save's song-select table (LuaBestScoreInfo: ranks and clear
/// statuses carry C#'s "+1"); the folder's box text, the song's demo start, the notes designer and the
/// preimage come from the scan.
#[test]
fn song_chart_and_folder_details_come_from_the_scan_and_the_save() {
    let fixture = Fixture::new("chart-details");
    fixture.write(
        "songs/Pop/box.def",
        "#TITLE:Pop\n#GENRE:Pop\n#BOXEXPLANATION1:first line\n#BOXEXPLANATION3:third line\n",
    );
    // the store key is the path the scan gives (its separators included), as the app keys a play by it
    let alpha = fixture.root.join("songs").join("Pop").join("alpha.tja");
    // Oni (course 3): stored rank 6, clear 1 (clear), score 900000, three plays
    fixture.write(
        "score.txt",
        &format!(
            "medals=0\nsong\t{}\ncourse\t3\t900000\t6\t1\t3\t0\n",
            alpha.to_string_lossy()
        ),
    );
    let world = fixture.world();
    world
        .state::<SaveFileSource>()
        .set_score_store(fixture.root.join("score.txt"));
    let stage = fixture.stage(
        &world,
        "details",
        r#"
        local s = GenerateSongListSettings()
        s.AppendMainRandomBox = false
        s.AppendSubRandomBoxes = false
        s.SubBackBoxFrequency = 0
        local list = RequestSongList(s)
        local siblings = list:GetSelectedSongNode().Siblings
        local pop
        for i = 0, siblings.Count - 1 do
            if siblings[i].Title == "Pop" then pop = siblings[i] end
        end
        debugLog(pop.BoxText)
        local kids = pop.Children
        local song
        for i = 0, kids.Count - 1 do
            if kids[i].Title == "Alpha" then song = kids[i] end
        end
        debugLog(tostring(song.DemoStart) .. "|" .. tostring(song:GetPreimage()))
        local chart = song:GetChart(3)
        local best = chart:GetPlayerBestScore(0)
        debugLog(tostring(best.HasBeenPlayed) .. "|" .. tostring(best.ScoreRank) .. "|" .. tostring(best.ClearStatus)
            .. "|" .. tostring(best.HighScore) .. "|" .. tostring(best.PlayCount) .. "|" .. tostring(best.TowerReachedFloor))
        debugLog(chart.NotesDesigner)
        -- a save index outside the player slots gives an empty record
        local none = chart:GetPlayerBestScore(9)
        debugLog(tostring(none.HasBeenPlayed) .. "|" .. tostring(none.PlayCount))
        "#,
    );
    run_on_start(&stage);
    assert_eq!(
        logs(&world),
        vec![
            "first line\nthird line".to_string(),
            "0|nil".to_string(),
            "true|7|2|900000|3|0".to_string(),
            "Maker A".to_string(),
            "false|0".to_string(),
        ]
    );
}
