//! Renders the ctBoxOpen flight to BMP frames for visual documentation.
use std::path::Path;
use tja_library::score_store::ScoreStore;

fn write_bmp(path: &Path, pixels: &[u32], width: usize, height: usize) {
    let row_pad = (4 - (width * 3) % 4) % 4;
    let data_size = (width * 3 + row_pad) * height;
    #[allow(clippy::same_item_push)]
    let mut bmp = Vec::with_capacity(54 + data_size);
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&(54 + data_size as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&54u32.to_le_bytes());
    bmp.extend_from_slice(&40u32.to_le_bytes());
    bmp.extend_from_slice(&(width as i32).to_le_bytes());
    bmp.extend_from_slice(&(height as i32).to_le_bytes());
    bmp.extend_from_slice(&1u16.to_le_bytes());
    bmp.extend_from_slice(&24u16.to_le_bytes());
    bmp.extend_from_slice(&[0; 4]);
    bmp.extend_from_slice(&(data_size as u32).to_le_bytes());
    bmp.extend_from_slice(&[0; 16]);
    for y in (0..height).rev() {
        for x in 0..width {
            let pixel = pixels[y * width + x];
            bmp.push((pixel & 0xFF) as u8);
            bmp.push(((pixel >> 8) & 0xFF) as u8);
            bmp.push(((pixel >> 16) & 0xFF) as u8);
        }
        bmp.extend(std::iter::repeat_n(0u8, row_pad));
    }
    let _ = std::fs::write(path, bmp);
}

#[test]
fn render_ctboxopen_flight_frames() {
    let skin_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        eprintln!("skip: open-taiko skin is not present");
        return;
    }
    let out_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/flight-frames");
    let mut entries: Vec<tja_app::select_session::SelectEntry> = (0..9)
        .map(|index| tja_app::select_session::SelectEntry {
            metadata: Default::default(),
            title: format!("Song {index}"),
            genre: if index == 4 {
                "アニメ".into()
            } else {
                "ナムコオリジナル".into()
            },
            level: 5,
            course_index: 3,
            course: "ONI".into(),
            path: format!("/songs/song{index}.tja"),
            audio: None,
            preimage: None,
            subtitle: String::new(),
            levels: [-1, -1, -1, 5, -1],
            bpms: [280; 3],
            rank_ceilings: [0; 5],
            maker: String::new(),
            dan_songs: Vec::new(),
            level_decimal: None,
            dan_tick: 0,
            dan_tick_color: Default::default(),
        })
        .collect();
    // HideEmptyFolders keeps a folder only while a chart of this view lives in
    // it, so the folder gets one (not shown at the root, only after entering).
    let mut inner = entries[0].clone();
    inner.title = "Folder Song".into();
    inner.path = "/songs/box/inner.tja".into();
    entries.push(inner);
    // Root list: 9 songs, the folder at index 9, then Random (11 nodes).
    let folders = vec![tja_library::BoxRecord {
        font_color: None,
        box_character: "0".into(),
        path: "/songs/box".into(),
        title: "交換フォルダ".into(),
        genre: "アニメ".into(),
        background_type: Some(1),
        background_color: 0xFFFF_FFFF,
        bar_color: 0xFFFF_FFFF,
    }];
    let mut session =
        tja_app::select_session::SelectSession::new_with_boxes(&skin_dir, entries, folders);
    session.attach_save(std::sync::Arc::new(std::sync::Mutex::new({
        let mut store = ScoreStore::default();
        store.record_result(
            "/songs/song0.tja",
            3,
            5,
            990_000,
            200,
            0,
            0,
            0,
            true,
            false,
            1_000_000,
        );
        store
    })));
    let mut now_ms = 0.0f64;
    // The flight derives its value from the frame clock, so now_ms can jump
    // straight to each milestone; only a couple of warm-up frames are needed.
    let mut moves = 0;
    while session.cursor_kind() != tja_skin::SongBarKind::Box {
        session.move_cursor(1);
        now_ms += 200.0;
        let mut pixels = vec![0u32; 640 * 360];
        session.render(&mut pixels, 640, 360, now_ms);
        moves += 1;
        eprintln!(
            "nav move {moves} cursor={} kind={:?}",
            session.cursor(),
            session.cursor_kind()
        );
        assert!(moves < 30, "folder never reached");
    }
    assert_eq!(session.decide(), None, "folder decide starts ctBoxOpen");
    // Snapshots at flight milestones: value 200 (start), ~1000 (fly-out),
    // ~1300 (hold/swap), ~1620 (list swapped), ~2100 (fly-in), end.
    let start = now_ms as u64;
    let snapshots = [80u64, 1100, 1450, 1700, 2250, 3150];
    let names = ["200", "1100", "1450", "1700", "2250", "end"];
    for (snapshot, name) in snapshots.iter().zip(names) {
        now_ms = (start + snapshot) as f64;
        let mut pixels = vec![0u32; 640 * 360];
        session.render(&mut pixels, 640, 360, now_ms);
        write_bmp(
            &out_dir.join(format!("flight-host-{name}.bmp")),
            &pixels,
            640,
            360,
        );
    }
}
