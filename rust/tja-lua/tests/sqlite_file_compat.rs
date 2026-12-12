//! A SQLite file written by the previous bundled SQLite opens as-is: the rows and
//! `PRAGMA user_version` read back unchanged, and merely opening it runs no migration.
//!
//! The fixture under `tests/fixtures/sqlite-legacy/` was generated with rusqlite 0.37 /
//! libsqlite3-sys 0.35 (before RUSTSEC-2026-0459 was fixed) by `regenerate_fixture`, which is
//! ignored by default: `cargo test -p tja-lua --test sqlite_file_compat -- --ignored`.

use std::fs;
use std::path::PathBuf;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/sqlite-legacy/SongUnlockables.db3")
}

#[test]
#[ignore = "regenerates the checked-in legacy database fixture"]
fn regenerate_fixture() {
    let path = fixture_path();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let _ = fs::remove_file(&path);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "PRAGMA user_version = 7;
         CREATE TABLE songs (SongUnlockableId INTEGER PRIMARY KEY, SongUniqueId TEXT, HiddenIndex INTEGER,
             Rarity TEXT, UnlockCondition TEXT, UnlockType TEXT, UnlockValues TEXT, UnlockReferences TEXT,
             Comments TEXT, CustomUnlockText TEXT);
         INSERT INTO songs VALUES (1, 'alpha-key', 2, 'Rare', 'tp', 'me', '[1]', '[]', '', '{}');
         INSERT INTO songs VALUES (2, 'gamma-key', 0, 'Common', 'tp', 'me', '[0]', '[]', 'メモ', '{\"text\":\"解放\"}');
         CREATE TABLE blobs (id INTEGER PRIMARY KEY, payload BLOB);
         INSERT INTO blobs VALUES (1, X'00FF10');",
    )
    .unwrap();
}

#[test]
fn legacy_database_file_opens_without_migration() {
    let dir = std::env::temp_dir().join(format!("tja-lua-sqlite-compat-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db_path = dir.join("SongUnlockables.db3");
    fs::copy(fixture_path(), &db_path).unwrap();
    let before = fs::read(&db_path).unwrap();

    // A read-only open reads the old rows and version; the file is not rewritten, so no
    // migration runs just by opening it.
    {
        let db = rusqlite::Connection::open_with_flags(
            &db_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 7);
        let (comments, hidden): (String, i64) = db
            .query_row(
                "SELECT Comments, HiddenIndex FROM songs WHERE SongUnlockableId = 2",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((comments.as_str(), hidden), ("メモ", 0));
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM songs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(count, 2);
        let blob: Vec<u8> = db
            .query_row("SELECT payload FROM blobs WHERE id = 1", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(blob, vec![0x00, 0xFF, 0x10]);
    }
    assert_eq!(
        fs::read(&db_path).unwrap(),
        before,
        "opening the legacy file must not rewrite it"
    );

    // A normal read-write open keeps the old rows and accepts new ones in the same schema.
    {
        let db = rusqlite::Connection::open(&db_path).unwrap();
        db.execute(
            "INSERT INTO songs (SongUniqueId, HiddenIndex) VALUES ('delta-key', 1)",
            [],
        )
        .unwrap();
        let ids: Vec<String> = {
            let mut stmt = db
                .prepare("SELECT SongUniqueId FROM songs ORDER BY SongUnlockableId")
                .unwrap();
            stmt.query_map([], |row| row.get(0))
                .unwrap()
                .map(|row| row.unwrap())
                .collect()
        };
        assert_eq!(ids, vec!["alpha-key", "gamma-key", "delta-key"]);
        let version: i64 = db
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 7);
    }
    let _ = fs::remove_dir_all(&dir);
}
