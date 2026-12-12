//! Parse -> incremental library -> selection -> actual number-sheet pixels.
use std::{
    fs,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tja_app::{select_session::SelectEntry, SelectSession};
use tja_library::{ScanLimits, SongIndex};

#[test]
fn scanned_bpm_range_reaches_select_pixels_without_reading_the_chart_during_render() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fixture = std::env::temp_dir().join(format!(
        "tjapocket_select_bpms_{}_{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let graphics = fixture.join("Graphics/3_SongSelect");
    fs::create_dir_all(&graphics).unwrap();
    let number_source =
        workspace.join("app/src/main/assets/open-taiko/Graphics/3_SongSelect/Bpm_Number.png");
    if !number_source.is_file() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let number = tja_skin::texture::from_file(&number_source).unwrap();
    assert_eq!(number.width % 10, 0);
    let cell_width = number.width / 10;
    let interval = cell_width + 3;
    fs::copy(&number_source, graphics.join("Bpm_Number.png")).unwrap();
    fs::copy(
        workspace
            .join("app/src/main/assets/skins/pocket-simple/Graphics/3_SongSelect/Background.png"),
        graphics.join("Background.png"),
    )
    .unwrap();
    fs::write(
        fixture.join("SkinConfig.ini"),
        format!(
            "Resolution=1280,720\nSongSelect_Bpm_Show=1\nSongSelect_Bpm_X=1000,1000,1000\n\
         SongSelect_Bpm_Y=20,120,220\nSongSelect_Bpm_Interval={interval},0\n\
         SongSelect_Bar_Count=1\nSongSelect_Bar_X=500\nSongSelect_Bar_Y=500\n"
        ),
    )
    .unwrap();
    let chart = fixture.join("metadata.tja");
    fs::write(
        &chart,
        "TITLE:BPM Range\nBPM:123.9\nCOURSE:Oni\nLEVEL:5\n#START\n\
        #BPMCHANGE 89.7\n0,\n#BPMCHANGE 456.8\n#END\n",
    )
    .unwrap();
    let first = SongIndex::scan(&fixture);
    assert_eq!(first.records.len(), 1);
    let mut index = SongIndex::default();
    index.replace_from_report(first);
    let reused = SongIndex::scan_with_previous(&fixture, Some(&index), ScanLimits::default());
    assert_eq!((reused.reused_files, reused.reparsed_files), (1, 0));
    let record = &reused.records[0];
    assert_eq!(record.bpms, [123, 89, 456]);
    let entry = SelectEntry {
        metadata: Default::default(),
        title: record.title.clone(),
        subtitle: record.subtitle.clone(),
        maker: record.maker.clone(),
        genre: record.genre.clone(),
        level: 5,
        course_index: 3,
        course: "Oni".into(),
        path: record.path.to_string_lossy().into_owned(),
        audio: None,
        preimage: None,
        levels: [-1, -1, -1, 5, -1],
        bpms: record.bpms,
        rank_ceilings: [0; 5],
        dan_songs: vec![],
        level_decimal: None,
        dan_tick: 0,
        dan_tick_color: Default::default(),
    };
    let mut select = SelectSession::new(&fixture, vec![entry]);
    assert!(select.selected_detail().unwrap().contains("123"));
    fs::remove_file(&chart).unwrap();
    let mut pixels = vec![0; 1280 * 720];
    select.render(&mut pixels, 1280, 720, 10_000.0);
    select.render(&mut pixels, 1280, 720, 11_000.0);
    let mut checked = 0;
    for (slot, value) in [123, 89, 456].iter().enumerate() {
        for (place, digit) in value.to_string().bytes().rev().enumerate() {
            for y in 0..number.height {
                for x in 0..cell_width {
                    let source = number.pixels
                        [y * number.width + usize::from(digit - b'0') * cell_width + x];
                    if source >> 24 != 255 {
                        continue;
                    }
                    let destination = (20 + slot * 100 + y) * 1280 + 1000 - place * interval + x;
                    assert_eq!(
                        pixels[destination], source,
                        "slot={slot}, place={place}, ({x},{y})"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 100);
    let output = workspace.join("app/build/verification/select-bpm-frames");
    fs::create_dir_all(&output).unwrap();
    fs::write(
        output.join("select-bpm.argb"),
        pixels
            .iter()
            .flat_map(|pixel| pixel.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    drop(select);
    for name in ["Bpm_Number.png", "Background.png"] {
        fs::remove_file(graphics.join(name)).unwrap();
    }
    fs::remove_file(fixture.join("SkinConfig.ini")).unwrap();
    fs::remove_dir(graphics).unwrap();
    fs::remove_dir(fixture.join("Graphics")).unwrap();
    fs::remove_dir(fixture).unwrap();
}
