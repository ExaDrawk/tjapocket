use std::{fs, path::Path, sync::Arc};
use tja_app::{
    session::{LaneRenderer, NOTE_SPRITE_STRIDE},
    Session,
};
use tja_skin::GameplaySpriteTexture as T;

#[test]
fn rank_popup_cpu_separate_and_hardware_paths_share_the_topmost_rank_commands() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = workspace.join("app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let layout = fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n0000,\n0000,\n0000,\n#END",
        &layout,
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    game.report_played(4800);
    let original = game.render_snapshot(1280, 720);
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut cpu = LaneRenderer::new(Some(&root));
    let mut separated = LaneRenderer::new(Some(&root));
    let mut pixels = vec![0; 1280 * 720];
    let mut control = vec![0; pixels.len()];
    let mut separate = vec![0; pixels.len()];
    let mut buffer = vec![0.0; NOTE_SPRITE_STRIDE * 2048];
    let output = workspace.join("app/build/verification/rank-popup-frames");
    fs::create_dir_all(&output).unwrap();
    for age in [127, 345, 1000, 2872, 3000] {
        let mut snapshot = original.clone();
        Arc::make_mut(&mut snapshot.scene).score_rank_elapsed_ms[6] = Some(age as f32);
        cpu.render(&mut pixels, 1280, 720, 0.0, &snapshot);
        cpu.render(&mut control, 1280, 720, 0.0, &original);
        skin.visit_score_rank_sprites(&snapshot.scene.score_rank_elapsed_ms, 1.0, 3, |command| {
            skin.draw_gameplay_sprite(
                &mut tja_render::Frame::new(&mut control, 1280, 720),
                command,
            )
        });
        assert!(
            pixels == control,
            "CPU draws rank after other lane actors at age {age}"
        );
        separated.render_with_separate_dynamic_overlays(
            &mut separate,
            1280,
            720,
            0.0,
            &snapshot,
            false,
            &mut [0; 6],
        );
        let mut separate_control = vec![0; pixels.len()];
        separated.render_with_separate_dynamic_overlays(
            &mut separate_control,
            1280,
            720,
            0.0,
            &original,
            false,
            &mut [0; 6],
        );
        assert!(
            separate == separate_control,
            "retained raster omits separately emitted popup"
        );
        for full in [false, true] {
            let count = if full {
                game.write_hardware_sprites(&snapshot, &mut buffer, false, false)
            } else {
                game.write_dynamic_overlay_sprites(&snapshot, &mut buffer)
            }
            .unwrap();
            let commands = &buffer[..count * NOTE_SPRITE_STRIDE];
            let rank = commands
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .filter(|command| command[0] == T::ScoreRankPopup as u16 as f32)
                .collect::<Vec<_>>();
            if age == 3000 {
                assert!(rank.is_empty());
                continue;
            }
            assert_eq!(rank.len(), 1);
            assert_eq!(
                (rank[0][3], rank[0][4], rank[0][5], rank[0][6]),
                (0.0, 720.0, 140.0, 120.0)
            );
            let last_actor = commands
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .rposition(|command| !(160.0..=164.0).contains(&command[0]))
                .unwrap();
            assert_eq!(
                commands[last_actor * NOTE_SPRITE_STRIDE],
                T::ScoreRankPopup as u16 as f32
            );
            if full {
                let score = commands
                    .as_chunks::<NOTE_SPRITE_STRIDE>()
                    .0
                    .iter()
                    .position(|command| command[0] == T::Score as u16 as f32)
                    .unwrap();
                assert!(score < last_actor);
            }
        }
        fs::write(
            output.join(format!("rank-{age}.argb")),
            pixels
                .iter()
                .flat_map(|pixel| pixel.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}
