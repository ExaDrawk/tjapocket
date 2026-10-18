use std::path::Path;

fn main() {
    let dir = Path::new("../app/src/main/assets/skins/omo-daiko");
    assert!(dir.is_dir(), "omo-daiko skin missing: {}", dir.display());
    let game = tja_skin::GameSkin::load(dir).expect("omo-daiko GameSkin loads");
    assert_eq!((game.notes_cell_w, game.notes_cell_h), (130, 130));
    assert_eq!(game.resolution, (1280.0, 720.0));
    assert!(game.hardware_gameplay_hud_sprites_supported(), "omo-daiko HUD sheets complete");
    assert!(game.judge_meter.is_some(), "omo-daiko Judge_Meter.png");
    assert!(game.result_number.is_some(), "omo-daiko 6_Result/Number.png");
    let select = tja_skin::SelectSkin::load(dir).expect("omo-daiko SelectSkin loads");
    assert_eq!(select.resolution, (1280.0, 720.0));
    let result = tja_skin::ResultSkin::load(dir).expect("omo-daiko ResultSkin loads");
    assert_eq!((result.number.width / 11, result.number.height / 2), (32, 40));
    assert_eq!((result.score_number.width / 10, result.score_number.height), (51, 60));
    let difficulty = tja_skin::DifficultySkin::load(dir).expect("omo-daiko DifficultySkin loads");
    assert_eq!(difficulty.resolution, (1280.0, 720.0));
    let loading = tja_skin::song_loading::SongLoadingSkin::load(dir).expect("omo-daiko SongLoadingSkin loads");
    assert_eq!(loading.resolution, (1280.0, 720.0));
    let _fifo = tja_skin::song_loading::FifoStart::load(dir).expect("omo-daiko FifoStart loads");
    println!("omo-daiko skin ok: notes={}x{} res={:?}", game.notes.width, game.notes.height, game.resolution);
}
