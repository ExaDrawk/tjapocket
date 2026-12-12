use std::{fs, path::Path, sync::Arc};
use tja_app::{
    session::{LaneRenderer, NOTE_SPRITE_STRIDE},
    Session,
};
use tja_skin::GameplaySpriteTexture as T;

#[test]
fn overlapping_judgements_reach_cpu_and_hardware_with_the_same_jpos_origin() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = workspace.join("app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n#JPOSSCROLL 0 40 1\n1111111111111111,\n0000,\n#END",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    assert_eq!(game.tap_at_ms(0.0, true), Some(tja_core::Judge::Perfect));
    game.report_played(8880);
    assert_eq!(game.tap_at_ms(185.0, true), Some(tja_core::Judge::Good));
    game.report_played(12000);
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(
        snapshot
            .scene
            .judge_popups
            .iter()
            .map(|popup| popup.row)
            .collect::<Vec<_>>(),
        vec![0, 1]
    );
    assert_eq!(snapshot.scene.judge_position_offset.0, 40.0);
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut expected = Vec::new();
    skin.visit_judgement_sprites(
        &snapshot.scene,
        snapshot.judge_anim,
        snapshot.scale,
        |command| {
            expected.push(command);
            true
        },
    );
    assert_eq!(expected.len(), 2);
    let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let count = game
        .write_hardware_sprites(&snapshot, &mut buffer, false, false)
        .unwrap();
    let wire = buffer[..count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .filter(|command| command[0] == T::JudgePopup as u16 as f32)
        .collect::<Vec<_>>();
    assert_eq!(wire.len(), 2);
    for (wire, expected) in wire.iter().zip(expected) {
        assert_eq!(wire[1], expected.destination.0);
        assert_eq!(wire[2], expected.destination.1);
        assert_eq!(wire[4], expected.source.1 as f32);
        assert_eq!(wire[9], expected.opacity);
        assert!(wire[1] >= skin.judge_pos.0 + 39.0);
    }
    let mut renderer = LaneRenderer::new(Some(&root));
    let mut actual = vec![0; 1280 * 720];
    renderer.render(&mut actual, 1280, 720, 0.0, &snapshot);
    let mut latest = snapshot.clone();
    Arc::make_mut(&mut latest.scene).judge_popups.remove(0);
    let mut latest_only = vec![0; actual.len()];
    renderer.render(&mut latest_only, 1280, 720, 0.0, &latest);
    assert!(
        actual
            .iter()
            .zip(&latest_only)
            .filter(|(a, b)| a != b)
            .count()
            > 20,
        "the older popup is still drawn"
    );
    let output = workspace.join("app/build/verification/judge-queue-frames");
    fs::create_dir_all(&output).unwrap();
    for (name, pixels) in [("queued", actual), ("latest-only-control", latest_only)] {
        fs::write(
            output.join(format!("{name}.argb")),
            pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
