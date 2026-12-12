use super::super::*;

#[test]
fn closed_dan_curtain_is_behind_combo_in_both_skin_formats() {
    use std::sync::Arc;
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let world = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    let current = if world.join("SkinConfig.ini").is_file() {
        world
    } else {
        workspace.join("app/src/main/assets/skins/yuberz-opentaiko")
    };
    if !current.is_file() {
        eprintln!("skip: the yuberz-opentaiko asset is not present");
        return;
    }
    let skins = [
        workspace.join("app/src/main/assets/skins/jpn-nijiiro"),
        current,
    ];
    for (index, root) in skins.into_iter().enumerate() {
        if !root.join("SkinConfig.ini").exists() {
            panic!("missing fixture {}", root.display());
        }
        let mut game = super::super::Session::new_with_skin(
            "BPM:120\nCOURSE:Oni\n#START\n0000,\n#END\n",
            "",
            None,
            None,
            None,
            0.0,
            Some(&root),
            false,
        )
        .unwrap();
        let mut snapshot = game.render_snapshot(1280, 720);
        snapshot.course_index = 5;
        snapshot.dan_current_segment = 1;
        snapshot.dan_segment_count = 2;
        snapshot.dan_segment_elapsed_ms = 1500.0;
        Arc::make_mut(&mut snapshot.scene).combo = 12;
        let mut renderer = super::super::LaneRenderer::new(Some(&root));
        let skin = renderer.skin.as_mut().unwrap();
        let mut course = game.engine.course().clone();
        course.course.index = 5;
        course.course.label = "Dan".into();
        skin.configure_course(&course);
        assert_eq!(
            skin.legacy_dan_active(),
            index == 0,
            "exercise both version-specific paths"
        );
        // A deterministic overlap fixture: relocate only the in-memory HUD,
        // leaving the original skin files and curtain geometry untouched.
        skin.combo_pos = (skin.lane_pos.0 + 250.0, skin.lane_pos.1 + 100.0);
        skin.combo_text_pos = skin.combo_pos;
        let mut curtain = vec![0; 1280 * 720];
        skin.draw_dan_certificate_curtain_close(
            &mut tja_render::Frame::new(&mut curtain, 1280, 720),
            snapshot.scale,
            1500.0,
            false,
        );
        let mut with_combo = vec![0; curtain.len()];
        let mut without_combo = vec![0; curtain.len()];
        renderer.render(&mut with_combo, 1280, 720, 0.0, &snapshot);
        Arc::make_mut(&mut snapshot.scene).combo = 0;
        renderer.render(&mut without_combo, 1280, 720, 0.0, &snapshot);
        let overlap = curtain
            .iter()
            .zip(&with_combo)
            .zip(&without_combo)
            .filter(|((mask, with), without)| **mask >> 24 == 255 && with != without)
            .count();
        assert!(
            overlap > 0,
            "{}: combo must cover opaque curtain",
            root.display()
        );
    }
}

/// A dan without #NEXTSONG has no medley entries (CTja.cs:2504-2567): it
/// still plays, but the list/result show no song rows.
#[test]
fn a_dan_without_nextsong_plays_without_medley_rows() {
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skin = workspace.join("app/src/main/assets/skins/jpn-nijiiro");
    let chart = "TITLE:Basic\nCOURSE:Dan\nBPM:120\n#START\n1111,\n#END\n";
    let mut game =
        super::super::Session::new_with_skin(chart, "", None, None, None, 0.0, Some(&skin), false)
            .unwrap();
    assert!(game.engine.course().dan_songs.is_empty());
    let mut pixels = vec![0u32; 160 * 90];
    let mut clock = 0.0;
    while !game.finished() {
        clock += 1000.0 / 60.0;
        assert!(clock < 60_000.0, "the dan must finish");
        game.set_debug_chart_ms(Some(clock));
        game.render(&mut pixels, 160, 90);
    }
    let result = game.result();
    assert!(result.dan_song_results.is_empty());
    assert!(result.dan_exam_results.is_empty());
}

#[test]
fn dan_panel_hides_through_the_curtain_and_song_title() {
    let text = "TITLE:T\nCOURSE:Dan\n#START\n#NEXTSONG A,,G,a.ogg,100,100,5\n1000,\n#NEXTSONG B,,G,b.ogg,100,100,5\n1000,\n#END\n";
    let song = tja_core::parse_with(text, tja_core::ParseOptions::new("dan.tja")).unwrap();
    let course = song
        .courses
        .iter()
        .find(|course| course.course.is_dan())
        .unwrap();
    let start = course.dan_segment_clock_start(1);
    assert!(!super::super::dan_panel_visible(course, start + 10.0));
    assert!(!super::super::dan_panel_visible(course, start + 6196.0));
    assert!(super::super::dan_panel_visible(course, start + 6197.0));
}

#[test]
fn current_world_dan_notes_remain_visible_in_the_full_lane() {
    let (Some(skin), Some(chart)) = (
        std::env::var_os("TJA_POCKET_CURRENT_WORLD_SKIN"),
        std::env::var_os("TJA_POCKET_DAN_CHART"),
    ) else {
        return;
    };
    let chart = tja_core::decode(&std::fs::read(chart).unwrap());
    let mut options = tja_skin::play_options::PlayOptions::new(false);
    assert!(options.restore("1,0,0,0,2,0,0,1,0,5,0,0,1"));
    let mut session = super::super::Session::new_with_skin_course_options(
        &chart,
        "",
        None,
        None,
        None,
        0.0,
        Some(std::path::Path::new(&skin)),
        true,
        Some(5),
        Some(&options),
    )
    .unwrap();
    let mut audio = vec![0_i16; 48_000 * 2 * 3];
    session.fill(&mut audio);
    session.report_played(48_000 * 3);
    let snapshot = session.render_snapshot(1280, 720);
    assert!(snapshot.dan_segment_elapsed_ms >= 2569.0);
    assert!(!snapshot.skin_notes.is_empty());
    let mut pixels = vec![0; 1280 * 720];
    let mut renderer = super::super::GameplayRenderer::new_with_scene(
        Some(std::path::Path::new(&skin)),
        session.skin_scene(),
    );
    session.configure_renderer(&mut renderer);
    renderer.render(&mut pixels, 1280, 720, &snapshot);
    let red_pixels = (200..320)
        .flat_map(|y| (450..1280).map(move |x| y * 1280 + x))
        .filter(|&i| {
            let p = pixels[i];
            let r = (p >> 16) & 255;
            let b = p & 255;
            r > 150 && r > b * 3 / 2
        })
        .count();
    assert!(
        red_pixels > 200,
        "red notes must be visible after the opening curtain"
    );
}
#[test]
fn dan_curtain_text_prebake_keeps_the_frame() {
    // Baking the curtain's text early (CStageSongLoading.cs:407-421) only fills the
    // skin's glyph cache: the same frame drawn before and after is identical.
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let skin = workspace.join("app/src/main/assets/skins/jpn-nijiiro");
    let chart = "BPM:120\nCOURSE:Dan\nEXAM1:g,70,80,m\n#START\n\
                 #NEXTSONG First,,,first.ogg,100,0\n1111,\n\
                 #NEXTSONG Second,,,second.ogg,100,0\n1111,\n#END\n";
    let mut session = Session::new_with_skin_course_options(
        chart,
        "",
        None,
        None,
        None,
        0.0,
        Some(&skin),
        true,
        Some(5),
        None,
    )
    .unwrap();
    session.fifo_start_epoch = Some(Instant::now() - std::time::Duration::from_secs(2));
    session.set_debug_chart_ms(Some(10_000.0));
    let mut before = vec![0u32; 640 * 360];
    session.render(&mut before, 640, 360);
    session.warm_dan_curtain_text();
    let mut after = vec![0u32; 640 * 360];
    session.render(&mut after, 640, 360);
    assert_eq!(before, after);
}

#[test]
fn normal_song_without_audio_still_plays() {
    // 0.7.0.7 leaves the WAVE sound null and keeps the chart going (CTja.cs:781-796).
    let mut session = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    let mut block = [0i16; 384];
    session.fill(&mut block);
    session.report_played(192);
    assert!(session.now_ms() >= 0.0);
}

#[test]
fn dan_session_keeps_playing_and_reports_a_missing_audio_filename() {
    let dir = std::env::temp_dir().join(format!("tjapocket-dan-missing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let chart = "BPM:120\nCOURSE:Dan\n#START\n#NEXTSONG First,,,first.wav,100,0\n1,\n#NEXTSONG Second,,,missing.wav,100,0\n1,\n#END\n";
    let path = dir.join("test.tja");
    std::fs::write(&path, chart).unwrap();
    let layout = format!("chart_path={}\nsong_root={}", path.display(), dir.display());
    // 0.7.0.7 keeps the play going when a WAVE is missing (CTja.cs:781-796): the
    // session is created, every missing song is counted, and the medley runs.
    let mut session = super::super::Session::new(chart, &layout, None, None, None, 0.0).unwrap();
    assert_eq!(session.dan_audio_error(), Some("first.wav"));
    assert_eq!(session.dan_audio_missing_count(), 2);
    // One notice per play: the second check (another frame or activity instance) is silent.
    assert_eq!(
        session.take_dan_audio_warning().as_deref(),
        Some("first.wav")
    );
    assert_eq!(session.take_dan_audio_warning(), None);
    let mut block = [0i16; 384];
    session.fill(&mut block);
    session.report_played(192);
    assert!(session.now_ms() >= 0.0);
    let audio = tja_audio::DecodedAudio {
        samples: vec![0.0; 8],
        channels: 1,
        sample_rate: 8000,
    };
    let session = super::super::Session::new(chart, &layout, Some(audio), None, None, 0.0).unwrap();
    assert_eq!(session.dan_audio_error(), Some("missing.wav"));
    assert_eq!(session.dan_audio_missing_count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn supplied_dan_archive_charts_resolve_and_decode_all_audio() {
    let Ok(root) = std::env::var("TJA_DAN_ARCHIVE_QA_ROOT") else {
        return;
    };
    let root = std::path::Path::new(&root);
    let report = tja_library::SongIndex::scan(root);
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.records.len(), 14);
    let mut audio_count = 0;
    for record in &report.records {
        let course = record
            .courses
            .iter()
            .find(|course| course.is_dan)
            .unwrap_or_else(|| panic!("missing Dan course: {}", record.path.display()));
        assert_eq!(course.dan_songs.len(), 3, "{}", record.title);
        assert!(
            course.dan_songs[0]
                .exams
                .iter()
                .any(|exam| !exam.individual),
            "{}",
            record.title
        );
        for segment in &course.dan_songs {
            let path =
                tja_library::resolve_audio(root, record.path.parent().unwrap(), &segment.file_name)
                    .unwrap_or_else(|| panic!("missing {}: {}", record.title, segment.file_name));
            let bytes = std::fs::read(&path).unwrap();
            let audio = tja_audio::decode_audio(&bytes)
                .unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            assert!(!audio.samples.is_empty(), "{}", path.display());
            audio_count += 1;
        }
    }
    assert_eq!(audio_count, 42);
}

#[test]
fn supplied_dan_courses_switch_real_audio_at_song_boundaries() {
    let Ok(root) = std::env::var("TJA_DAN_ARCHIVE_QA_ROOT") else {
        return;
    };
    let root = std::path::Path::new(&root);
    let report = tja_library::SongIndex::scan(root);
    for title in ["初段", "十段"] {
        let record = report
            .records
            .iter()
            .find(|record| record.title == title)
            .unwrap();
        let course = record.courses.iter().find(|course| course.is_dan).unwrap();
        let first = tja_library::resolve_audio(
            root,
            record.path.parent().unwrap(),
            &course.dan_songs[0].file_name,
        )
        .unwrap();
        let first = tja_audio::decode_audio(&std::fs::read(first).unwrap())
            .unwrap()
            .resampled_to(8000);
        let chart = tja_core::decode(&std::fs::read(&record.path).unwrap());
        let layout = format!(
            "chart_path={}\nsong_root={}",
            record.path.display(),
            root.display()
        );
        let mut session =
            super::super::Session::new(&chart, &layout, Some(first), None, None, 1000.0).unwrap();
        let starts: Vec<u64> = session
            .dan_audio
            .as_ref()
            .unwrap()
            .remaining
            .iter()
            .map(|(frame, _)| *frame)
            .collect();
        assert_eq!(starts.len(), 2, "{title}");
        for start in starts {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
            while !session.mixer.has_scheduled_bgm() && std::time::Instant::now() < deadline {
                session
                    .dan_audio
                    .as_mut()
                    .unwrap()
                    .update(&mut session.mixer);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(
                session.mixer.has_scheduled_bgm(),
                "{title}: {:?}",
                session.dan_audio_error()
            );
            let mut block = [0i16; 384];
            while session.mixer.output_frame() < start {
                let count = (start - session.mixer.output_frame()).min(192) as usize;
                session.fill(&mut block[..count * 2]);
            }
            session.fill(&mut block[..2]);
            assert_eq!(session.mixer.bgm_frame(), 1, "{title}, frame {start}");
        }
    }
}

#[test]
fn dan_session_switches_three_tracks_at_offset_adjusted_boundaries() {
    let dir = std::env::temp_dir().join(format!("tjapocket-dan-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = |sample: i16| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&40u32.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8000u32.to_le_bytes());
        bytes.extend_from_slice(&16000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&4u32.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes.extend_from_slice(&sample.to_le_bytes());
        bytes
    };
    std::fs::write(dir.join("second.wav"), wav(16384)).unwrap();
    std::fs::write(dir.join("third.wav"), wav(24576)).unwrap();
    let chart = "BPM:120\nOFFSET:0.5\nCOURSE:Dan\n#START\n\
                 #NEXTSONG First,,,first.wav,100,0\n1000,\n\
                 #NEXTSONG Second,,,second.wav,100,0\n1000,\n\
                 #NEXTSONG Third,,,third.wav,100,0\n1000,\n#END\n";
    let chart_path = dir.join("test.tja");
    std::fs::write(&chart_path, chart).unwrap();
    let layout = format!(
        "chart_path={}\nsong_root={}",
        chart_path.display(),
        dir.display()
    );
    let mut session = super::super::Session::new(
        chart,
        &layout,
        Some(tja_audio::DecodedAudio {
            samples: vec![0.25; 200_000],
            channels: 1,
            sample_rate: 8000,
        }),
        None,
        None,
        1000.0,
    )
    .unwrap();
    let starts: Vec<u64> = session
        .engine
        .course()
        .dan_songs
        .iter()
        .skip(1)
        .map(|song| ((1000.0 + song.start_time_ms + 500.0) * 8.0).round() as u64)
        .collect();
    for (index, start) in starts.into_iter().enumerate() {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !session.mixer.has_scheduled_bgm() && std::time::Instant::now() < deadline {
            session
                .dan_audio
                .as_mut()
                .unwrap()
                .update(&mut session.mixer);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(session.mixer.has_scheduled_bgm());
        let remaining = start - session.mixer.output_frame();
        let mut before = vec![0i16; remaining as usize * 2];
        session.fill(&mut before);
        let mut boundary = [0i16; 2];
        session.fill(&mut boundary);
        let expected = if index == 0 { 16383 } else { 24575 };
        assert_eq!(boundary, [expected; 2]);
    }
    drop(session);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn dan_loader_prefetches_next_track_and_schedules_its_boundary() {
    let path = std::env::temp_dir().join(format!("tjapocket-dan-audio-{}.wav", std::process::id()));
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&40u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&4u32.to_le_bytes());
    wav.extend_from_slice(&[0, 64, 0, 64]);
    std::fs::write(&path, wav).unwrap();
    let mut loader = super::super::DanAudioLoader::new([(3, path.clone())].into(), 8000, 1.0);
    let mut mixer = tja_audio::Mixer::new(
        tja_audio::DecodedAudio {
            samples: vec![0.25; 8],
            channels: 1,
            sample_rate: 8000,
        },
        1.0,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !mixer.has_scheduled_bgm() && std::time::Instant::now() < deadline {
        loader.update(&mut mixer);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(mixer.has_scheduled_bgm(), "{:?}", loader.error);
    let mut samples = [0.0; 10];
    mixer.fill(&mut samples);
    assert_eq!(&samples[..6], &[0.25; 6]);
    assert_eq!(&samples[6..], &[0.5; 4]);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn dan_loader_keeps_going_after_a_missing_track() {
    // 0.7.0.7 loads each WAVE on its own (CTja.cs:752-796): one missing song
    // must not stop the songs after it.
    let dir = std::env::temp_dir().join(format!("tjapocket-dan-skip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let good = dir.join("good.wav");
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&40u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes());
    wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&4u32.to_le_bytes());
    wav.extend_from_slice(&[0, 64, 0, 64]);
    std::fs::write(&good, wav).unwrap();
    let missing = dir.join("missing.wav");
    let mut loader =
        super::super::DanAudioLoader::new([(0u64, missing), (0u64, good)].into(), 8000, 1.0);
    let mut mixer = tja_audio::Mixer::new(
        tja_audio::DecodedAudio {
            samples: vec![0.25; 8],
            channels: 1,
            sample_rate: 8000,
        },
        1.0,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !mixer.has_scheduled_bgm() && std::time::Instant::now() < deadline {
        loader.update(&mut mixer);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(loader.error.as_deref(), Some("missing.wav"));
    assert!(
        mixer.has_scheduled_bgm(),
        "the song after the missing one still loads"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
