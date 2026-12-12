#[test]
fn source_searchd_folder_drives_difficulty_level_filter_and_back() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let mut song = entry_at("/songs/chart.tja", "Search target", "");
    song.levels[2] = 8;
    song.levels[3] = 10;
    let folder = tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: "/songs/search".into(),
        title: "Search".into(),
        genre: "SearchD".into(),
        background_type: None,
        background_color: 0xffffffff,
        bar_color: 0xffffffff,
    };
    let mut select = SelectSession::new_with_boxes(&root, vec![song], vec![folder]);
    select.cursor = select
        .nodes
        .iter()
        .position(|node| matches!(node, super::SelectNode::Box(_)))
        .unwrap();
    assert!(select.decide().is_none());
    assert_eq!(select.search_context, Some([3, 8, 0]));
    select.move_cursor(-1);
    select.decide();
    assert_eq!(select.search_context, Some([2, 6, 1]));
    select.move_cursor(2);
    select.decide();
    assert_eq!(select.difficulty_search, Some((2, 8)));
    assert!(select
        .nodes
        .iter()
        .any(|node| matches!(node, super::SelectNode::Song(0))));
    select.cursor = 0;
    assert!(matches!(select.nodes[0], super::SelectNode::BackBox));
    select.decide();
    assert!(select.difficulty_search.is_none());
    assert!(select
        .nodes
        .iter()
        .any(|node| matches!(node, super::SelectNode::Box(_))));
}

#[test]
fn menu_raster_resolution_is_the_authored_skin_canvas_not_a_fixed_1080p_value() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    if !root
        .join("../../app/src/main/assets/skins/jpn-nijiiro")
        .is_dir()
        || !root.join("../../app/src/main/assets/open-taiko").is_dir()
    {
        eprintln!("skip: the bundled skin asset is not present");
        return;
    }
    let legacy = SelectSession::new(
        &root.join("../../app/src/main/assets/skins/jpn-nijiiro"),
        Vec::new(),
    );
    assert_eq!(legacy.resolution(), (1280, 720));
    let simple = SelectSession::new(
        &root.join("../../app/src/main/assets/open-taiko"),
        Vec::new(),
    );
    assert_eq!(simple.resolution(), (1920, 1080));
}
use super::{
    format_scan_issue_summary, song_table_state, SelectEntry, SelectFilter, SelectSession,
    SelectSessionSlot, SharedScoreStore, CUSTOM_CHARTS_BACKGROUND_TYPE,
};
use std::path::Path;
use tja_library::score_store::ScoreStore;
use tja_skin::{BoxTransition, SongBarKind};

fn entry(chart: &str, audio: &str) -> SelectEntry {
    SelectEntry {
        metadata: Default::default(),
        title: chart.into(),
        genre: String::new(),
        level: 1,
        course_index: 1,
        course: "NORMAL".into(),
        path: format!("/songs/{chart}.tja"),
        audio: Some(format!("/songs/{audio}.ogg")),
        preimage: None,
        subtitle: String::new(),
        levels: [-1, 1, -1, -1, -1],
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: Vec::new(),
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    }
}

#[test]
fn normal_and_dan_entries_with_same_path_keep_selected_course_after_sort() {
    let normal = entry("shared", "shared");
    let mut dan = normal.clone();
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![normal, dan]);
    // The regular list hides the dan chart (song_select_core/Script.lua:564); the dan stage
    // still resolves the same path to its own course.
    assert!(session.songs.iter().all(|bar| bar.course_index != 5));
    session.set_filter(SelectFilter::Dan);
    session.cursor = session.nodes.iter().position(|node| matches!(node, super::SelectNode::Song(index) if session.entries[*index].course_index == 5)).unwrap();
    session.set_sort(super::SelectSort::TitleDescending);
    assert_eq!(session.decide_course(), Some(5));
}

#[test]
fn normal_selection_search_does_not_expose_dan_charts() {
    let normal = entry("ordinary", "ordinary");
    let mut dan = entry("Challenge", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![normal, dan]);
    let candidates = session
        .nodes
        .iter()
        .find_map(|node| match node {
            super::SelectNode::Random(indices) => Some(indices),
            _ => None,
        })
        .expect("normal selection includes a random entry");
    assert!(candidates
        .iter()
        .all(|&index| session.entries[index].course_index != 5));
    // PC's regular list excludes the dan genre outright, so a search cannot bring it back.
    session.set_search_query("challenge");
    assert!(
        session.nodes.is_empty(),
        "the regular list hides dan charts even in search"
    );
}

#[test]
fn normal_selection_hides_the_folder_that_only_holds_a_dan() {
    let mut dan = entry_at("/songs/folder/dan.tja", "Challenge", "");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let folder = tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: "/songs/folder".into(),
        title: "Folder".into(),
        genre: String::new(),
        background_type: None,
        background_color: 0xffffffff,
        bar_color: 0xffffffff,
    };
    let mut session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![dan],
        vec![folder.clone()],
    );
    // HideEmptyFolders: the folder holds no chart of the regular list.
    assert!(!session
        .nodes
        .iter()
        .any(|node| matches!(node, super::SelectNode::Box(_))));
    // The dan stage still reaches it.
    session.set_filter(SelectFilter::Dan);
    assert!(session.songs.iter().any(|bar| bar.course_index == 5));
}

#[test]
fn dan_and_tower_filters_expose_only_their_selected_course_entries() {
    let root = Path::new("__missing_select_skin__");
    let normal = entry("normal", "normal");
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut tower = entry("tower", "tower");
    tower.course_index = 6;
    tower.course = "TOWER".into();
    let mut session = SelectSession::new(root, vec![normal, dan, tower]);

    session.set_filter(SelectFilter::Dan);
    assert_eq!(
        session
            .songs
            .iter()
            .filter(|bar| bar.kind == SongBarKind::Song)
            .map(|bar| bar.course_index)
            .collect::<Vec<_>>(),
        vec![5]
    );
    session.set_filter(SelectFilter::Tower);
    assert_eq!(
        session
            .songs
            .iter()
            .filter(|bar| bar.kind == SongBarKind::Song)
            .map(|bar| bar.course_index)
            .collect::<Vec<_>>(),
        vec![6]
    );
    session.set_filter(SelectFilter::All);
    assert_eq!(
        session
            .songs
            .iter()
            .filter(|bar| bar.kind == SongBarKind::Song)
            .map(|bar| bar.course_index)
            .collect::<Vec<_>>(),
        vec![1],
        "the regular list hides the dan and tower courses"
    );
}

#[test]
fn dan_filter_decides_the_selected_chart() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let mut session = SelectSession::new(&root, vec![dan]);
    session.set_filter(SelectFilter::Dan);
    assert!(session.dan_list_active());
    let mut pixels = vec![0; 640 * 360];
    session.render(&mut pixels, 640, 360, 0.0);
    session.render(&mut pixels, 640, 360, 5_999.0);
    assert_eq!(
        session.decide(),
        None,
        "the legacy list waits for the visible intro"
    );
    session.render(&mut pixels, 640, 360, 6_000.0);
    assert_eq!(session.decide(), Some("/songs/dan.tja".into()));
    assert_eq!(session.dan_cancel(), super::DanBack::Leave);
}

/// The device's keyboard/DPAD path: the three boards (Standard / Pagoda /
/// Exit) cycle through `move_cursor` and decide into the list.
#[test]
fn dan_menu_keyboard_path_cycles_three_boards_and_enters_the_list() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![dan]);
    start_dan_boards(&mut session);
    assert!(session.dan_menu_active());
    assert_eq!(session.dan.menu_choice, 0, "Standard is the entry choice");
    session.move_cursor(1);
    assert_eq!(session.dan.menu_choice, 1, "Pagoda");
    session.move_cursor(1);
    assert_eq!(session.dan.menu_choice, 2, "Exit");
    session.move_cursor(1);
    assert_eq!(
        session.dan.menu_choice, 0,
        "the boards wrap like Script.lua"
    );
    session.move_cursor(-1);
    assert_eq!(session.dan.menu_choice, 2, "backwards wraps too");
    // DPAD left/right and up/down both arrive here; Standard then opens the list.
    session.move_cursor(1);
    assert_eq!(session.dan.menu_choice, 0);
    assert!(!session.dan_menu_decide(), "Standard is not the exit board");
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    session.render(&mut pixels, 1920, 1080, 1000.0);
    assert!(!session.dan_menu_active());
    assert!(
        !session.nodes.is_empty(),
        "the dan list is reachable by keyboard"
    );
}

/// The debug freeze holds the dan stage and confirm clocks at the PC
/// probe's definition: ms since the stage entry, ms since the confirm
/// opened (48 857 / 987).
#[test]
fn dan_select_debug_clock_freezes_the_stage_and_confirm() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![dan]);
    start_dan_boards(&mut session);
    session.set_debug_scene_ms(Some(48_857.0));
    let (_anim, confirm) = session.dan_views(1_000.0, 450.0, 220.0, 250.0, 300.0);
    assert!(confirm.is_none());
    let (anim, _) = session.dan_views(1_016.0, 450.0, 220.0, 250.0, 300.0);
    // The PC probe's list entry: 1957ms into the stage, so a frozen 48857 renders the list
    // 46900ms after its entry (the PC capture's pulse phase).
    assert_eq!(
        anim.list_elapsed_ms, 46_900.0,
        "the list keeps the frozen clock"
    );
    assert_eq!(anim.menu_elapsed_ms, 48_857.0);
    assert_eq!(anim.stage, tja_skin::select::DanStage::Menu);
    // Standard flies out, then the list's clock stays frozen as well.
    session.dan_menu_decide();
    let (flying, _) = session.dan_views(2_000.0, 450.0, 220.0, 250.0, 300.0);
    assert_eq!(flying.menu_elapsed_ms, 48_857.0);
    // The confirm: 987ms after it opened, whatever the scene time is.
    session.set_dan_challenge(Some(0));
    session.set_debug_confirm_ms(Some(987.0));
    let (_anim, confirm) = session.dan_views(50_987.0, 450.0, 220.0, 250.0, 300.0);
    let confirm = confirm.expect("the confirm view");
    assert_eq!(confirm.elapsed_ms, 987.0);
    assert!(!confirm.closing);
    // Clearing the freeze restores the live clock.
    session.set_debug_scene_ms(None);
    session.set_debug_confirm_ms(None);
    let (_anim, confirm) = session.dan_views(60_000.0, 450.0, 220.0, 250.0, 300.0);
    assert!(confirm.is_some_and(|confirm| confirm.elapsed_ms > 987.0));
}

#[test]
fn dan_menu_exit_leaves_the_dan_mode() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![dan]);
    start_dan_boards(&mut session);
    // The boards are Standard, Pagoda, then the Exit pill; walk to Exit and decide.
    session.move_cursor(2);
    assert!(
        session.dan_menu_decide(),
        "Exit asks the caller to leave the dan mode"
    );
}

#[test]
fn dan_menu_pagoda_hands_over_to_the_tower_stage() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let mut tower = entry("tower", "tower");
    tower.course_index = 6;
    tower.course = "TOWER".into();
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![dan, tower]);
    start_dan_boards(&mut session);
    session.move_cursor(1);
    assert!(
        !session.dan_menu_decide(),
        "the Pagoda board flies out first"
    );
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    session.render(&mut pixels, 1920, 1080, 1000.0);
    assert_eq!(session.filter(), SelectFilter::Tower);
}

#[test]
fn dan_filter_renders_the_dedicated_selection_screen() {
    let mut dan = entry("dan", "dan");
    dan.course_index = 5;
    dan.course = "DAN".into();
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut session = SelectSession::new(&root, vec![dan]);
    let mut regular = vec![0; 640 * 360];
    let mut filtered = vec![0; 640 * 360];
    session.render(&mut regular, 640, 360, 1000.0);
    assert!(session.dan_challenge_buttons().is_none());
    session.set_filter(SelectFilter::Dan);
    session.cursor = session
        .nodes
        .iter()
        .position(|node| matches!(node, super::SelectNode::Song(_)))
        .unwrap();
    session.render(&mut filtered, 640, 360, 1000.0);
    assert!(
        regular != filtered,
        "the Dan filter must render its own stage"
    );
    let buttons = session
        .dan_challenge_buttons()
        .expect("the skin supplies challenge art");
    assert!(buttons[8] < buttons[4] && buttons[4] < buttons[0]);
    assert!(buttons
        .as_chunks::<4>()
        .0
        .iter()
        .all(|rect| rect[0] < rect[2] && rect[1] < rect[3]));
    session.set_dan_challenge(Some(1));
    let mut challenge = vec![0; 640 * 360];
    session.render(&mut challenge, 640, 360, 1000.0);
    assert!(
        challenge != filtered,
        "the confirmation uses the selected skin's challenge art"
    );
}

/// A dan entry with a path so the list has something to select.
fn dan_entry(title: &str) -> SelectEntry {
    let mut entry = entry(&title.to_lowercase(), title);
    entry.course_index = 5;
    entry.course = "DAN".into();
    entry
}

/// Exercise the board state machine without depending on external OWM assets.
fn start_dan_boards(session: &mut SelectSession) {
    session.set_filter(SelectFilter::Dan);
    session.dan.stage = tja_skin::select::DanStage::Menu;
    session.dan.has_board_menu = true;
}

/// Drive the boards to the list and past the bar setup (menu out at 570ms, bars at 750ms).
fn enter_dan_list(session: &mut SelectSession) {
    start_dan_boards(session);
    assert!(!session.dan_menu_decide());
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    session.render(&mut pixels, 1920, 1080, 1_000.0);
    session.render(&mut pixels, 1920, 1080, 2_000.0);
    assert!(!session.dan_menu_active(), "the list follows the boards");
}

#[test]
fn dan_cancel_walks_back_to_the_boards_then_leaves_the_mode() {
    let mut session =
        SelectSession::new(Path::new("__missing_select_skin__"), vec![dan_entry("dan")]);
    enter_dan_list(&mut session);
    // standard_dan.lua `_handle_cancel` at the list root: the boards fly back in.
    assert_eq!(session.dan_cancel(), super::DanBack::Handled);
    assert!(session.dan_menu_active());
    // The boards have nothing behind them on Pocket: the caller leaves the dan mode.
    assert_eq!(session.dan_cancel(), super::DanBack::Leave);
}

#[test]
fn dan_menu_takes_input_only_after_landing_and_not_while_flying_out() {
    let mut session =
        SelectSession::new(Path::new("__missing_select_skin__"), vec![dan_entry("dan")]);
    start_dan_boards(&mut session);
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    // Mid-flight (Script.lua `landed` is at slide_in + stagger = 640ms).
    session.move_cursor(1);
    assert_eq!(session.dan_menu_choice(), 0);
    session.render(&mut pixels, 1920, 1080, 700.0);
    session.move_cursor(1);
    assert_eq!(session.dan_menu_choice(), 1);
    // A cancel is accepted while the boards fly in.
    assert_eq!(session.dan_cancel(), super::DanBack::Leave);
}

#[test]
fn dan_list_ignores_input_during_the_bar_setup_and_resumes_immediately() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![dan_entry("alpha"), dan_entry("beta")],
    );
    start_dan_boards(&mut session);
    assert!(!session.dan_menu_decide());
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    session.render(&mut pixels, 1920, 1080, 1_000.0);
    // The list has just appeared; standard_dan.lua's setup ignores every input.
    assert_eq!(session.cursor(), 0);
    session.move_cursor(1);
    assert_eq!(session.cursor(), 0, "no input during the bar setup");
    assert!(session.decide().is_none(), "no decide during the bar setup");
    session.render(&mut pixels, 1920, 1080, 1_800.0);
    // PC restarts its own counters on every press: two presses in a row both move.
    session.move_cursor(1);
    assert_eq!(session.cursor(), 1);
    session.move_cursor(1);
    assert_eq!(session.cursor(), 0);
    session.move_cursor(-1);
    assert_eq!(session.cursor(), 1);
}

#[test]
fn normal_list_hides_dan_charts_and_dan_folders() {
    let folder = tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: "/songs/段位道場".into(),
        title: "段位道場".into(),
        genre: "段位道場".into(),
        background_type: None,
        background_color: 0xffffffff,
        bar_color: 0xffffffff,
    };
    let session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![entry("normal", "normal"), dan_entry("dan")],
        vec![folder],
    );
    // song_select_core/Script.lua:564 excludes the dan genre from the regular list.
    assert!(session.songs.iter().all(|bar| bar.course_index != 5));
    assert!(!session
        .nodes
        .iter()
        .any(|node| matches!(node, super::SelectNode::Box(_))));
}

#[test]
fn dan_confirm_takes_input_only_once_unrolled() {
    let mut session =
        SelectSession::new(Path::new("__missing_select_skin__"), vec![dan_entry("dan")]);
    enter_dan_list(&mut session);
    session.set_dan_challenge(Some(0));
    let mut pixels = vec![0; 1920 * 1080];
    // The scroll is still unrolling (confirm.open_s = 450ms).
    session.render(&mut pixels, 1920, 1080, 3_000.0);
    session.render(&mut pixels, 1920, 1080, 3_200.0);
    assert!(!session.dan_confirm_ready());
    session.render(&mut pixels, 1920, 1080, 3_500.0);
    session.render(&mut pixels, 1920, 1080, 3_700.0);
    assert!(session.dan_confirm_ready());
    // Closing (roll-up) also owns the input.
    session.set_dan_challenge(None);
    session.render(&mut pixels, 1920, 1080, 3_720.0);
    assert!(!session.dan_confirm_ready());
    assert!(
        !session.dan_list_takes_input(),
        "the list waits for the scroll to shut"
    );
}

#[test]
fn dan_list_queues_the_bar_tick_while_the_slots_appear() {
    let mut session =
        SelectSession::new(Path::new("__missing_select_skin__"), vec![dan_entry("dan")]);
    start_dan_boards(&mut session);
    assert!(!session.dan_menu_decide());
    let mut pixels = vec![0; 1920 * 1080];
    session.render(&mut pixels, 1920, 1080, 0.0);
    assert_eq!(
        session.take_dan_sound(),
        super::DAN_SFX_DECIDE,
        "Standard is decided"
    );
    session.render(&mut pixels, 1920, 1080, 1_000.0);
    assert_eq!(session.take_dan_sound(), -1, "no bar is in the first slots");
    // The chosen bar sits at slot 7 (visible_before), so it appears at 350ms.
    session.render(&mut pixels, 1920, 1080, 1_400.0);
    assert_eq!(session.take_dan_sound(), super::DAN_SFX_TICK);
    session.render(&mut pixels, 1920, 1080, 2_000.0);
    assert_eq!(
        session.take_dan_sound(),
        -1,
        "the empty slots after the one bar stay silent"
    );
}

#[test]
fn dan_speed_state_prefers_the_layout_rate() {
    let mut session =
        SelectSession::new(Path::new("__missing_select_skin__"), vec![dan_entry("dan")]);
    let options = tja_skin::play_options::PlayOptions::new(false);
    session.configure_play_options(&options);
    assert_eq!(session.dan_speed_state().0, 1.0);
    session.configure_play_layout("training_mode=0\nuser_playback_rate=1.5\n");
    assert_eq!(session.dan_speed_state().0, 1.5);
}

#[test]
fn dan_list_state_and_cursor_survive_a_rebuilt_session() {
    let first_entries = vec![dan_entry("Alpha"), dan_entry("Beta"), dan_entry("Gamma")];
    let mut first = SelectSession::new(Path::new("__missing_select_skin__"), first_entries);
    enter_dan_list(&mut first);
    first.move_cursor(2);
    let cursor = first.cursor();
    assert_eq!(cursor, 2);
    let key = first.selected_key().expect("the selected dan has a key");

    let mut restored = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![dan_entry("Alpha"), dan_entry("Beta"), dan_entry("Gamma")],
    );
    start_dan_boards(&mut restored);
    assert!(restored.select_key(&key));
    assert_eq!(
        restored.cursor(),
        cursor,
        "the Activity restore keeps the dan"
    );
    assert!(
        !restored.dan_list_active(),
        "the fresh session starts on the boards"
    );
    assert!(restored.dan_enter_list());
    assert!(restored.dan_list_active());

    let mut pixels = vec![0; 1920 * 1080];
    restored.render(&mut pixels, 1920, 1080, 0.0);
    restored.render(&mut pixels, 1920, 1080, 2_000.0);
    assert!(restored.dan_list_takes_input());
    assert!(restored.dan_return_from_play());
    assert_eq!(
        restored.cursor(),
        cursor,
        "returning from play keeps the dan"
    );
    restored.render(&mut pixels, 1920, 1080, 3_000.0);
    assert!(
        !restored.dan_list_takes_input(),
        "standard_dan.enter(CB, true) replays the bar entrance before input"
    );
    assert!(!restored.select_key("s:/songs/missing.tja\n5"));
    assert!(!restored.select_key("junk"));
}

fn entry_at(path: &str, title: &str, audio: &str) -> SelectEntry {
    SelectEntry {
        metadata: Default::default(),
        title: title.into(),
        genre: "Anime".into(),
        level: 1,
        course_index: 3,
        course: "ONI".into(),
        path: path.into(),
        audio: Some(audio.into()),
        preimage: None,
        subtitle: String::new(),
        levels: [-1, -1, -1, 1, -1],
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: Vec::new(),
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    }
}

fn finish_scroll(session: &mut SelectSession, start_ms: f64) {
    let duration_ms = session.skin.scroll_duration_ms();
    session.scroll_animation_progress(start_ms);
    session.scroll_animation_progress(start_ms + duration_ms);
}

/// Decide on a box node and run the ctBoxOpen transition to completion.
fn decide_box(session: &mut SelectSession, start_ms: f64) {
    assert_eq!(session.decide(), None, "box decide starts the flight");
    let mut now_ms = start_ms;
    while let Some(transition) = session.box_animation_progress(now_ms) {
        now_ms += 16.0;
        let _ = transition;
    }
}

fn scroll_sample(session: &mut SelectSession, now_ms: f64) -> Option<(i32, f32)> {
    session
        .scroll_animation_progress(now_ms)
        .map(|scroll| (scroll.direction, scroll.progress))
}

fn center_open_sample(session: &mut SelectSession, now_ms: f64) -> Option<u16> {
    session
        .center_open_progress(now_ms)
        .map(|transition| transition.counter)
}

#[test]
fn folder_decide_flies_bars_and_swaps_halfway_through_ctboxopen() {
    let outer = std::path::PathBuf::from("/songs/box");
    let folders = vec![tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: outer.clone(),
        title: "Folder".into(),
        genre: "Anime".into(),
        background_type: Some(1),
        background_color: 0xFFFF_FFFF,
        bar_color: 0xFFFF_FFFF,
    }];
    let mut session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![
            entry_at("/songs/root.tja", "Root", "/songs/root.wav"),
            entry_at("/songs/box/inside.tja", "Inside", "/songs/box/inside.wav"),
        ],
        folders,
    );
    while session.songs[session.cursor()].kind != SongBarKind::Box {
        session.move_cursor(1);
        finish_scroll(&mut session, 0.0);
    }
    let root_song_count = session.songs.len();
    // Decide starts ctBoxOpen at 200 and locks navigation.
    assert_eq!(session.decide(), None);
    assert_eq!(session.move_cursor(1), ());
    assert_eq!(
        session.box_animation_progress(1_000.0).map(|t| t.value),
        Some(200.0),
        "the first frame only starts the counter"
    );
    assert_eq!(session.decide(), None, "input locks during the flight");
    // Before the swap the root list is still visible.
    let before_swap = session
        .box_animation_progress(1_000.0 + 1_000.0)
        .expect("still flying before the swap");
    assert!(before_swap.value < BoxTransition::SWAP_VALUE);
    assert_eq!(session.songs.len(), root_song_count);
    // Past the swap the folder list replaced the root list.
    session.box_animation_progress(1_000.0 + 2_200.0);
    assert!(session
        .songs
        .iter()
        .any(|song| song.kind == SongBarKind::BackBox));
    // The counter ends at 2700 and clears the transition.
    assert_eq!(session.box_animation_progress(1_000.0 + 4_000.0), None);
    session.box_animation_progress(1_000.0 + 4_100.0);
    assert_eq!(
        session.decide(),
        None,
        "back box decide restarts cleanly after the transition"
    );
    let mut now_ms = 5_000.0;
    while session.box_animation_progress(now_ms).is_some() {
        now_ms += 16.0;
    }
    assert_eq!(
        session.songs.len(),
        root_song_count,
        "close restores the root list"
    );
}

#[test]
fn box_def_folders_open_back_and_keep_song_audio_paired() {
    let outer = std::path::PathBuf::from("/songs/box");
    let nested = outer.join("nested");
    let folders = vec![
        tja_library::BoxRecord {
            font_color: None,
            box_character: "0".into(),
            path: outer.clone(),
            title: "Folder".into(),
            genre: "Anime".into(),
            background_type: Some(1),
            background_color: 0xFFFF_FFFF,
            bar_color: 0xFFFF_FFFF,
        },
        tja_library::BoxRecord {
            font_color: None,
            box_character: "0".into(),
            path: nested.clone(),
            title: "Nested".into(),
            genre: "Variety".into(),
            background_type: Some(5),
            background_color: 0xFFFF_FFFF,
            bar_color: 0xFFFF_FFFF,
        },
    ];
    let mut session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![
            entry_at("/songs/root.tja", "Root", "/songs/root.wav"),
            entry_at("/songs/box/direct.tja", "Direct", "/songs/box/direct.wav"),
            entry_at(
                "/songs/box/nested/inside.tja",
                "Inside",
                "/songs/box/nested/inside.wav",
            ),
        ],
        folders,
    );

    assert_eq!(session.songs[0].kind, SongBarKind::Box);
    assert_eq!(session.songs[0].background_type, 1);
    decide_box(&mut session, 1_000.0);
    assert_eq!(session.songs[0].kind, SongBarKind::BackBox);
    assert_eq!(session.songs[1].title, "Direct");
    assert_eq!(session.songs[1].background_type, 1);
    assert_eq!(session.songs[2].kind, SongBarKind::Box);
    assert_eq!(session.songs[2].background_type, 5);
    session.move_cursor(1);
    finish_scroll(&mut session, 0.0);
    assert_eq!(session.decide(), Some("/songs/box/direct.tja".into()));
    assert_eq!(session.decide_audio(), Some("/songs/box/direct.wav".into()));

    session.move_cursor(1);
    finish_scroll(&mut session, 1_000.0);
    decide_box(&mut session, 2_000.0);
    assert_eq!(session.songs[0].kind, SongBarKind::BackBox);
    assert_eq!(session.songs[1].title, "Inside");
    assert_eq!(session.songs[1].background_type, 5);
    decide_box(&mut session, 3_000.0);
    assert_eq!(session.songs[2].kind, SongBarKind::Box);
}

#[test]
fn search_box_filters_and_cancels_inside_the_same_select_session() {
    let root = std::path::PathBuf::from("/songs/search");
    let folders = vec![tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: root.clone(),
        title: "Search by text".into(),
        genre: "SearchT".into(),
        background_type: Some(1),
        background_color: 0xFFFF_FFFF,
        bar_color: 0xFFFF_FFFF,
    }];
    let mut session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![
            entry_at(
                "/songs/search/alpha.tja",
                "Alpha",
                "/songs/search/alpha.wav",
            ),
            entry_at("/songs/search/beta.tja", "Beta", "/songs/search/beta.wav"),
        ],
        folders,
    );
    assert_eq!(session.songs[0].kind, SongBarKind::Box);
    assert!(session.text_search_folder());
    session.set_text_search("Alpha", 0);
    assert!(session.songs.iter().any(|song| song.title == "Alpha"));
    assert!(!session.songs.iter().any(|song| song.title == "Beta"));
    assert!(session.cancel_search());
    assert_eq!(session.songs[0].title, "Search by text");
    assert!(session.text_search_folder());
}

#[test]
fn tja_genre_does_not_override_opentaiko_folder_background_type() {
    let mut chart = entry_at("/songs/hypernova.tja", "HYPERNOVA", "/songs/hypernova.ogg");
    chart.genre = "ナムコオリジナル".into();
    chart.subtitle = "「SUPERNOVA」Remixed by モリモリあつし".into();
    let session = SelectSession::new(Path::new("__missing_select_skin__"), vec![chart]);
    let song = &session.songs[0];
    assert_eq!(song.genre, 3, "GENRE still selects the Namco bar texture");
    assert_eq!(song.subtitle, "「SUPERNOVA」Remixed by モリモリあつし");
    assert_eq!(
        song.background_type, CUSTOM_CHARTS_BACKGROUND_TYPE,
        "OpenTaiko keeps the default background for a root TJA when no box.def overrides it"
    );
}

#[test]
fn selected_chart_and_audio_stay_paired_when_cursor_moves() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![
            entry("second", "second"),
            entry("shortened_chart", "Original Wave"),
        ],
    );
    // Songs render in the default PathAscending order, so "second" sorts
    // ahead of "shortened_chart" regardless of the insertion order.
    assert_eq!(session.decide(), Some("/songs/second.tja".into()));
    assert_eq!(session.decide_audio(), Some("/songs/second.ogg".into()));

    session.move_cursor(1);
    finish_scroll(&mut session, 0.0);
    assert_eq!(session.decide(), Some("/songs/shortened_chart.tja".into()));
    assert_eq!(
        session.decide_audio(),
        Some("/songs/Original Wave.ogg".into())
    );
}

#[test]
fn random_row_is_visible_and_keeps_the_chosen_chart_with_its_audio() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first"), entry("second", "second")],
    );
    assert_eq!(session.songs.len(), 3);
    assert_eq!(session.songs[2].kind, SongBarKind::Random);

    session.move_cursor(2);
    let path = session.decide().expect("random entry chooses a chart");
    let audio = session.decide_audio().expect("chosen chart has audio");
    assert!(
        (path == "/songs/first.tja" && audio == "/songs/first.ogg")
            || (path == "/songs/second.tja" && audio == "/songs/second.ogg"),
        "random chart and audio must remain paired: {path} / {audio}"
    );
    assert_eq!(session.decide_course(), Some(1));
}

#[test]
fn song_select_scroll_matches_skin_timing_easing_and_input_lock() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first"), entry("second", "second")],
    );
    assert_eq!(session.skin.scroll_duration_ms(), 120.0);

    session.move_cursor(1);
    assert_eq!(session.cursor(), 1);
    assert_eq!(
        session.decide(),
        None,
        "OpenTaiko locks decide during scroll"
    );
    assert_eq!(scroll_sample(&mut session, 1_000.0), Some((1, 0.0)));
    let halfway = scroll_sample(&mut session, 1_060.0).expect("scroll remains active halfway");
    assert_eq!(halfway.0, 1);
    assert!((halfway.1 - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.001);
    assert_eq!(
        scroll_sample(&mut session, 1_040.0),
        Some(halfway),
        "backward frame times cannot rewind the animation"
    );

    session.move_cursor(-1);
    assert_eq!(session.cursor(), 1, "input is ignored during movement");
    assert_eq!(scroll_sample(&mut session, 1_120.0), None);
    session.move_cursor(-1);
    assert_eq!(session.cursor(), 0, "input resumes at the skin duration");
}

#[test]
fn center_bar_opens_after_opentaiko_delay_and_settles_at_520ms() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first")],
    );
    assert_eq!(center_open_sample(&mut session, 1_000.0), Some(0));
    assert_eq!(center_open_sample(&mut session, 1_198.0), Some(99));
    assert_eq!(center_open_sample(&mut session, 1_200.0), Some(100));
    assert_eq!(center_open_sample(&mut session, 1_400.0), Some(200));
    assert_eq!(center_open_sample(&mut session, 1_460.0), Some(230));
    assert_eq!(center_open_sample(&mut session, 1_458.0), Some(230));
    assert_eq!(center_open_sample(&mut session, 1_520.0), None);

    session.move_cursor(1);
    assert_eq!(center_open_sample(&mut session, 2_000.0), Some(0));
}

#[test]
fn retained_menu_foreground_uses_the_song_decision_epoch() {
    use tja_skin::MenuCharacterCue as Cue;
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first")],
    );
    session.begin_difficulty(1000.0);
    assert_eq!(
        session.menu_character_cue(1350.0, Some(Cue::Select { elapsed_ms: 0.0 })),
        Cue::Select { elapsed_ms: 350.0 }
    );
    assert_eq!(
        session.menu_character_cue(1400.0, Some(Cue::Jump { elapsed_ms: 20.0 })),
        Cue::Jump { elapsed_ms: 20.0 }
    );
}

#[test]
fn preview_cache_reuses_one_selection_and_replaces_changed_chart_or_audio() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first")],
    );
    let first = session.preview_selection_for(0).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &first,
        &session.preview_selection_for(0).unwrap()
    ));
    session.entries[0].audio = Some("/songs/replaced.ogg".into());
    let replaced_audio = session.preview_selection_for(0).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&first, &replaced_audio));
    assert_eq!(replaced_audio.audio, "/songs/replaced.ogg");
    assert_eq!(
        first.audio, "/songs/first.ogg",
        "an in-flight decoder keeps its immutable selection"
    );
    session.entries[0].path = "/songs/replaced.tja".into();
    let replaced_chart = session.preview_selection_for(0).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&replaced_audio, &replaced_chart));
    assert_eq!(replaced_chart.chart, "/songs/replaced.tja");
    session.entries[0].audio = None;
    assert!(session.preview_selection_for(0).is_none());
}

#[test]
fn song_preview_waits_for_list_scroll_but_not_center_bar_opening() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first"), entry("second", "second")],
    );

    assert!(session.preview_ready());
    assert_eq!(center_open_sample(&mut session, 1_000.0), Some(0));
    assert!(
        session.preview_ready(),
        "opening the centre bar must not add a second preview wait"
    );
    assert_eq!(center_open_sample(&mut session, 1_520.0), None);
    assert!(session.preview_ready());
    session.move_cursor(1);
    assert!(
        !session.preview_ready(),
        "a pending scroll blocks preview immediately"
    );
    assert!(scroll_sample(&mut session, 2_000.0).is_some());
    assert!(!session.preview_ready());
    assert!(scroll_sample(&mut session, 2_120.0).is_none());
    assert!(
        session.preview_ready(),
        "the completed scroll releases preview independently of ctBarOpen"
    );
    assert!(center_open_sample(&mut session, 2_120.0).is_some());
    assert!(session.preview_ready());
}

#[test]
fn decide_starts_and_completes_ctbarflash() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first")],
    );
    assert_eq!(
        session.bar_flash_progress(1_000.0),
        None,
        "idle before decide"
    );
    assert_eq!(session.decide().as_deref(), Some("/songs/first.tja"));
    assert_eq!(
        session.bar_flash_progress(1_000.0),
        Some(tja_skin::select::BarFlash { counter: 0 }),
        "the first frame only starts the counter"
    );
    assert_eq!(
        session
            .bar_flash_progress(1_100.0)
            .map(|flash| flash.counter),
        Some(100)
    );
    assert_eq!(
        session
            .bar_flash_progress(1_050.0)
            .map(|flash| flash.counter),
        Some(100),
        "backward frame times cannot rewind the flash"
    );
    assert_eq!(
        session.bar_flash_progress(3_700.0),
        None,
        "IsEnded at 2700 returns to the plain frame"
    );

    session.move_cursor(1);
    assert_eq!(
        session.bar_flash_progress(4_000.0),
        None,
        "cursor moves do not restart the flash"
    );
}

#[test]
fn box_decide_flashes_the_selection_frame_too() {
    let outer = std::path::PathBuf::from("/songs/box");
    let folders = vec![tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: outer.clone(),
        title: "Folder".into(),
        genre: "Anime".into(),
        background_type: None,
        background_color: 0xFFFF_FFFF,
        bar_color: 0xFFFF_FFFF,
    }];
    let mut session = SelectSession::new_with_boxes(
        Path::new("__missing_select_skin__"),
        vec![entry_at(
            "/songs/box/inside.tja",
            "Inside",
            "/songs/box/inside.wav",
        )],
        folders,
    );
    while session.songs[session.cursor()].kind != SongBarKind::Box {
        session.move_cursor(1);
        finish_scroll(&mut session, 0.0);
    }
    assert_eq!(session.decide(), None);
    assert_eq!(
        session.bar_flash_progress(1_000.0),
        Some(tja_skin::select::BarFlash { counter: 0 }),
        "folder open starts ctBarFlash"
    );
}

#[test]
fn song_bars_carry_the_save_file_crown_and_rank_table() {
    use std::sync::{Arc, Mutex};
    let store: SharedScoreStore = Arc::new(Mutex::new(ScoreStore::default()));
    store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record_result(
            "/songs/first.tja",
            3,
            10,
            1_000_000,
            999,
            0,
            0,
            0,
            true,
            false,
            1_000_000,
        );
    store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record_result(
            "/songs/second.tja",
            0,
            3,
            400_000,
            30,
            0,
            5,
            0,
            true,
            false,
            1_000_000,
        );

    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first"), entry("second", "second")],
    );
    assert_eq!(session.songs[0].clears, [0; 5], "no save attached yet");
    session.attach_save(Arc::clone(&store));
    // SaveFile.cs L362-363: table value = EClearStatus + 1 / rank + 1.
    assert_eq!(session.songs[0].clears, [0, 0, 0, 4, 0], "all perfect");
    assert_eq!(session.songs[0].ranks, [0, 0, 0, 7, 0], "1M rank tier");
    assert_eq!(session.hud_counts[1].score_rank_counts, [0; 7]);
    assert_eq!(
        session.hud_counts[5].score_rank_counts,
        [0, 0, 0, 0, 0, 0, 1]
    );
    assert_eq!(
        session.songs[1].clears,
        [2, 0, 0, 0, 0],
        "cleared with misses"
    );
    assert_eq!(session.songs[1].ranks, [0, 0, 0, 0, 0], "below 500k");

    // A result recorded after attaching refreshes the bar marks too.
    store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record_result(
            "/songs/second.tja",
            0,
            3,
            700_000,
            80,
            0,
            0,
            0,
            true,
            false,
            1_000_000,
        );
    session.refresh_hud_counts();
    assert_eq!(
        session.hud_counts[0].score_rank_counts,
        [0, 0, 1, 0, 0, 0, 0]
    );
    assert_eq!(
        session.hud_counts[5].score_rank_counts,
        [0, 0, 0, 0, 0, 0, 1]
    );
    assert_eq!(
        session.songs[1].clears,
        [4, 0, 0, 0, 0],
        "all perfect on refresh"
    );
    assert_eq!(
        session.songs[1].ranks,
        [3, 0, 0, 0, 0],
        "700k tier on refresh"
    );
}

#[test]
fn indexed_ceiling_repairs_legacy_ranks_before_caching_the_select_board() {
    let path = std::env::temp_dir().join(format!("select-rank-migrate-{}.dat", std::process::id()));
    std::fs::write(
        &path,
        "medals=42\nsong\t/songs/ceiling.tja\ncourse\t3\t1000000\t6\t3\t8\t99\n",
    )
    .unwrap();
    let mut chart = entry("ceiling", "ceiling");
    chart.course_index = 3;
    chart.levels = [-1, -1, -1, 5, -1];
    chart.rank_ceilings = [0, 0, 0, 1_000_020, 0];
    let store = std::sync::Arc::new(std::sync::Mutex::new(ScoreStore::load(&path)));
    let mut select = SelectSession::new(Path::new("__missing_select_skin__"), vec![chart]);
    select.attach_save(std::sync::Arc::clone(&store));
    assert_eq!(
        select.hud_counts[5].score_rank_counts,
        [0, 0, 0, 0, 0, 1, 0]
    );
    assert_eq!(select.songs[0].ranks[3], 6, "source table encodes rank + 1");
    assert_eq!(select.songs[0].clears[3], 4);
    let store = store.lock().unwrap();
    let best = store.course_bests("/songs/ceiling.tja").unwrap()[3].unwrap();
    assert_eq!(
        (best.score, best.play_count, best.last_played_ms),
        (1_000_000, 8, 99)
    );
    assert_eq!(store.medals, 42);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn profile_high_score_follows_selected_course_and_does_not_borrow_another_record() {
    let mut chart = entry("ranks", "ranks");
    chart.levels = [1, 2, 3, 4, 5];
    let mut session = SelectSession::new(Path::new("__missing_select_skin__"), vec![chart]);
    let mut store = ScoreStore::default();
    for (course, score) in [(0, 500_000), (2, 700_000), (3, 900_000), (4, 1_000_000)] {
        store.record_result(
            "/songs/ranks.tja",
            course,
            5,
            score,
            100,
            0,
            0,
            0,
            true,
            false,
            1_000_000,
        );
    }
    session.attach_save(std::sync::Arc::new(std::sync::Mutex::new(store)));
    assert_eq!(
        session.selected_high_score(None),
        Some((1, 0)),
        "unplayed Normal must not borrow Easy"
    );
    for (course, score) in [
        (0, 500_000),
        (1, 0),
        (2, 700_000),
        (3, 900_000),
        (4, 1_000_000),
    ] {
        assert_eq!(
            session.selected_high_score(Some(course)),
            Some((course, score))
        );
    }
}

#[test]
fn song_table_state_maps_the_store_records_to_table_values() {
    let mut store = ScoreStore::default();
    store.record_result("/a.tja", 2, 5, 800_000, 50, 0, 0, 0, true, false, 1_000_000);
    store.record_result(
        "/missing-path.tja",
        1,
        5,
        600_000,
        20,
        5,
        0,
        0,
        true,
        false,
        1_000_000,
    );
    let (clears, ranks) = song_table_state(&store, "/a.tja");
    assert_eq!(clears, [0, 0, 4, 0, 0], "no-miss clear records all perfect");
    assert_eq!(ranks, [0, 0, 4, 0, 0], "800k is the 4th tier");
    assert_eq!(song_table_state(&store, "/none.tja"), ([0; 5], [0; 5]));
}

#[test]
fn score_frame_breathing_only_ticks_after_the_centre_bar_settles() {
    let mut session = SelectSession::new(
        Path::new("__missing_select_skin__"),
        vec![entry("first", "first"), entry("second", "second")],
    );
    assert_eq!(
        session.score_frame_progress(1_000.0),
        None,
        "OpenTaiko's fresh ctScoreFrameAnime never ticks before the first move"
    );
    session.move_cursor(1);
    assert_eq!(
        session.score_frame_progress(1_000.0),
        None,
        "TickLoop waits for BarAnimeCount == 1.0"
    );
    finish_scroll(&mut session, 1_000.0);
    let mut now_ms = 1_000.0;
    while session.center_open_progress(now_ms).is_some() {
        now_ms += 16.0;
    }
    assert_eq!(session.score_frame_progress(2_000.0), Some(0));
    assert_eq!(session.score_frame_progress(2_000.0 + 2_745.0), Some(2_745));
    assert_eq!(
        session.score_frame_progress(2_000.0 + 6_000.0),
        Some(0),
        "the 6000-tick loop wraps"
    );
    session.move_cursor(1);
    finish_scroll(&mut session, 9_000.0);
    assert_eq!(
        session.score_frame_progress(9_000.0),
        None,
        "moving restarts ctScoreFrameAnime from zero"
    );
}

#[test]
fn scan_issue_summary_shows_safe_names_and_caps_the_example_list() {
    let failures: Vec<_> = (0..12)
        .map(|index| tja_library::ScanFailure {
            path: Path::new("/songs").join(format!("bad-{index}.tja")),
            reason: if index == 0 {
                "bad\nchart".to_string()
            } else {
                "invalid chart".to_string()
            },
        })
        .collect();
    let summary = format_scan_issue_summary(&failures);
    let lines: Vec<_> = summary.lines().collect();
    assert_eq!(lines[0], "12");
    assert_eq!(lines.len(), 11, "at most ten diagnostics are returned");
    assert_eq!(lines[1], "bad-0.tja\tbad chart");
    assert_eq!(lines[10], "bad-9.tja\tinvalid chart");
}

#[test]
fn stale_select_handles_cannot_read_or_retire_replacement() {
    let mut slot = SelectSessionSlot::new();
    let make = || SelectSession::new(Path::new("__missing_select_skin__"), Vec::new());
    let first = slot.install(make());
    let retained = slot
        .get(first)
        .expect("difficulty retains its own generation");
    let second = slot.install(make());
    assert!(second > first);
    assert!(slot.get(0).is_none());
    assert!(slot.get(first).is_none());
    assert!(slot.retire(first).is_none());
    assert!(slot.get(second).is_some());
    assert!(slot.retire(second).is_some());
    assert!(slot.get(second).is_none());
    assert!(slot.retire(second).is_none());
    let third = slot.install(make());
    assert!(third > second);
    assert!(slot.get(second).is_none());
    assert!(slot.current().is_some());
    assert_eq!(
        retained.lock().unwrap().cursor(),
        0,
        "retained actor remains alive after the Activity is replaced"
    );
    assert!(!std::sync::Arc::ptr_eq(&retained, &slot.current().unwrap()));
}

fn featured_fixture(name: &str) -> (std::path::PathBuf, SelectEntry, SelectEntry) {
    let root =
        std::env::temp_dir().join(format!("tja-select-featured-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("songs/A")).unwrap();
    std::fs::create_dir_all(root.join("songs/B")).unwrap();
    std::fs::write(
        root.join("songs/A/uniqueID.json"),
        r#"{"id":"uid-a","url":""}"#,
    )
    .unwrap();
    std::fs::write(
        root.join("songs/B/uniqueID.json"),
        r#"{"id":"uid-b","url":""}"#,
    )
    .unwrap();
    let mut a = entry_at(&root.join("songs/A/a.tja").to_string_lossy(), "A", "a");
    a.course_index = 1;
    let mut b = entry_at(&root.join("songs/B/b.tja").to_string_lossy(), "B", "b");
    b.course_index = 1;
    (root, a, b)
}

#[test]
fn featured_boxes_match_unique_id_and_shown_first() {
    let (root, a, b) = featured_fixture("match");
    let config = root.join("skin/Modules/Activities/song_select_core/Config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(
        config.join("featured_boxes.json"),
        r#"{"boxes":[{"id":"picks","genre":"Recommended","title":"Picks","uids":["uid-b","missing"]}]}"#,
    )
    .unwrap();
    let mut session = SelectSession::new(&root.join("skin"), vec![a, b]);
    // The box is the first node, before the song list.
    let super::SelectNode::Box(index) = session.nodes[0] else {
        panic!("the featured box is first: {:?}", session.songs[0].title);
    };
    assert_eq!(session.folders[index].title, "Picks");
    decide_box(&mut session, 0.0);
    let titles: Vec<&str> = session
        .songs
        .iter()
        .filter(|bar| bar.kind == SongBarKind::Song)
        .map(|bar| bar.title.as_str())
        .collect();
    assert_eq!(titles, vec!["B"], "only the uid-named song is in the box");
    assert!(session
        .current_folder
        .as_ref()
        .is_some_and(|path| session.featured.iter().any(|box_| &box_.path == path)));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn real_owm_featured_boxes_load_from_the_publish_skin() {
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let skin = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    let config = skin.join("Modules/Activities/song_select_core/Config/featured_boxes.json");
    let Ok(text) = std::fs::read_to_string(&config) else {
        return;
    };
    let doc: serde_json::Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap();
    let uid = doc["boxes"][0]["uids"][0].as_str().unwrap().to_string();
    let root = std::env::temp_dir().join(format!("tja-select-featured-owm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("songs/S")).unwrap();
    std::fs::write(
        root.join("songs/S/uniqueID.json"),
        format!(r#"{{"id":"{uid}","url":""}}"#),
    )
    .unwrap();
    let song = entry_at(&root.join("songs/S/s.tja").to_string_lossy(), "S", "s");
    let session = SelectSession::new(&skin, vec![song]);
    assert!(
        matches!(session.nodes.first(), Some(super::SelectNode::Box(_))),
        "the real OWM featured box is first"
    );
    let _ = std::fs::remove_dir_all(root);
}
