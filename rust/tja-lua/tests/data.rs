//! Data I/O: JSONLOADER/INILOADER, STORAGE, DATABASE/SQL, LANG — including the skin's own
//! `Core/Config.lua` and `Core/Json.lua` run against the real dan_select layout file.

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::api::database::DataPaths;
use tja_lua::{Ctx, Env, ScriptInfo, ScriptKind, ScriptVm, World};

/// The PC install used as reference, from `TJAPOCKET_PC_REFERENCE_DIR`.
fn publish() -> Option<PathBuf> {
    let path = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR").map(PathBuf::from)?;
    path.is_dir().then_some(path)
}

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("tja-lua-data-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("skin/Modules/Stages")).unwrap();
        fs::create_dir_all(root.join("global/Modules/Lib")).unwrap();
        fs::create_dir_all(root.join("data")).unwrap();
        Tree { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }
    fn global(&self) -> PathBuf {
        self.root.join("global")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn write_bytes(&self, rel: &str, bytes: &[u8]) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    fn copy(&self, src: &Path, rel: &str) -> bool {
        let dst = self.root.join(rel);
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::copy(src, dst).is_ok()
    }
    fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.global());
        let world = World::new(env);
        world.state::<DataPaths>().set_root(self.root.join("data"));
        world
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|l| l.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

/// Runs `script` as a module of `kind` and returns its VM plus the notices it produced.
fn run(tree: &Tree, world: &Rc<World>, name: &str, kind: ScriptKind, script: &str) -> ScriptVm {
    let dir = tree
        .skin()
        .join("Modules")
        .join(match kind {
            ScriptKind::ROActivity => "ROActivities",
            ScriptKind::Activity => "Activities",
            _ => "Stages",
        })
        .join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    let info = ScriptInfo::new(kind, name, dir, false);
    let ctx = Ctx::new(world.clone(), info);
    ScriptVm::new(ctx, &[], "", |_, _| Ok(()))
}

fn stage(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> ScriptVm {
    run(tree, world, name, ScriptKind::Stage, script)
}

fn ro_activity(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> ScriptVm {
    run(tree, world, name, ScriptKind::ROActivity, script)
}

#[test]
fn json_numbers_arrays_and_missing_keys() {
    let tree = Tree::new("json");
    let world = tree.world();
    tree.write(
        "skin/Modules/Stages/s/data.json",
        r#"{"int": 42, "float": 1.5, "whole_float": 2.0, "text": "hi", "flag": true,
            "nothing": null, "arr": [10, 20]}"#,
    );
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local d = JSONLOADER:JsonParseFileAny("data.json")
        debugLog(math.type(JSONLOADER:JsonGet(d, "int")) .. "=" .. JSONLOADER:JsonGet(d, "int"))
        debugLog(math.type(JSONLOADER:JsonGet(d, "float")) .. "=" .. JSONLOADER:JsonGet(d, "float"))
        debugLog(math.type(JSONLOADER:JsonGet(d, "whole_float")) .. "=" .. JSONLOADER:JsonGet(d, "whole_float"))
        debugLog(JSONLOADER:JsonCount(d) .. "," .. d.Count)
        local arr = JSONLOADER:JsonGet(d, "arr")
        debugLog(JSONLOADER:JsonCount(arr) .. "," .. JSONLOADER:JsonGet(arr, 1) .. "," .. arr[2])
        debugLog(tostring(JSONLOADER:JsonGet(d, "missing")) .. "," .. JSONLOADER:JsonGet(d, "text"))
        debugLog(tostring(JSONLOADER:JsonGet(d, "flag")) .. "," .. tostring(JSONLOADER:JsonGet(d, "nothing")))
        local ok = pcall(function() return d["missing"] end)
        debugLog(tostring(ok))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec![
            "integer=42",
            "float=1.5",
            "float=2.0",
            "7,7",
            "2,10,20",
            "nil,hi",
            "true,nil",
            "false",
        ]
    );
}

#[test]
fn json_bom_comments_and_trailing_commas() {
    let tree = Tree::new("jsonbom");
    let world = tree.world();
    tree.write_bytes(
        "skin/Modules/Stages/s/commented.json",
        "\u{feff}{\n  // a comment\n  \"a\": [1, 2,],\n  /* block */ \"b\": \"x\",\n}".as_bytes(),
    );
    tree.write("skin/Modules/Stages/s/blank.json", "  \r\n");
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local d = JSONLOADER:JsonParseFileAny("commented.json")
        debugLog(d.a.Count .. "," .. d.a[2] .. "," .. d.b)
        debugLog(tostring(JSONLOADER:JsonParseFileAny("blank.json")))
        debugLog(tostring(JSONLOADER:JsonParseFileAny("gone.json")))
        local s = JSONLOADER:JsonParseStringAny('{"k": [3, 4]}')
        debugLog(tostring(s.k[2]))
        debugLog(tostring(JSONLOADER:JsonParseStringAny("not json")))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["2,2,x", "nil", "nil", "4", "nil"]);
}

#[test]
fn json_load_json_returns_a_json_node() {
    let tree = Tree::new("node");
    let world = tree.world();
    tree.write(
        "skin/Modules/Stages/s/data.json",
        r#"{"list": [{"text": "a", "special": 2.5}, {"text": "b"}], "name": "n"}"#,
    );
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local doc = JSONLOADER:LoadJson("data.json")
        local list = doc["list"]
        debugLog(list.Count .. "," .. JSONLOADER:ExtractText(list[0]["text"]) .. JSONLOADER:ExtractText(list[1]["text"]))
        debugLog(JSONLOADER:ExtractNumber(list[0]["special"]) .. "," .. JSONLOADER:ExtractNumber(list[1]["special"]))
        debugLog(JSONLOADER:ExtractText(doc["name"]) .. "," .. tostring(doc["nope"]) .. "," .. tostring(list[9]))
        local ok = pcall(function() return JSONLOADER:LoadJson("gone.json") end)
        debugLog(tostring(ok))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["2,ab", "2.5,0.0", "n,nil,nil", "false"]);
}

#[test]
fn ini_typed_getters_match_the_csharp_reader() {
    let tree = Tree::new("ini");
    let world = tree.world();
    tree.write(
        "skin/Modules/Stages/s/CharaConfig.txt",
        "a=1\r\nb=2.5\r\nc=true\r\nd=x=y\r\na=7\r\nnoequals\r\narr=1, 2,z\r\n",
    );
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local ini = INILOADER:LoadIni("CharaConfig.txt")
        debugLog(ini:GetInt("a", 0) .. "," .. ini:GetInt("missing", 5) .. "," .. ini:GetInt("c", 9))
        debugLog(ini:GetDouble("b", 0) .. "," .. ini:GetDouble("missing", 2.5))
        debugLog(ini:GetString("d", "") .. "," .. ini:GetString("missing", "fallback"))
        debugLog(tostring(ini:GetBool("a", true)) .. "," .. tostring(ini:GetBool("missing", true)))
        local s = ini:GetStringArray("arr")
        debugLog(s.Length .. "," .. s[0] .. "," .. s[1])
        local i = ini:GetIntArray("arr")
        debugLog(i.Length .. "," .. i[0] .. "," .. i[1] .. "," .. i[2])
        debugLog(tostring(ini:GetStringArray("missing").Length))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec![
            // "x=y" is read as "x": `text.Split('=')` takes the second part only (LuaIniLoader.cs:84-89)
            "7,5,0",
            "2.5,2.5",
            "x,fallback",
            "false,true",
            "3,1, 2",
            "3,1,2,0",
            "0",
        ]
    );
}

#[test]
fn storage_stays_inside_the_module_and_reads_utf8() {
    let tree = Tree::new("storage");
    let world = tree.world();
    tree.write("skin/Modules/Stages/s/Textures/a.txt", "not listed");
    tree.write_bytes("skin/Modules/Stages/s/bom.txt", "\u{feff}hello".as_bytes());
    let abs_probe = std::env::temp_dir().join("tja-storage-abs-probe.txt");
    let abs_probe_text = abs_probe.to_string_lossy().replace('\\', "/");
    let vm = stage(
        &tree,
        &world,
        "s",
        &format!(
            r#"
        debugLog(tostring(STORAGE:WriteText("sub/a.txt", "hello")))
        debugLog(STORAGE:ReadText("sub/a.txt"))
        debugLog(tostring(STORAGE:FileExists("sub/a.txt")) .. "," .. tostring(STORAGE:DirectoryExists("sub")))
        debugLog(tostring(STORAGE:WriteText("../escape.txt", "x")) .. "," .. tostring(STORAGE:WriteText("{abs_probe_text}", "x")))
        local full = STORAGE:GetFullPath("sub/a.txt")
        debugLog(tostring(full:find("sub", 1, true) ~= nil) .. "," .. tostring(STORAGE:GetFullPath("../x")))
        local files = STORAGE:GetFiles("sub", "*.txt")
        debugLog(files.Length .. "," .. files[0])
        debugLog(STORAGE:ReadText("bom.txt"))
        debugLog(STORAGE:ReadText("../s/sub/a.txt"))
        debugLog(tostring(STORAGE:ReadText("nope.txt")))
        "#
        ),
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec![
            "true",
            "hello",
            "true,true",
            "false,false",
            "true,nil",
            "1,sub/a.txt",
            "hello",
            "hello",
            "nil"
        ]
    );
    assert!(!tree.root.join("escape.txt").exists());
    assert!(!tree.skin().join("Modules/Stages/s/../escape.txt").exists());
    assert!(
        !abs_probe.exists(),
        "an absolute write target stays refused"
    );
}

#[test]
fn read_only_modules_cannot_write_storage_or_database() {
    let tree = Tree::new("ro");
    let world = tree.world();
    let vm = ro_activity(
        &tree,
        &world,
        "ro",
        r#"
        debugLog(tostring(STORAGE:WriteText("out.txt", "x")))
        debugLog(tostring(STORAGE:WriteLobbyCode("code.txt", "x")))
        local db = DATABASE:OpenLocalDatabase("store")
        db:Write("k", "v")
        debugLog(tostring(db:Read("k")))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["false", "false", "nil"]);
    assert!(!tree.skin().join("Modules/ROActivities/ro/out.txt").exists());
    let notices = world.drain_notices();
    for member in [
        "STORAGE.WriteText",
        "STORAGE.WriteLobbyCode",
        "DATABASE.Write",
    ] {
        assert!(
            notices
                .iter()
                .any(|n| n.message.contains(member) && n.message.contains("read-only")),
            "{member}: {notices:?}"
        );
    }
}

#[test]
fn database_round_trip_local_global_and_read_only() {
    let tree = Tree::new("db");
    let world = tree.world();
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local db = DATABASE:OpenLocalDatabase("Databases/favorites")
        debugLog(tostring(db:Read("k")))
        db:Write("k", "v")
        debugLog(db:Read("k"))
        db:Dispose()
        local again = DATABASE:OpenLocalDatabase("Databases/favorites")
        debugLog(again:Read("k"))
        local global = DATABASE:OpenGlobalDatabase("GameStatus")
        global:Write("new_user", "true")
        debugLog(global:Read("new_user"))
        local ro = db:AsReadOnly()
        debugLog(ro:Read("k"))
        ro:Write("k", "changed")
        debugLog(db:Read("k"))
        -- the C# path rule allows `..`: my_room/store.lua reaches the old myroom folder that way
        local legacy = DATABASE:OpenLocalDatabase("../legacy")
        legacy:Write("x", "1")
        debugLog(legacy:Read("x"))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["nil", "v", "v", "true", "v", "v", "1"]);
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.contains("DATABASE.Write")));
    assert!(tree
        .root
        .join("data/local/skin/Modules/Stages/s/Databases/favorites")
        .exists());
    assert!(tree
        .root
        .join("data/Global/ApplicationData/LMDB/GameStatus")
        .exists());
}

#[test]
fn sql_queries_return_one_based_rows_and_ro_refuses_writes() {
    let tree = Tree::new("sql");
    let world = tree.world();
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local db = SQL:OpenSQLDatabase("Databases/Items.db3")
        db:Query("CREATE TABLE itempool (Slot TEXT, Code TEXT, N INTEGER)")
        db:Query("INSERT INTO itempool VALUES ('regular', 'A', 1)")
        db:Query("INSERT INTO itempool VALUES ('regular', 'B', 2)")
        local rows = db:Query("SELECT Code, N FROM itempool ORDER BY N")
        debugLog(rows.Count .. "," .. rows[1]["Code"] .. "," .. rows[2]["N"] .. "," .. math.type(rows[2]["N"]))
        debugLog(tostring(pcall(function() return rows[3] end)))
        local broken = db:Query("SELECT * FROM missing_table")
        debugLog(tostring(broken.Count))
        local again = SQL:OpenSQLDatabase("../s/Databases/Items.db3")
        debugLog(tostring(again:Query("SELECT COUNT(*) AS n FROM itempool")[1]["n"]))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["2,A,2,integer", "false", "0", "2"]);
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.contains("missing_table")));

    // the ROActivity has its own module folder: give it the same database file (the C# path is
    // relative to each module's folder as well)
    let created = tree.skin().join("Modules/Stages/s/Databases/Items.db3");
    let ro_db = tree
        .skin()
        .join("Modules/ROActivities/ro/Databases/Items.db3");
    fs::create_dir_all(ro_db.parent().unwrap()).unwrap();
    fs::copy(&created, &ro_db).unwrap();
    let ro = ro_activity(
        &tree,
        &world,
        "ro",
        r#"
        local db = SQL:OpenSQLDatabase("Databases/Items.db3")
        debugLog(db:Query("SELECT Code FROM itempool ORDER BY N")[2]["Code"])
        debugLog(tostring(db:Query("INSERT INTO itempool VALUES ('regular', 'C', 3)").Count))
        "#,
    );
    assert!(!ro.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["B", "0"]);
    assert!(world
        .drain_notices()
        .iter()
        .any(|n| n.message.to_lowercase().contains("readonly") || n.message.contains("read-only")));
}

#[test]
fn core_config_loads_the_real_dan_select_layout() {
    let Some(publish) = publish() else { return };
    let tree = Tree::new("config");
    let world = tree.world();
    let dan = publish.join("System/Open-World Memories/Modules/Stages/dan_select");
    if !dan.join("Config/layout.json").is_file() {
        return;
    }
    assert!(tree.copy(
        &dan.join("Config/layout.json"),
        "skin/Modules/Stages/s/Config/layout.json"
    ));
    for lib in ["Config.lua", "Json.lua"] {
        let src = publish.join("Global/Modules/Lib/Core").join(lib);
        if !src.is_file() {
            return;
        }
        tree.copy(&src, &format!("global/Modules/Lib/Core/{lib}"));
    }
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local Config = require("Core.Config")
        local Layout = Config.load("Config/layout.json")
        debugLog(Layout.player.x .. "," .. Layout.menu.card_cx[1] .. "," .. Layout.menu.card_cx[2] .. "," .. math.type(Layout.player.x))
        debugLog(Layout.menu.card_w .. "," .. Layout.colors.ink_color[4] .. "," .. Layout.menu.card_shade)
        debugLog(Config.optional(Layout.menu, "card_w") .. "," .. tostring(Config.optional(Layout.menu, "none")))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec!["20,600,1320,integer", "600,255,0.78", "600,nil"]
    );
}

#[test]
fn core_json_round_trips() {
    let Some(publish) = publish() else { return };
    let tree = Tree::new("jsonlua");
    let world = tree.world();
    let src = publish.join("Global/Modules/Lib/Core/Json.lua");
    if !src.is_file() {
        return;
    }
    tree.copy(&src, "global/Modules/Lib/Core/Json.lua");
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local Json = require("Core.Json")
        local text = Json.encode({ a = 1, b = { 1, 2 } })
        debugLog(text)
        local value = Json.decode(text)
        debugLog(value.a .. "," .. value.b[2])
        debugLog(tostring(Json.decode("nope")))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec![r#"{"a":1,"b":[1,2]}"#, "1,2", "nil"]);
}

#[test]
fn lang_strings_exam_names_languages_and_localization_data() {
    let tree = Tree::new("lang");
    tree.write(
        "lang/en/lang.json",
        r#"{
            // comments and trailing commas are what CLang.GetCLang allows
            "Language": "English",
            "InvalidKey": "KEY NOT FOUND: {0}",
            "Entries": {
                "AI_SECTION": "Section {0}",
                "DAN_CONDITION_NAME_SOUL": "Gauge",
                "DAN_CONDITION_NAME_GOOD": "Perfect",
            },
        }"#,
    );
    tree.write(
        "lang/ja/lang.json",
        r#"{"Language": "Japanese", "Entries": {"AI_SECTION": "{0} ban", "DAN_CONDITION_NAME_SOUL": "Gauge"}}"#,
    );
    let world = tree.world();
    world
        .state::<DataPaths>()
        .set_lang_dir(tree.root.join("lang"));
    world.env_mut().lang = "ja".to_string();
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        debugLog(LANG:GetLanguageId())
        debugLog(LANG:GetString("AI_SECTION", 3))
        debugLog(LANG:GetExamName(1) .. "," .. LANG:GetExamName(0) .. "," .. LANG:GetExamName(77))
        debugLog(LANG:GetString("NOPE"))
        local langs = LANG:GetAvailableLanguages()
        local seen = {}
        local e = langs:GetEnumerator()
        while e:MoveNext() do seen[#seen + 1] = e.Current.Key .. "=" .. e.Current.Value end
        table.sort(seen)
        debugLog(langs.Count .. "," .. table.concat(seen, ","))
        local ids = LANG:GetLanguageIds()
        debugLog(ids.Length .. "," .. ids[0] .. "," .. ids[1])
        debugLog(tostring(LANG:ChangeLanguage("en")))
        debugLog(LANG:GetString("AI_SECTION", 2))
        debugLog(tostring(LANG:ChangeLanguage("xx")))
        local loc = LANG:FromString('{"en": "A", "default": "D"}')
        debugLog(loc:GetString(""))
        LANG:ChangeLanguage("ja")
        debugLog(loc:GetString("") .. "," .. LANG:GetLanguageId())
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec![
            "ja",
            "3 ban",
            // GetExamName(1) is missing from the ja file: the language's InvalidKey placeholder
            "KEY NOT FOUND: DAN_CONDITION_NAME_GOOD,Gauge,Gauge",
            "KEY NOT FOUND: NOPE",
            "2,en=English,ja=Japanese",
            "2,en,ja",
            "true",
            "Section 2",
            "false",
            "A",
            "D,ja",
        ]
    );
    assert_eq!(world.env().lang, "ja");
}

#[test]
fn lang_localization_data_from_dict_and_node() {
    let tree = Tree::new("loc");
    tree.write(
        "lang/en/lang.json",
        r#"{"Language": "English", "Entries": {"K": "V"}}"#,
    );
    let world = tree.world();
    world
        .state::<DataPaths>()
        .set_lang_dir(tree.root.join("lang"));
    tree.write(
        "skin/Modules/Stages/s/data.json",
        r#"{"strings": {"en": "E", "default": "D"}}"#,
    );
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local dict = JSONLOADER:JsonParseStringAny('{"en": "E", "default": "D"}')
        local from_dict = LANG:FromDict(dict)
        debugLog(from_dict:GetString("") .. "," .. from_dict:GetAllStrings().Length)
        local node = JSONLOADER:LoadJson("data.json")
        local from_node = LANG:AsLocalizationData(node)
        debugLog(from_node:GetString("") .. "," .. from_node:GetAllStrings().Length)
        from_node:SetString("en", "ZZ")
        debugLog(from_node:GetString(""))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["E,2", "E,2", "ZZ"]);
}

#[test]
fn lang_reads_the_real_language_files() {
    let Some(publish) = publish() else { return };
    let folder = publish.join("Lang");
    if !folder.join("en/lang.json").is_file() {
        return;
    }
    let tree = Tree::new("langreal");
    let world = tree.world();
    world.state::<DataPaths>().set_lang_dir(&folder);
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local ids = LANG:GetLanguageIds()
        debugLog(tostring(ids.Length >= 2) .. "," .. tostring(LANG:GetString("AI_SECTION", 1)))
        local name = LANG:GetString("SETTINGS_SYSTEM_LANGUAGE")
        debugLog(tostring(name ~= "" and name:find("KEY NOT FOUND") == nil))
        debugLog(LANG:GetExamName(0) .. "," .. LANG:GetExamName(4))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    let lines = logs(&world);
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert_eq!(lines[0], "true,Section 1");
    assert_eq!(lines[1], "true");
    assert!(lines[2].contains(','), "{lines:?}");
    assert!(!lines[2].contains("KEY NOT FOUND"), "{lines:?}");
}

#[test]
fn json_reads_real_my_room_and_pagoda_data() {
    let Some(publish) = publish() else { return };
    let tree = Tree::new("jsonreal");
    let world = tree.world();
    let my_room = publish.join("Global/Modules/Stages/my_room/data");
    let pools = publish.join("Global/Modules/Lib/Pagoda/pools.json");
    if !my_room.join("nameplate_types.json").is_file() || !pools.is_file() {
        return;
    }
    assert!(tree.copy(
        &my_room.join("nameplate_types.json"),
        "skin/Modules/Stages/s/data/nameplate_types.json"
    ));
    assert!(tree.copy(&pools, "skin/Modules/Stages/s/pools.json"));
    let vm = stage(
        &tree,
        &world,
        "s",
        r#"
        local doc = JSONLOADER:LoadJson("data/nameplate_types.json")
        local node = doc["10"]
        debugLog(doc.Count .. "," .. JSONLOADER:ExtractNumber(node["special"]))
        debugLog(tostring(JSONLOADER:ExtractNumber(doc["38"]["special"])) .. "," .. tostring(doc["11"]))
        local parsed = JSONLOADER:JsonParseFileAny("pools.json")
        local level = JSONLOADER:JsonGet(parsed, "1")
        local blue = JSONLOADER:JsonGet(level, "blue")
        local first = JSONLOADER:JsonGet(blue, 1)
        debugLog(JSONLOADER:JsonCount(level) .. "," .. JSONLOADER:JsonCount(blue) .. "," .. JSONLOADER:JsonGet(first, "diff"))
        "#,
    );
    assert!(!vm.is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["3,1.0", "1.0,nil", "5,3,0"]);
}

#[allow(dead_code)]
fn _unused(_: &Path) {}
