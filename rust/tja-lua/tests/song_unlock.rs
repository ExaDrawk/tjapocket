//! Song unlock rows (Databases/SongUnlockables.db3, keyed by the folder's uniqueID.json): a listed song is
//! locked until its condition is fulfilled, and shows the row's hidden index while locked.

mod common;

use common::{logs, Tree};
use tja_lua::api::savefile::SaveFileSource;
use tja_lua::api::songs::SongLibrary;

#[test]
fn listed_songs_are_locked_until_their_condition_is_met() {
    let tree = Tree::new("song-unlock");
    tree.write("songs/Pop/box.def", "#TITLE:Pop\n#GENRE:Pop\n");
    tree.write(
        "songs/Pop/alpha/alpha.tja",
        "TITLE:Alpha\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n",
    );
    tree.write(
        "songs/Pop/alpha/uniqueID.json",
        r#"{"id":"alpha-key","url":""}"#,
    );
    tree.write(
        "songs/Pop/gamma/gamma.tja",
        "TITLE:Gamma\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n",
    );
    tree.write(
        "songs/Pop/gamma/uniqueID.json",
        r#"{"id":"gamma-key","url":""}"#,
    );

    // Alpha needs one play in all (no save: none yet, so locked); Gamma needs none (always fulfilled).
    std::fs::create_dir_all(tree.path("Databases")).unwrap();
    let db = rusqlite::Connection::open(tree.path("Databases/SongUnlockables.db3")).unwrap();
    db.execute_batch(
        "CREATE TABLE songs (SongUnlockableId INTEGER PRIMARY KEY, SongUniqueId TEXT, HiddenIndex INTEGER, Rarity TEXT,
             UnlockCondition TEXT, UnlockType TEXT, UnlockValues TEXT, UnlockReferences TEXT, Comments TEXT, CustomUnlockText TEXT);
         INSERT INTO songs VALUES (1, 'alpha-key', 2, 'Rare', 'tp', 'me', '[1]', '[]', '', '{}');
         INSERT INTO songs VALUES (2, 'gamma-key', 0, 'Common', 'tp', 'me', '[0]', '[]', '', '{}');",
    )
    .unwrap();
    drop(db);

    let world = tree.world();
    let songs = tree.path("songs");
    world
        .state::<SongLibrary>()
        .set_index(&songs, &tja_library::SongIndex::scan(&songs));
    world
        .state::<SaveFileSource>()
        .set_score_store(tree.path("score.txt"));
    let stage = tree.stage(
        &world,
        "unlock-songs",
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
        local alpha, gamma
        local kids = pop.Children
        for i = 0, kids.Count - 1 do
            if kids[i].Title == "Alpha" then alpha = kids[i] end
            if kids[i].Title == "Gamma" then gamma = kids[i] end
        end
        debugLog(tostring(alpha.IsLocked) .. "|" .. tostring(alpha.HiddenIndex) .. "|" .. alpha.UnlockCondition:GetConditionType()
            .. "|" .. tostring(alpha.UnlockCondition:IsUnlockable(0)) .. "|" .. tostring(alpha.UnlockCondition.HasCondition))
        debugLog(tostring(gamma.IsLocked) .. "|" .. tostring(gamma.HiddenIndex) .. "|" .. tostring(gamma.UnlockCondition:IsUnlockable(0)))
        "#,
    );
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    assert_eq!(
        logs(&world),
        vec![
            "true|2|tp|false|true".to_string(),
            "false|0|true".to_string()
        ]
    );
    // the sweep saved the fulfilled song beside the score file (unlocked_songs.txt), not the locked one
    let saved = std::fs::read_to_string(tree.path("unlocked_songs.txt")).unwrap();
    assert_eq!(saved.lines().collect::<Vec<_>>(), vec!["gamma-key"]);
}

/// `IgnoreSongUnlockables` (CConfigIni.cs:834) turns every song lock off: `tIsSongLocked` answers false
/// before it looks at the save or the database (DBSongUnlockables.cs:142), so even a listed song shows as
/// unlocked with no hidden index.
#[test]
fn ignoring_song_unlockables_unlocks_every_song() {
    let tree = Tree::new("song-unlock-ignored");
    tree.write("songs/Pop/box.def", "#TITLE:Pop\n#GENRE:Pop\n");
    tree.write(
        "songs/Pop/alpha/alpha.tja",
        "TITLE:Alpha\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n",
    );
    tree.write(
        "songs/Pop/alpha/uniqueID.json",
        r#"{"id":"alpha-key","url":""}"#,
    );
    std::fs::create_dir_all(tree.path("Databases")).unwrap();
    let db = rusqlite::Connection::open(tree.path("Databases/SongUnlockables.db3")).unwrap();
    db.execute_batch(
        "CREATE TABLE songs (SongUnlockableId INTEGER PRIMARY KEY, SongUniqueId TEXT, HiddenIndex INTEGER, Rarity TEXT,
             UnlockCondition TEXT, UnlockType TEXT, UnlockValues TEXT, UnlockReferences TEXT, Comments TEXT, CustomUnlockText TEXT);
         INSERT INTO songs VALUES (1, 'alpha-key', 3, 'Rare', 'tp', 'me', '[1]', '[]', '', '{}');",
    )
    .unwrap();
    drop(db);

    let world = tree.world();
    world
        .state::<tja_lua::api::config::ConfigStore>()
        .set_ignore_song_unlockables(true);
    let songs = tree.path("songs");
    world
        .state::<SongLibrary>()
        .set_index(&songs, &tja_library::SongIndex::scan(&songs));
    world
        .state::<SaveFileSource>()
        .set_score_store(tree.path("score.txt"));
    let stage = tree.stage(
        &world,
        "unlock-songs-ignored",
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
        local alpha = pop.Children[0]
        debugLog(tostring(alpha.IsLocked) .. "|" .. tostring(alpha.HiddenIndex))
        "#,
    );
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    assert_eq!(logs(&world), vec!["false|0".to_string()]);
}
