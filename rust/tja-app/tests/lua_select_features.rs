//! Host tests of the OWM song select's favorites, featured boxes and the return from a play
//! (`song_select_core/favorites.lua`, `featured.lua`, `navigation.lua:645-660`). Needs `TJA_OWM_CONTENT`
//! (the OpenTaiko content root holding `System/Open-World Memories`, `Global` and `Songs`).
//!
//! The C# source is the reference:
//! - `favorites.lua` stores `fav_<saveId>` = `uid|uid` in `DATABASE:OpenLocalDatabase("Databases/favorites")`,
//!   toggled by the `favorite` shortcut (LeftControl) and opened as a virtual folder by `favorites_folder` (F2).
//! - `featured.lua` inserts the boxes of `Config/featured_boxes.json` before the first folder
//!   (`Script.lua:571`), so the first `InsertVirtualFolder` is at index 0.
//! - a play keeps the song-select stage: `OpenTaiko.latestSongSelect` (`OpenTaiko.cs:45`) is set when a song
//!   is chosen (`OpenTaiko.cs:1081`) and the same stage is changed back to after the play/result
//!   (`OpenTaiko.cs:1210-1211`), so the Lua activity's `G` (the list cursor among it) survives.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mlua::MultiValue;

use tja_app::lua_dan::{LOGICAL_HEIGHT, LOGICAL_WIDTH};
use tja_app::lua_select::{LuaSelectPaths, LuaSelectScreen};
use tja_lua::api::input::{keyboard_key, reset_keyboard, InputFrame, InputState, Pad};
use tja_lua::api::theme::ThemeState;
use tja_lua::api::trace;
use tja_render::Frame;

/// The OWM select tests share process-global state (the keyboard, `TMP`, the trace switch): one at a time.
static OWM_SELECT: Mutex<()> = Mutex::new(());

fn run(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, ms: f64) {
    let until = *now + ms;
    while *now < until {
        screen.render(pixels, 960, 540, *now);
        *now += 16.667;
    }
}

fn press(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
    screen.pad(pad, false);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
}

/// A keyboard tap through the shared keyboard (`INPUT:KeyboardPressed` / `KeyboardReleased`). LeftControl is a
/// modifier shortcut, so the down and up frames stay under the 500 ms tap window (`shortcuts.lua:100-120`).
fn key_tap(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, key: &str) {
    keyboard_key(key, true);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
    keyboard_key(key, false);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
}

/// One frame driven straight on the activity, after it answered `Play` (the host's `render` stops stepping
/// then). It is the same frame the host makes: pads and the shared keyboard into `InputState`, the clock into
/// the world, then `update()` / `draw()` inside a logical frame.
fn drive(screen: &LuaSelectScreen, pixels: &mut [u32], now: &mut f64, ms: f64) {
    let until = *now + ms;
    while *now < until {
        screen
            .world()
            .state::<InputState>()
            .begin_frame(InputFrame::default());
        screen.world().set_time(*now as i64, 1.0 / 60.0);
        *now += 16.667;
        let mut frame = Frame::new(&mut *pixels, LOGICAL_WIDTH, LOGICAL_HEIGHT);
        screen.world().scope_frame(&mut frame, || {
            let mut activity = screen.activity().borrow_mut();
            let _ = activity.update(MultiValue::new());
            let _ = activity.draw(MultiValue::new());
        });
    }
}

fn key_tap_after_play(screen: &LuaSelectScreen, pixels: &mut [u32], now: &mut f64, key: &str) {
    keyboard_key(key, true);
    drive(screen, pixels, now, 16.667);
    keyboard_key(key, false);
    drive(screen, pixels, now, 16.667);
}

/// Walks the real song list to the first song of the first folder (the sequence of
/// `lua_select_host.rs::the_lua_select_reaches_a_play_with_the_player_one_pads`).
fn walk_to_first_song(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64) {
    run(screen, pixels, now, 1000.0);
    press(screen, pixels, now, Pad::RRED); // open the first folder
    run(screen, pixels, now, 600.0);
    press(screen, pixels, now, Pad::RBLUE); // off the "Return" entry, onto the first song
    run(screen, pixels, now, 300.0);
}

/// Chooses the current song, moves off the difficulty "back" bar and chooses a real difficulty; the activity
/// answers `Play`.
fn play_current_song(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64) {
    press(screen, pixels, now, Pad::RRED); // song -> difficulty select
    run(screen, pixels, now, 900.0);
    for _ in 0..3 {
        press(screen, pixels, now, Pad::RBLUE);
        run(screen, pixels, now, 150.0);
    }
    press(screen, pixels, now, Pad::RRED);
    run(screen, pixels, now, 600.0);
}

/// The OWM content root, or a skip (the same guard as the other OWM host tests).
fn content_root() -> Option<PathBuf> {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return None;
    };
    Some(PathBuf::from(root))
}

fn open(skin_root: &Path, songs_root: Option<&Path>) -> LuaSelectScreen {
    LuaSelectScreen::open(
        &skin_root.join("System/Open-World Memories"),
        &skin_root.join("Global"),
        songs_root,
        "ja",
        false,
    )
    .expect("the select opens")
}

/// Copies the one shipped chart into `songs/<folder>` with `uniqueID.json` id `uid`, so a featured box that
/// lists `uid` has a song to show.
fn songs_with_unique_id(dir: &Path, source: &Path, uid: &str) -> PathBuf {
    let folder = dir.join("Featured Test");
    std::fs::create_dir_all(&folder).expect("the song folder");
    std::fs::copy(source, folder.join("Featured.tja")).expect("the chart copy");
    std::fs::write(
        folder.join("uniqueID.json"),
        format!(r#"{{"id":"{uid}","url":""}}"#),
    )
    .expect("the unique id");
    dir.to_path_buf()
}

#[test]
fn favorites_persist_featured_boxes_come_first_and_the_cursor_survives_a_play() {
    let _guard = OWM_SELECT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(root) = content_root() else { return };
    let songs = root.join("Songs");
    let chart = songs.join("05 OpenTaiko Chapter V/180 - Katharsis Remix/Katharsis.tja");
    assert!(
        chart.is_file(),
        "the shipped chart is missing: {}",
        chart.display()
    );

    // DATABASE stores resolve against `DataPaths::root`, which the app leaves unset: the process temp
    // folder is the host default. Redirect it so this test owns the favorites database and can reopen it.
    let data = std::env::temp_dir().join(format!("tja-select-features-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).expect("the test data folder");
    std::env::set_var("TMP", &data);
    std::env::set_var("TEMP", &data);
    reset_keyboard();

    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;

    // ---- featured boxes: the boxes of featured_boxes.json are inserted first --------------------------
    let featured_songs = data.join("songs");
    songs_with_unique_id(&featured_songs, &chart, "spRyuto");
    std::env::set_var("TJA_API_TRACE", "1");
    trace::take();
    let screen = open(&root, Some(featured_songs.as_path()));
    let featured_trace = trace::take();
    std::env::remove_var("TJA_API_TRACE");
    let insert = featured_trace
        .iter()
        .find(|line| line.contains(":InsertVirtualFolder("))
        .unwrap_or_else(|| {
            panic!(
                "featured.lua inserted no box; traced {} calls",
                featured_trace.len()
            )
        });
    assert!(
        insert.contains(", 0, "),
        "the first featured box is not at index 0: {insert}"
    );
    assert!(
        insert.contains("\"Recommended\""),
        "the box genre from featured_boxes.json is missing: {insert}"
    );
    assert!(
        insert.contains("{n=1}"),
        "the box should hold the one matching song: {insert}"
    );
    drop(screen);

    // ---- favorites: LeftControl registers, F2 shows the folder ---------------------------------------
    std::env::set_var("TJA_API_TRACE", "1");
    trace::take();
    let mut screen = open(&root, Some(songs.as_path()));
    screen.set_ignore_song_unlockables(true);
    // the defaults alone bind the shortcuts (no ThemeSettings edit): Ctrl favorites, F2 the folder,
    // and the shortcut-list key stays empty so no helper line is drawn
    let theme = screen.world().state::<ThemeState>();
    assert_eq!(theme.get("songselect_key_favorite"), "LeftControl");
    assert_eq!(theme.get("songselect_key_favorites_folder"), "F2");
    assert_eq!(
        theme.get("songselect_key_help"),
        "",
        "the shortcut helper line would be drawn"
    );
    drop(theme);
    walk_to_first_song(&mut screen, &mut pixels, &mut now);
    key_tap(&mut screen, &mut pixels, &mut now, "LeftControl");
    run(&mut screen, &mut pixels, &mut now, 100.0);
    trace::take();
    key_tap(&mut screen, &mut pixels, &mut now, "F2");
    run(&mut screen, &mut pixels, &mut now, 100.0);
    let favorites_trace = trace::take();
    std::env::remove_var("TJA_API_TRACE");
    assert!(
        favorites_trace
            .iter()
            .any(|line| line.contains(":OpenVirtualFolder(") && line.contains("\"Favorites\"")),
        "F2 did not open the Favorites folder; traced {} calls",
        favorites_trace.len()
    );
    drop(screen);

    // ---- a play keeps the cursor (C# reuses latestSongSelect), and the favorite came from the database --
    // A new screen (new Lua VM) reads `fav_<saveId>` from the database file the first screen wrote. After the
    // play the same activity is deactivated and activated again, as C# does with latestSongSelect. If the
    // cursor is still on the favorited song, LeftControl removes it and F2 then finds nothing; a reset cursor
    // would leave it favorited and F2 would open the folder.
    let mut screen = open(&root, Some(songs.as_path()));
    screen.set_ignore_song_unlockables(true);
    walk_to_first_song(&mut screen, &mut pixels, &mut now);
    play_current_song(&mut screen, &mut pixels, &mut now);
    assert!(screen.play_request().is_some(), "the song did not mount");
    screen.activity().borrow_mut().deactivate(());
    screen.activity().borrow_mut().activate_yieldable((
        Some(true),
        Option::<i64>::None,
        Some(false),
        Some(false),
        mlua::Value::Nil,
    ));
    let mut logical = vec![0u32; LOGICAL_WIDTH * LOGICAL_HEIGHT];
    drive(&screen, &mut logical, &mut now, 900.0);
    key_tap_after_play(&screen, &mut logical, &mut now, "LeftControl");
    drive(&screen, &mut logical, &mut now, 100.0);
    trace::take();
    key_tap_after_play(&screen, &mut logical, &mut now, "F2");
    drive(&screen, &mut logical, &mut now, 100.0);
    let after_return = trace::take();
    assert!(
        !after_return.iter().any(|line| line.contains(":OpenVirtualFolder(") && line.contains("\"Favorites\"")),
        "the cursor was not on the favorited song after the play, or the favorite did not persist across the reopen"
    );
    drop(screen);

    reset_keyboard();
    let _ = std::fs::remove_dir_all(&data);
}

/// Opens the OWM select with the app's save file, as [NativeLuaSelectActivity] does on the device.
fn open_with_save(skin_root: &Path, songs_root: Option<&Path>, save: &Path) -> LuaSelectScreen {
    LuaSelectScreen::open_with_paths(
        LuaSelectPaths {
            skin: &skin_root.join("System/Open-World Memories"),
            global: &skin_root.join("Global"),
            songs_root,
            save_path: Some(save),
        },
        "ja",
        false,
        Default::default(),
    )
    .expect("the select opens")
}

/// The favorites database lives beside the app's save, not in the process temp folder, and a new
/// screen (a restart) reads the favorite back from it.
#[test]
fn favorites_live_beside_the_save_and_survive_a_reopen() {
    let _guard = OWM_SELECT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(root) = content_root() else { return };
    let songs = root.join("Songs");
    let data = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("tja-select-save-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(data.join("save")).expect("the save folder");
    let save = data.join("save/scores.dat");
    reset_keyboard();
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;

    let mut screen = open_with_save(&root, Some(songs.as_path()), &save);
    screen.set_ignore_song_unlockables(true);
    walk_to_first_song(&mut screen, &mut pixels, &mut now);
    key_tap(&mut screen, &mut pixels, &mut now, "LeftControl");
    run(&mut screen, &mut pixels, &mut now, 100.0);
    drop(screen);
    let local = data.join("save/local");
    let stores: Vec<_> = walk_files(&local);
    assert!(
        !stores.is_empty(),
        "the favorites database is not under the save folder: {}",
        local.display()
    );

    // a new screen reads the favorite back: F2 opens the Favorites folder without walking the list
    std::env::set_var("TJA_API_TRACE", "1");
    trace::take();
    let mut screen = open_with_save(&root, Some(songs.as_path()), &save);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    key_tap(&mut screen, &mut pixels, &mut now, "F2");
    run(&mut screen, &mut pixels, &mut now, 100.0);
    let favorites = trace::take();
    std::env::remove_var("TJA_API_TRACE");
    assert!(
        favorites
            .iter()
            .any(|line| line.contains(":OpenVirtualFolder(") && line.contains("\"Favorites\"")),
        "the favorite did not survive the reopen; traced {} calls",
        favorites.len()
    );
    drop(screen);
    reset_keyboard();
    let _ = std::fs::remove_dir_all(&data);
}

fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return files;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files.extend(walk_files(&path));
        } else {
            files.push(path);
        }
    }
    files
}

/// `resume` reactivates the same activity (C# latestSongSelect), so the cursor is still on the song
/// that just played: one decide opens its difficulty list and another mounts it again.
#[test]
fn resuming_after_a_play_keeps_the_song_cursor() {
    let _guard = OWM_SELECT.lock().unwrap_or_else(|e| e.into_inner());
    let Some(root) = content_root() else { return };
    let songs = root.join("Songs");
    reset_keyboard();
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    let mut screen = open(&root, Some(songs.as_path()));
    screen.set_ignore_song_unlockables(true);
    walk_to_first_song(&mut screen, &mut pixels, &mut now);
    play_current_song(&mut screen, &mut pixels, &mut now);
    assert!(screen.play_request().is_some(), "the song did not mount");
    // the play/result returned: the same World and activity continue
    screen.resume();
    run(&mut screen, &mut pixels, &mut now, 600.0);
    // the cursor is still on the played song: decide opens its difficulty list, then a difficulty mounts it
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 900.0);
    for _ in 0..3 {
        press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
        run(&mut screen, &mut pixels, &mut now, 150.0);
    }
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    assert!(
        screen.play_request().is_some(),
        "the cursor was not kept across resume"
    );
    drop(screen);
    reset_keyboard();
}
