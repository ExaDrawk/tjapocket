use super::*;
use crate::model::NoteType;

fn parse_min(text: &str) -> TjaSong {
    parse_with(text, ParseOptions::new("test.tja")).expect("parse")
}

#[test]
fn overflowing_timing_headers_do_not_poison_note_times() {
    let song =
        parse_min("BPM:1e999\nOFFSET:1e999\nDEMOSTART:1e999\nCOURSE:Oni\n#START\n1111,\n#END\n");
    assert_eq!(song.bpm, 120.0);
    assert_eq!(song.offset_ms, 0.0);
    assert_eq!(song.demo_start_ms, Some(0.0));
    assert!(song.courses[0]
        .notes
        .iter()
        .all(|note| note.time_ms.is_finite()));
}

#[test]
fn many_balloons_preserve_counts_and_end_times_across_branches() {
    let counts = (1..=1000)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(",");
    let measures = "7800,\n".repeat(1000);
    let text = format!("BPM:120\nCOURSE:Oni\nBALLOON:{counts}\nBALLOONEXP:{counts}\nBALLOONMAS:{counts}\n#START\n{measures}#BRANCHSTART p,50,80\n#N\n{measures}#E\n{measures}#M\n{measures}#BRANCHEND\n#END\n");
    let started = std::time::Instant::now();
    let song = parse_min(&text);
    eprintln!("4000-balloon parse: {:?}", started.elapsed());
    let course = &song.courses[0];
    let balloons: Vec<_> = course
        .notes
        .iter()
        .chain(course.branch_notes.iter().flatten())
        .filter(|n| n.kind.is_balloon())
        .collect();
    assert_eq!(balloons.len(), 4000);
    for note in balloons {
        assert!((1..=1000).contains(&note.balloon_hits));
        assert!((note.end_time_ms - note.time_ms - 500.0).abs() < 0.001);
        assert_eq!(note.roll_end.as_ref().unwrap().time_ms, note.end_time_ms);
    }
}

#[test]
fn offset_shifts_note_times() {
    // measure 1 empty (2000ms @120bpm), '2' sits one char (500ms) into
    // measure 2; OFFSET:-2 s shifts notes +2000 ms like the Kotlin implementation.
    let song = parse_min(
        "TITLE:Offset\nBPM:120\nWAVE:\nOFFSET:-2\nCOURSE:Oni\nLEVEL:3\n#START\n,\n0202,\n#END\n",
    );
    let course = song.courses.first().unwrap();
    let first = course
        .notes
        .iter()
        .min_by(|a, b| a.time_ms.partial_cmp(&b.time_ms).unwrap())
        .unwrap();
    assert_eq!(first.time_ms, 4500.0);
}

#[test]
fn dan_header_exams_and_first_song_are_preserved() {
    let song = parse_min("COURSE:Dan\nEXAM1:g,97,100,m\n#START\n#NEXTSONG First,,,first.ogg,350,80\nEXAM2:r,1,2,m\n1111,\n#END\n");
    let songs = &song.courses[0].dan_songs;
    assert_eq!(songs.len(), 1);
    assert_eq!(songs[0].file_name, "first.ogg");
    assert_eq!(songs[0].exams.len(), 2);
    assert!(!songs[0].exams[0].individual);
    // Dan_Cert.Start(0) only turns a slot per-song when the medley has
    // more than one song, even if the only song declares it.
    assert!(!songs[0].exams[1].individual);
}

#[test]
fn dan_exam_scope_follows_dan_cert_per_slot_rule() {
    let song = parse_min(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM2:s,1,2,m\nEXAM3:r,1,2,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM2:s,5,6,m\nEXAM3:r,1,2,m\n1000,\n\
         #NEXTSONG Third,,,third.ogg,100,0\nEXAM3:r,1,2,m\n1000,\n#END\n",
    );
    let songs = &song.courses[0].dan_songs;
    assert_eq!(songs.len(), 3);
    // Slot 2: the last song does not declare it, so it is one total exam;
    // CTja keeps the first declaration and later song rows are ignored.
    assert!(
        !songs[0]
            .exams
            .iter()
            .find(|exam| exam.slot == 2)
            .unwrap()
            .individual
    );
    assert!(songs
        .iter()
        .skip(1)
        .all(|song| song.exams.iter().all(|exam| exam.slot != 2)));
    // Slot 3: declared in the last song, so every declaring song judges it.
    for song in songs {
        assert!(
            song.exams
                .iter()
                .find(|exam| exam.slot == 3)
                .unwrap()
                .individual
        );
    }
}

#[test]
fn dan_song_exam_copy_matches_ctja_when_only_later_songs_declare_a_slot() {
    let song = parse_min(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM1:r,12,20,m\n1000,\n\
         #NEXTSONG Third,,,third.ogg,100,0\nEXAM1:r,15,25,m\n1000,\n#END\n",
    );
    let songs = &song.courses[0].dan_songs;
    // Song 1's declaration is CTja's first one: it is copied into song 0.
    let copy = songs[0]
        .exams
        .iter()
        .find(|exam| exam.slot == 1)
        .expect("first declaration copied into song 0");
    assert!(copy.individual);
    assert_eq!((copy.red_value, copy.gold_value), (12, 20));
    // Every declaring song keeps its own row.
    assert_eq!(songs[1].exams[0].red_value, 12);
    assert_eq!(songs[2].exams[0].red_value, 15);
    assert!(songs[1].exams.iter().all(|exam| exam.individual));
    assert!(songs[2].exams.iter().all(|exam| exam.individual));
}

#[test]
fn normal_dan_layout_keeps_its_exam_rows() {
    // The shipped 初段 layout: header 1-3, EXAM4 in every song.
    let song = parse_min(
        "COURSE:Dan\nBPM:135\nEXAM1:g,97,100,m\nEXAM2:jp,934,980,m\nEXAM3:jb,30,15,l\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\nEXAM4:r,58,65,m\n1000,\n\
         #NEXTSONG Second,,,second.ogg,100,0\nEXAM4:r,75,84,m\n1000,\n\
         #NEXTSONG Third,,,third.ogg,100,0\nEXAM4:r,29,33,m\n1000,\n#END\n",
    );
    let songs = &song.courses[0].dan_songs;
    let slots: Vec<Vec<i32>> = songs
        .iter()
        .map(|song| song.exams.iter().map(|exam| exam.slot).collect())
        .collect();
    assert_eq!(slots, vec![vec![1, 2, 3, 4], vec![4], vec![4]]);
    assert!(songs[0].exams.iter().take(3).all(|exam| !exam.individual));
    let reds: Vec<i32> = songs
        .iter()
        .map(|song| {
            song.exams
                .iter()
                .find(|exam| exam.slot == 4)
                .unwrap()
                .red_value
        })
        .collect();
    assert_eq!(reds, vec![58, 75, 29]);
    assert!(songs.iter().all(|song| {
        song.exams
            .iter()
            .filter(|exam| exam.slot == 4)
            .all(|exam| exam.individual)
    }));
}

#[test]
fn dan_song_starts_follow_the_pc_gap_and_curtain_clock() {
    let song = parse_min(
        "COURSE:Dan\nBPM:120\n#START\n\
         #NEXTSONG First,,,first.ogg,100,0\n1111,\n\
         #NEXTSONG Second,,,second.ogg,100,0\n1111,\n\
         #NEXTSONG Third,,,third.ogg,100,0\n1111,\n#END\n",
    );
    let course = &song.courses[0];
    let songs = &course.dan_songs;
    // CTja's opening #NEXTSONG: 6200 + MusicPreTimeMs 2500 (no extra offset).
    assert_eq!(songs[0].start_time_ms, 8_700.0);
    assert_eq!(course.dan_segment_clock_start(0), 0.0);
    let first_content = songs[0].end_time_ms - songs[0].start_time_ms;
    // Later boundaries: 6200 + MusicPreTimeMs 2500.
    assert_eq!(
        songs[1].start_time_ms,
        songs[0].start_time_ms + first_content + 8_700.0
    );
    let second_content = songs[1].end_time_ms - songs[1].start_time_ms;
    assert_eq!(
        songs[2].start_time_ms,
        songs[1].start_time_ms + second_content + 8_700.0
    );
    // The curtain/title clock runs from the 0x9B boundary, not the note.
    assert_eq!(course.dan_segment_clock_start(1), songs[0].end_time_ms);
    assert_eq!(course.dan_segment_clock_start(2), songs[1].end_time_ms);
    assert!(songs[1].start_time_ms - course.dan_segment_clock_start(1) == 8_700.0);
}

#[test]
fn numeric_six_with_dan_commands_is_dan_and_tower_stays_tower() {
    let dan = parse_min(
        "COURSE:6\nEXAM1:g,80,100,m\n#START\n#NEXTSONG First,,,first.ogg,350,80\n1111,\n#END\n",
    );
    assert!(dan.courses[0].course.is_dan());
    assert_eq!(dan.courses[0].dan_songs[0].file_name, "first.ogg");
    let tower = parse_min("COURSE:6\nLIFE:3\n#START\n1111,\n#END\n");
    assert!(tower.courses[0].course.is_tower());
}

#[test]
fn dan_tick_and_colour_default_to_zero_and_white_and_follow_the_chart() {
    let plain = parse_min("COURSE:Dan\n#START\n#NEXTSONG First,,,first.ogg,350,80\n1111,\n#END\n");
    let course = &plain.courses[0];
    assert_eq!(course.dan_tick, 0);
    assert_eq!(course.dan_tick_color, DanTickColor::WHITE);
    assert_eq!(course.dan_songs[0].tick, 0);
    assert_eq!(course.dan_songs[0].tick_color, DanTickColor::WHITE);

    let ticked = parse_min(
        "COURSE:Dan\nDANTICK:3\nDANTICKCOLOR:#12AbEf\n#START\n\
         #NEXTSONG First,,,first.ogg,350,80\n1111,\n#END\n",
    );
    let course = &ticked.courses[0];
    assert_eq!(course.dan_tick, 3);
    assert_eq!(course.dan_tick_color.rgb(), 0x12ABEF);
    // The chart-level value reaches every medley segment (CTja.DANTICK).
    for segment in &course.dan_songs {
        assert_eq!((segment.tick, segment.tick_color.rgb()), (3, 0x12ABEF));
    }

    // Command form and truncation like (int)ParseReal.
    let command = parse_min(
        "COURSE:Dan\n#START\n#DANTICK 4.9\n#DANTICKCOLOR #FF8000\n\
         #NEXTSONG First,,,first.ogg,350,80\n1111,\n#END\n",
    );
    assert_eq!(command.courses[0].dan_tick, 4);
    assert_eq!(command.courses[0].dan_tick_color.rgb(), 0xFF8000);

    // An unreadable colour keeps the previous one instead of failing the chart.
    let invalid =
        parse_min("COURSE:Dan\nDANTICKCOLOR:red\n#START\n#NEXTSONG First,,,first.ogg\n,\n#END\n");
    assert_eq!(invalid.courses[0].dan_tick_color, DanTickColor::WHITE);
}

#[test]
fn dan_song_level_keeps_its_decimals_for_the_plus_icon() {
    let song = parse_min(
        "COURSE:Dan\nLEVEL:9.6\n#START\n\
         #NEXTSONG First,,,first.ogg,350,80,10.4\n1111,\n\
         #NEXTSONG Second,,,second.ogg,350,80,11\n2222,\n\
         #NEXTSONG Third,,,third.ogg,350,80\n3333,\n#END\n",
    );
    let course = &song.courses[0];
    assert_eq!(course.level, 9);
    assert_eq!(course.level_decimal, Some(9.6));
    let songs = &course.dan_songs;
    assert_eq!(songs[0].level, 10);
    assert_eq!(songs[0].level_decimal, Some(10.4));
    assert!(!songs[0].level_is_plus());
    assert_eq!(songs[0].level_with_decimals(), 10.4);
    assert_eq!(songs[1].level, 11);
    assert_eq!(songs[1].level_decimal, Some(11.0));
    assert_eq!(songs[1].level_with_decimals(), 11.0);
    // No level field: CTja keeps Level 10 and leaves LevelDecimal unset.
    assert_eq!(songs[2].level, 10);
    assert_eq!(songs[2].level_decimal, None);
    assert_eq!(songs[2].level_with_decimals(), 10.0);
    assert!(
        parse_min("COURSE:Dan\nLEVEL:12.5\n#START\n,\n#END\n").courses[0]
            .level_decimal
            .is_some_and(|level| level >= 12.5)
    );
}

#[test]
fn songvol_is_clamped_to_the_csound_range_zero_to_two_hundred() {
    // CTja.cs:3870: SONGVOL is Clamp(CSound.MinimumSongVol, CSound.MaximumSongVol) = 0..=200 (CSound.cs:17-18)
    let song_volume_of = |header: &str| {
        crate::parse_with(
            &format!("TITLE:T\n{header}\nCOURSE:Oni\nLEVEL:1\n#START\n1111,\n#END\n"),
            crate::ParseOptions::new("songvol.tja"),
        )
        .expect("parses")
        .song_volume
    };
    assert_eq!(song_volume_of("SONGVOL:80"), 80);
    assert_eq!(song_volume_of("SONGVOL:150"), 150);
    assert_eq!(song_volume_of("SONGVOL:200"), 200);
    assert_eq!(song_volume_of("SONGVOL:250"), 200);
    assert_eq!(song_volume_of("SONGVOL:-5"), 0);
}

#[test]
fn dan_nextsong_preserves_per_segment_difficulty_and_title_visibility() {
    let song = parse_min(
        "COURSE:Dan\nBPM:120\n#START\nEXAM1:g,70,80\n\
         #NEXTSONG First,Artist,,first.ogg,350,80,9,2,true\n1111,\n\
         #NEXTSONG Second,Artist,,second.ogg,350,80,10,4,false\n2222,\n#END\n",
    );
    let dan_songs = &song.courses.first().unwrap().dan_songs;
    assert_eq!(dan_songs.len(), 2);
    assert_eq!(
        (dan_songs[0].difficulty, dan_songs[0].title_show),
        (2, true)
    );
    assert_eq!(
        (dan_songs[1].difficulty, dan_songs[1].title_show),
        (4, false)
    );
}

#[test]
fn complex_scroll_preserved_on_notes() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#SCROLL 2+3i\n1122,\n#END\n");
    let course = song.courses.first().unwrap();
    assert_eq!(course.notes[0].scroll, 2.0);
    assert_eq!(course.notes[0].scroll_y, 3.0);
}

#[test]
fn gogo_and_barline_ranges() {
    let song =
        parse_min("BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n11,#GOGOEND\n#BARLINEOFF\n22,\n#END\n");
    let course = song.courses.first().unwrap();
    assert_eq!(course.gogo_ranges.len(), 1);
    assert!(course.notes.iter().filter(|n| n.gogo).count() >= 2);
    let last_bar = course.bars.last().unwrap();
    assert!(!last_bar.visible);
}

#[test]
fn branch_markers_split_and_resync() {
    // #DELAY inside #N lengthens only the N clock; BRANCHEND resyncs all
    // clocks to the longest branch (Kotlin maxByOrNull semantics).
    let song = parse_min(
        "BPM:120\nCOURSE:Oni\n#START\n\
         #BRANCHSTART r,3,6\n\
         #N\n#DELAY 0.5\n10101,\n\
         #E\n101010101011,\n\
         #BRANCHEND\n\
         2002,\n\
         #END\n",
    );
    let course = song.courses.first().unwrap();
    assert!(course.has_branch);
    assert_eq!(course.branch_points.len(), 1);
    assert_eq!(course.branch_points[0].cond_type, "r");
    // Both measures fill their full duration (2000ms); the N delay shifts
    // only the N clock. BRANCHEND arrives while #E is targeted, so the
    // clocks resync to E's cursor (Kotlin `if (branchTarget in 0..2)
    // branchTarget else maxByOrNull`), ignoring the delayed N clock.
    let common_note = course
        .notes
        .iter()
        .min_by(|a, b| a.time_ms.partial_cmp(&b.time_ms).unwrap())
        .unwrap();
    assert!(
        (common_note.time_ms - 2000.0).abs() < 1e-6,
        "common note at {}",
        common_note.time_ms
    );
    assert_eq!(course.segment_end_times.len(), 1);
    assert!((course.segment_end_times[0] - 2000.0).abs() < 1e-6);
}

#[test]
fn balloon_counts_from_common_list() {
    let song = parse_min("BPM:120\nCOURSE:Oni\nBALLOON:6,7\n#START\n7,8,7,8,7,8,7,8,\n#END\n");
    let course = song.courses.first().unwrap();
    let balloons: Vec<i32> = course
        .notes
        .iter()
        .filter(|n| n.kind.is_balloon())
        .map(|n| n.balloon_hits)
        .collect();
    // OpenTaiko requires one explicit end chip before the next balloon.
    // Once the list is exhausted OpenTaiko leaves the quota at its zero
    // field default; clamping to the last entry keeps such charts
    // playable instead of producing never-poppable balloons.
    assert_eq!(balloons, vec![6, 7, 7, 7]);
}

#[test]
fn plain_balloon_list_feeds_the_normal_branch_region() {
    let song = parse_min(
        "BPM:120\nCOURSE:Oni\nBALLOON:6,7\n#START\n#BRANCHSTART p,0,0\n#N\n7,8,\n#E\n7,8,\n#M\n7,8,\n#BRANCHEND\n#END\n",
    );
    let course = song.courses.first().unwrap();
    let quota = |branch: usize| {
        course.branch_notes[branch]
            .iter()
            .find(|n| n.kind.is_balloon())
            .map(|n| n.balloon_hits)
    };
    // OpenTaiko parses BALLOON as BALLOONNOR (CTja.cs): Normal-branch
    // chips consume the plain list; branches without their own list keep
    // the empty-list default of 5.
    assert_eq!(quota(0), Some(6));
    assert_eq!(quota(1), Some(5));
    assert_eq!(quota(2), Some(5));
}

#[test]
fn special_open_taiko_note_symbols_remain_distinct_for_rendering() {
    let song = parse_min("BPM:120\nCOURSE:Oni\nBALLOON:3\n#START\nC,\nF,\nG,\n9,\n#END\n");
    assert_eq!(
        song.courses[0]
            .notes
            .iter()
            .map(|note| note.kind)
            .collect::<Vec<_>>(),
        vec![
            NoteType::Mine,
            NoteType::Adlib,
            NoteType::Kadon,
            NoteType::Kusudama,
        ]
    );
}

#[test]
fn note_symbol_map_matches_pinned_open_taiko() {
    let known = [
        ('1', NoteType::Don),
        ('2', NoteType::Kat),
        ('3', NoteType::DonBig),
        ('4', NoteType::KatBig),
        ('5', NoteType::Roll),
        ('6', NoteType::RollBig),
        ('7', NoteType::Balloon),
        ('9', NoteType::Kusudama),
        ('A', NoteType::DonHand),
        ('B', NoteType::KatHand),
        ('C', NoteType::Mine),
        ('D', NoteType::FuseRoll),
        ('F', NoteType::Adlib),
        ('G', NoteType::Kadon),
        ('H', NoteType::RollClap),
        ('I', NoteType::RollKat),
    ];
    for (symbol, kind) in known {
        assert_eq!(note_type_for(symbol), Some(kind), "symbol {symbol}");
    }
    for symbol in [
        '0', '8', 'E', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W', 'X',
        'Y', 'Z',
    ] {
        assert_eq!(note_type_for(symbol), None, "symbol {symbol}");
    }
}

#[test]
fn unknown_opentaiko_symbols_are_timed_blanks_and_terminate_rolls() {
    // Against the pinned OpenTaiko NotesManager map, only F is ADLIB;
    // K/W/L are unknown symbols but still consume subdivisions and close a roll.
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n5,\nLKW\n1,\n#END\n");
    let notes = &song.courses[0].notes;
    assert_eq!(
        notes.iter().map(|note| note.kind).collect::<Vec<_>>(),
        vec![NoteType::Roll, NoteType::Don]
    );
    assert!((notes[0].end_time_ms - 2_000.0).abs() < 1e-6);
    assert!((notes[1].time_ms - 3_500.0).abs() < 1e-6);
}

#[test]
fn empty_zero_symbol_does_not_terminate_a_roll() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n50,\n1,\n#END\n");
    let notes = &song.courses[0].notes;
    assert_eq!(
        notes.iter().map(|note| note.kind).collect::<Vec<_>>(),
        vec![NoteType::Roll, NoteType::Don]
    );
    assert!((notes[0].end_time_ms - 2_000.0).abs() < 1e-6);
    assert_eq!(notes[1].time_ms, notes[0].end_time_ms);
}

#[test]
fn senote_applies_to_next_symbol_only() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#SENOTECHANGE 3\n1122,\n#END\n");
    let course = song.courses.first().unwrap();
    assert_eq!(course.notes[0].fixed_senote, Some(2));
    assert_eq!(course.notes[1].fixed_senote, None);
}

#[test]
fn roll_ends_at_terminator_and_next_note() {
    // "555811": repeated roll heads remain blank until the explicit 8.
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n555811,\n#END\n");
    let course = song.courses.first().unwrap();
    let rolls: Vec<&TjaNote> = course
        .notes
        .iter()
        .filter(|n| n.kind == NoteType::Roll)
        .collect();
    assert_eq!(rolls.len(), 1);
    let step = 2000.0 / 6.0;
    assert_eq!(rolls[0].time_ms, 0.0);
    assert!((rolls[0].end_time_ms - step * 3.0).abs() < 1e-6);
    let end = rolls[0].roll_end.expect("closed roll keeps end state");
    assert_eq!(end.time_ms, rolls[0].end_time_ms);
    assert_eq!(end.bpm, 120.0);
    assert_eq!(end.scroll, 1.0);
    assert_eq!(
        course
            .notes
            .iter()
            .filter(|note| note.kind == NoteType::Don)
            .map(|note| note.time_ms)
            .collect::<Vec<_>>(),
        vec![step * 4.0, step * 5.0]
    );
}

#[test]
fn roll_end_keeps_scroll_state_at_terminator() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n5,\n#BPMCHANGE 240\n#SCROLL 2\n8,\n#END\n");
    let roll = song.courses[0]
        .notes
        .iter()
        .find(|note| note.kind == NoteType::Roll)
        .unwrap();
    let end = roll.roll_end.unwrap();
    assert_eq!(end.time_ms, roll.end_time_ms);
    assert_eq!(end.bpm, 240.0);
    assert_eq!(end.scroll, 2.0);
}

#[test]
fn roll_end_inherits_head_sudden_offset() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#SUDDEN 1,0.2\n5,\n#SUDDEN 0,0\n8,\n#END\n");
    let roll = song.courses[0]
        .notes
        .iter()
        .find(|note| note.kind == NoteType::Roll)
        .unwrap();
    let end = roll.roll_end.unwrap();
    assert_eq!(roll.sudden_move_ms, 200.0);
    assert_eq!(end.sudden, roll.sudden);
    assert_eq!(end.sudden_move_ms, roll.sudden_move_ms);
}

#[test]
fn header_side_and_tower() {
    let song = parse_min("COURSE:Tower\nLIFE:5\nTOWERTYPE:Big\nSIDE:ex\n#START\n11,\n#END\n");
    let course = song.courses.first().unwrap();
    assert_eq!(course.tower_lives, Some(5));
    assert_eq!(course.tower_type.as_deref(), Some("Big"));
    assert_eq!(course.side, Side::Ex);
}

#[test]
fn tower_floor_count_is_one_more_than_the_measure_bar_lines() {
    // CSongManager.cs:629-637: the largest 0x50 chip number (the measure, CTja.cs:3155-3157) + 1; 0 outside towers
    let tower = parse_min("COURSE:Tower\nLIFE:5\n#START\n11,\n11,\n11,\n#END\n");
    assert_eq!(tower.courses.first().unwrap().tower_floor_count(), 4);
    let oni = parse_min("COURSE:Oni\n#START\n11,\n11,\n11,\n#END\n");
    assert_eq!(oni.courses.first().unwrap().tower_floor_count(), 0);
    let empty_tower = parse_min("COURSE:Tower\nLIFE:5\n#START\n#END\n");
    assert_eq!(empty_tower.courses.first().unwrap().tower_floor_count(), 1);
    // a branch section ends at its longest path (CTja.cs:2955-2972): the count starts at 2 after the first measure, the
    // paths N, E, M run 2, 1, 1 measures, so the section ends at 4; one common measure follows, so the last number is 4
    let branched = parse_min("COURSE:Tower\nLIFE:5\n#START\n11,\n#BRANCHSTART p,50,80\n#N\n11,\n11,\n#E\n11,\n#M\n11,\n#BRANCHEND\n11,\n#END\n");
    assert_eq!(branched.courses.first().unwrap().tower_floor_count(), 5);
}

#[test]
fn decode_shift_jis_and_bom() {
    // 日 = 0x93 0xFA in Shift_JIS
    assert_eq!(decode(&[0x93, 0xFA]), "日");
    assert_eq!(decode(&[0xEF, 0xBB, 0xBF, 0x41]), "A");
    assert_eq!(decode("普通".as_bytes()), "普通");
}

#[test]
fn decode_utf16_bom_preserves_japanese_headers() {
    let text = "TITLE:日本語の曲名\nWAVE:音源.ogg\nCOURSE:Oni\n#START\n1000,\n#END\n";
    for little in [true, false] {
        let mut bytes = if little {
            vec![0xff, 0xfe]
        } else {
            vec![0xfe, 0xff]
        };
        for unit in text.encode_utf16() {
            bytes.extend(if little {
                unit.to_le_bytes()
            } else {
                unit.to_be_bytes()
            });
        }
        let decoded = decode(&bytes);
        assert_eq!(decoded, text);
        let song = parse_with(&decoded, ParseOptions::new("unicode.tja")).unwrap();
        assert_eq!(song.title, "日本語の曲名");
        assert_eq!(song.wave.as_deref(), Some("音源.ogg"));
    }
}

#[test]
fn unknown_command_ignored_and_empty_course_fails() {
    let err = parse_with(
        "BPM:120\nCOURSE:Oni\n#UNKNOWNCMD 1\n",
        ParseOptions::new("x.tja"),
    );
    assert!(err.is_err());
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#WHAT\n11,\n#END\n");
    assert_eq!(song.courses.len(), 1);
    assert!(song.unsupported_commands.is_empty());
}

#[test]
fn recognized_but_unimplemented_opentaiko_effects_are_reported_with_line_numbers() {
    let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#CAMVMOVESTART 1,2,100\n1111,\n#END\n");
    assert_eq!(song.courses[0].notes.len(), 4);
    assert_eq!(
        song.unsupported_commands,
        vec![crate::model::UnsupportedTjaCommand {
            command: "#CAMVMOVESTART".into(),
            line_no: 4,
        }]
    );
}

#[test]
fn cutscene_headers_keep_paths_ranges_and_repeat_modes() {
    // CTja.cs:3994-4058: intro is <path>,<repeat>; outro is groups of <path>,<status>,<scope>,<repeat>.
    let song = parse_min(
        "BPM:120\nCOURSE:Oni\n.CUTSCENE_INTRO:intro.mp4,1\n.CUTSCENE_OUTRO:a.mp4,2,le,-1,b.mp4,4,m,0\n#START\n1,\n#END\n",
    );
    let intro = song.cut_scene_intro.as_ref().unwrap();
    assert_eq!(
        (intro.path.as_str(), intro.repeat),
        ("intro.mp4", CutSceneRepeat::EverytimeMet)
    );
    let outros = &song.cut_scene_outros;
    assert_eq!(outros.len(), 2);
    assert_eq!(
        (
            outros[0].path.as_str(),
            outros[0].clear_requirement,
            outros[0].requirement_range.as_str(),
            outros[0].repeat
        ),
        ("a.mp4", 2, "le", CutSceneRepeat::UntilFirstUnmet)
    );
    assert_eq!(
        (
            outros[1].path.as_str(),
            outros[1].clear_requirement,
            outros[1].requirement_range.as_str(),
            outros[1].repeat
        ),
        ("b.mp4", 4, "m", CutSceneRepeat::FirstMet)
    );
    // An empty path drops that entry (and its group).
    let none = parse_min(
        "BPM:120\nCOURSE:Oni\n.CUTSCENE_INTRO:\n.CUTSCENE_OUTRO:,1,me,0,z.mp4\n#START\n1,\n#END\n",
    );
    assert!(none.cut_scene_intro.is_none());
    assert_eq!(none.cut_scene_outros.len(), 1);
    assert_eq!(none.cut_scene_outros[0].path, "z.mp4");
    // The default range is "me" (CTja.cs:4039).
    assert_eq!(none.cut_scene_outros[0].requirement_range, "me");
}

#[test]
fn movie_headers_and_bga_switches_are_kept_like_ctja() {
    // CTja.cs:3852 MOVIEOFFSET, 3925 BGMOVIE, 3959 BGAxx, 1975/1984 BGAON/BGAOFF.
    let song = parse_min(
        "BPM:120\nCOURSE:Oni\nBGMOVIE:op.mp4\nMOVIEOFFSET:1.5\nBGA01:extra.mp4\n#START\n#BGAON 01 2.5\n11,\n#BGAOFF 01\n#END\n",
    );
    assert_eq!(song.movie.as_deref(), Some("op.mp4"));
    assert_eq!(song.movie_offset_ms, 1500.0);
    assert_eq!(song.bga_videos, vec![(3, "extra.mp4".to_string())]);
    let events = &song.courses[0].video_events;
    assert_eq!(events.len(), 2);
    assert!(matches!(
        events[0].kind,
        crate::model::TjaVideoEventKind::Start { index: 3, start_ms } if start_ms == 2500.0
    ));
    assert!(matches!(
        events[1].kind,
        crate::model::TjaVideoEventKind::Stop { index: 3 }
    ));
}

#[test]
fn a_hash_bga_header_registers_no_video_like_ctja() {
    // CTja.cs:1728 reads `#BGA01:file` as the command `#BGA`, and the header pass returns for it (CTja.cs:3745-3755):
    // no decoder for index 3 exists, so the chart's `#BGAON 01` shows nothing (CStagePlayScreenCommon.cs:3056-3064).
    let song = parse_min(
        "BPM:120\nCOURSE:Oni\nBGMOVIE:op.mp4\n#BGA01:extra.mp4\n#START\n#BGAON 01 2.5\n11,\n#BGAOFF 01\n#END\n",
    );
    assert_eq!(song.movie.as_deref(), Some("op.mp4"));
    assert!(song.bga_videos.is_empty(), "{:?}", song.bga_videos);
}

#[test]
fn lyric_file_references_collect_headers() {
    let refs = lyric_file_references("LYRICS:a.lrc, b.lrc\nTITLE:x\nLYRICFILE:\"c.vtt\"");
    assert_eq!(refs, vec!["a.lrc", "b.lrc", "c.vtt"]);
}
