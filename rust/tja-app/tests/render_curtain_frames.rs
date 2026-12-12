//! Renders the CActFIFOStart curtain (song-select fade-out and gameplay
//! fade-in) to BMP frames for visual comparison against the reference.

use std::path::Path;
use tja_skin::song_loading::{FifoStart, SongLoadingSkin, SongLoadingText};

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
    std::fs::write(path, bmp).expect("write host frame");
}

#[test]
fn render_live_menu_transition_frames_without_using_outputs_as_goldens() {
    use std::sync::{Arc, Mutex};
    use tja_app::select_session::SelectEntry;
    use tja_app::{DifficultySession, SelectSession};
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app");
    let output = base.join("build/verification/menu-frames");
    std::fs::create_dir_all(&output).unwrap();
    for (name, directory) in [
        ("simple", "src/main/assets/open-taiko"),
        ("nijiiro", "src/main/assets/skins/jpn-nijiiro"),
    ] {
        let root = base.join(directory);
        if !root.is_dir() {
            eprintln!("skip: {name} skin is not present");
            continue;
        }
        let select = Arc::new(Mutex::new(SelectSession::new(
            &root,
            vec![SelectEntry {
                metadata: Default::default(),
                title: "OpenTaiko Screen Port Check".into(),
                subtitle: String::new(),
                genre: "Namco Original".into(),
                level: 3,
                course_index: 3,
                course: "ONI".into(),
                path: "/songs/screen-check.tja".into(),
                audio: None,
                preimage: None,
                levels: [-1, -1, -1, 3, -1],
                bpms: [120; 3],
                rank_ceilings: [0; 5],
                maker: String::new(),
                dan_songs: Vec::new(),
                level_decimal: None,
                dan_tick: 0,
                dan_tick_color: Default::default(),
            }],
        )));
        let (width, height) = select.lock().unwrap().resolution();
        let mut pixels = vec![0; width * height];
        select
            .lock()
            .unwrap()
            .render(&mut pixels, width, height, 8400.0);
        let mut difficulty = DifficultySession::new_with_genre(
            &root,
            "OpenTaiko Screen Port Check".into(),
            String::new(),
            "3\t3",
            "Namco Original",
        );
        assert!(difficulty.attach_select_stage(select, 8400.0));
        for counter in [
            0.0, 700.0, 1000.0, 1127.0, 1255.0, 1382.0, 1510.0, 1575.0, 1800.0, 1935.0, 2200.0,
            2420.0,
        ] {
            difficulty.render(&mut pixels, width, height, counter);
            write_bmp(
                &output.join(format!("{name}-difficulty-{counter}.bmp")),
                &pixels,
                width,
                height,
            );
        }
    }
    std::fs::write(output.join("metadata.json"),
        "{\"role\":\"host-output-not-golden\",\"visual_pass\":false,\"select_epoch_ms\":8400,\"counter\":\"ctDifficultyIn\",\"reference_binary_equivalence_verified\":false}\n").unwrap();
}

#[test]
fn render_fifostart_curtain_frames() {
    let skin_dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !skin_dir.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let out_dir = std::env::var_os("TJA_CURTAIN_OUTPUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../app/build/verification/curtain-frames")
        });
    let _ = std::fs::create_dir_all(&out_dir);
    let mut loading = SongLoadingSkin::load(&skin_dir).expect("bundled song-loading scene");
    let fifo = FifoStart::load(&skin_dir).expect("bundled curtain assets");

    let (width, height) = (960, 540);
    let gs = width as f32 / 1920.0;
    let text = SongLoadingText {
        title: "Skin Switch Verification".into(),
        subtitle: String::new(),
    };

    // FadeOut counters over the live select/difficulty scene stand-in.
    for counter in [2580.0f64, 2830.0, 3080.0, 3330.0, 3580.0] {
        let mut pixels = vec![0u32; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut pixels, width, height);
            frame.fill(0xFF33_6699); // stand-in for the animated select scene
            loading.draw(&mut frame, gs, &text);
            fifo.draw_fade_out(&mut frame, gs, counter);
        }
        write_bmp(
            &out_dir.join(format!("curtain-out-{counter}.bmp")),
            &pixels,
            width,
            height,
        );
    }

    // FadeIn counters over the gameplay stage stand-in.
    for counter in [0.0f64, 150.0, 400.0, 550.0, 800.0] {
        let mut pixels = vec![0u32; width * height];
        {
            let mut frame = tja_render::Frame::new(&mut pixels, width, height);
            frame.fill(0xFF22_2244); // stand-in for the first gameplay frame
            fifo.draw_fade_in(&mut frame, gs, counter);
        }
        write_bmp(
            &out_dir.join(format!("curtain-in-{counter}.bmp")),
            &pixels,
            width,
            height,
        );
    }
}
