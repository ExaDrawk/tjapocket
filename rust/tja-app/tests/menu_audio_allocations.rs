use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tja_app::{menu_audio::MenuAudio, select_session::SelectEntry, SelectSession};

#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn repeated_preview_selection_and_active_pcm_fill_allocate_nothing() {
    let root = std::env::temp_dir().join(format!(
        "tja-preview-allocation-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&root).unwrap();
    let chart = root.join("preview.tja");
    let wave = root.join("preview.wav");
    std::fs::write(&chart, "TITLE:Allocation fixture\nBPM:120\nWAVE:preview.wav\nDEMOSTART:0.003\nSONGVOL:50\nCOURSE:Oni\n#START\n1000,\n#END\n").unwrap();
    let data_bytes = 480u32 * 4;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48_000u32.to_le_bytes());
    wav.extend_from_slice(&192_000u32.to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for _ in 0..480 {
        wav.extend_from_slice(&8192i16.to_le_bytes());
        wav.extend_from_slice(&(-8192i16).to_le_bytes());
    }
    std::fs::write(&wave, wav).unwrap();
    let entry = SelectEntry {
        metadata: Default::default(),
        title: "Allocation fixture".into(),
        subtitle: String::new(),
        genre: String::new(),
        level: 1,
        course_index: 3,
        course: "Oni".into(),
        path: chart.to_string_lossy().into_owned(),
        audio: Some(wave.to_string_lossy().into_owned()),
        preimage: None,
        levels: [-1, -1, -1, 1, -1],
        bpms: [120; 3],
        rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: Vec::new(),
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    };
    let mut select = SelectSession::new(Path::new("__missing_select_skin__"), vec![entry]);
    select.set_search_query("Allocation fixture");
    let selected = select.preview_selection().unwrap();
    let audio = MenuAudio::load(Path::new("__missing_select_skin__"));
    audio
        .lock()
        .unwrap()
        .observe(Some(Arc::clone(&selected)), true);
    // Exercise the real wait, background decoder, DEMOSTART and SONGVOL path.
    let start = Instant::now();
    loop {
        let mut audio = audio.lock().unwrap();
        audio.fill(480);
        if audio.diagnostics()[2] >= 0 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "preview decoder never became ready"
        );
        drop(audio);
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut audio = audio.lock().unwrap();
    assert_eq!(
        audio.diagnostics()[3],
        144,
        "DEMOSTART is three milliseconds at 48kHz"
    );
    assert_eq!(
        audio.diagnostics()[13],
        500,
        "SONGVOL applies to the decoded preview"
    );
    let generation = audio.diagnostics()[1];
    let control_allocations = allocations::count(|| {
        for _ in 0..100 {
            std::hint::black_box((selected.chart.clone(), selected.audio.clone()));
        }
    });
    assert!(
        control_allocations >= 200,
        "the counter must detect the two path-string copies"
    );
    let mut same_instance = true;
    let mut correct_pcm = true;
    let allocated = allocations::count(|| {
        for _ in 0..2000 {
            let current = select.preview_selection().unwrap();
            same_instance &= Arc::ptr_eq(&current, &selected);
            audio.observe(Some(current), true);
            let pcm = audio.fill(480);
            correct_pcm &= pcm.as_chunks::<2>().0.iter().all(|frame| {
                (frame[0] as i32 - 4096).abs() <= 1 && (frame[1] as i32 + 4096).abs() <= 1
            });
        }
    });
    assert_eq!(
        allocated, 0,
        "steady 5ms menu blocks must not clone path strings"
    );
    assert!(same_instance && correct_pcm);
    assert_eq!(
        audio.diagnostics()[1],
        generation,
        "unchanged selection must not restart preview"
    );
    assert!(
        audio.diagnostics()[4] > 1000,
        "preview must loop from DEMOSTART throughout the measurement"
    );
    println!("{{\"preview_blocks\":2000,\"frames_per_block\":240,\"steady_allocations\":{allocated},\"control_path_copy_allocations\":{control_allocations},\"demo_start_frame\":{},\"demo_loops\":{},\"gain_milli\":{}}}",
        audio.diagnostics()[3], audio.diagnostics()[4], audio.diagnostics()[13]);
    drop(audio);
    // Remove only this test's two known files and empty directory.
    std::fs::remove_file(chart).unwrap();
    std::fs::remove_file(wave).unwrap();
    std::fs::remove_dir(root).unwrap();
}
