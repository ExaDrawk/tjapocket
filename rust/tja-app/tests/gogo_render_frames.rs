use std::{fs, path::Path, sync::Arc};
use tja_app::{session::LaneRenderer, Session};

#[test]
fn gogo_cpu_and_separate_lane_keep_fire_and_splash_visible_in_the_same_order() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = workspace.join("app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n\
        #DELAY 0.1\n#GOGOEND\n0000,\n#END",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    let mut cpu = LaneRenderer::new(Some(&root));
    let mut separated = LaneRenderer::new(Some(&root));
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut ordinary = vec![0; 1280 * 720];
    let mut separate = vec![0; ordinary.len()];
    let mut without_effect = vec![0; ordinary.len()];
    let mut underlay = vec![0; ordinary.len()];
    let output = workspace.join("app/build/verification/gogo-frames");
    fs::create_dir_all(&output).unwrap();
    for time in [1, 54, 100, 449, 450] {
        game.report_played(time * 48);
        let snapshot = game.render_snapshot(1280, 720);
        assert_eq!(snapshot.scene.gogo, time < 100);
        assert_eq!(snapshot.scene.gogo_effect.unwrap().elapsed_ms, time as f64);
        cpu.render(&mut ordinary, 1280, 720, 0.0, &snapshot);
        separated.render_with_separate_dynamic_overlays(
            &mut separate,
            1280,
            720,
            0.0,
            &snapshot,
            false,
            &mut [0; 6],
        );
        let mut disabled = snapshot.clone();
        Arc::make_mut(&mut disabled.scene).gogo_effect = None;
        cpu.render(&mut without_effect, 1280, 720, 0.0, &disabled);
        // Compare where the actual GPU underlay has no pixels, including the
        // splash region. Bounds alone are insufficient: Nijiiro's lane frame
        // contains artwork outside the nominal lane rectangle.
        underlay.fill(0);
        skin.visit_lane_underlay_sprites(
            snapshot.scene.gogo,
            snapshot.gogo_elapsed_ms as f32,
            snapshot.scene.lane_flash_opacity,
            snapshot.scale,
            snapshot.course_index,
            |command| {
                skin.draw_gameplay_sprite(
                    &mut tja_render::Frame::new(&mut underlay, 1280, 720),
                    command,
                )
            },
        );
        let mut compared_effect_pixels = 0;
        for index in 0..ordinary.len() {
            if underlay[index] == 0 {
                assert!(
                    ordinary[index] == separate[index],
                    "time={time}, pixel={index}"
                );
                compared_effect_pixels += usize::from(ordinary[index] != without_effect[index]);
            }
        }
        if time == 100 {
            assert!(
                compared_effect_pixels > 1000,
                "compare visible splash pixels in both paths"
            );
            assert!(
                ordinary[400 * 1280..]
                    .iter()
                    .zip(&without_effect[400 * 1280..])
                    .filter(|(a, b)| a != b)
                    .count()
                    > 1000,
                "splash survives the GOGO end"
            );
        }
        if time == 450 {
            assert_eq!(
                ordinary, without_effect,
                "terminal splash frame is not drawn"
            );
        }
        fs::write(
            output.join(format!("gogo-{time}.argb")),
            ordinary
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
