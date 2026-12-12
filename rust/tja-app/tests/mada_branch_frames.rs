use std::{fs, path::Path};
use tja_app::{session::LaneRenderer, Session};

#[test]
fn mada_saitama_real_chart_previews_and_switches_routes_on_audio_time() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let fixture = workspace.join("rust/difftest/fixtures/real_mada_saitama_2000.tja");
    let Ok(bytes) = fs::read(&fixture) else {
        eprintln!("skip: real chart fixture is not present");
        return;
    };
    let chart = tja_core::decode(&bytes);
    let song = tja_core::parse(&chart, "", &Default::default(), "ja").unwrap();
    let course = song.courses.iter().find(|c| c.course.index == 3).unwrap();
    let point = &course.branch_points[1];
    let output = workspace.join("app/build/verification/pocket-simple/mada-branch");
    fs::create_dir_all(&output).unwrap();
    fs::write(
        output.join("branch-times.txt"),
        course
            .branch_points
            .iter()
            .map(|p| {
                format!(
                    "segment={} judge_ms={:.3} split_ms={:.3} condition={},{},{}\n",
                    p.segment_index,
                    p.judge_time_ms,
                    p.time_ms,
                    p.cond_type,
                    p.threshold_normal,
                    p.threshold_expert
                )
            })
            .collect::<String>(),
    )
    .unwrap();
    for name in ["jpn-nijiiro", "pocket-simple"] {
        let root = workspace.join("app/src/main/assets/skins").join(name);
        if !root.join("SkinConfig.ini").is_file() {
            continue;
        }
        let layout_path = root.join("TjaPocketGameplay.ini");
        if !layout_path.is_file() {
            continue;
        }
        let layout = fs::read_to_string(&layout_path).unwrap();
        for auto in [false, true] {
            let mut game = Session::new_with_skin_course(
                &chart,
                &layout,
                None,
                None,
                None,
                0.0,
                Some(&root),
                auto,
                Some(3),
            )
            .unwrap();
            let mut renderer = LaneRenderer::new(Some(&root));
            for (phase, t) in [
                ("preview", point.judge_time_ms - 1.0),
                ("switch", point.judge_time_ms + 80.0),
                ("settled", point.time_ms + 600.0),
            ] {
                game.report_played((t * 48.0).round() as u64);
                let snapshot = game.render_snapshot(1280, 720);
                assert!(
                    !snapshot.skin_notes.is_empty(),
                    "{name}/{auto}/{phase}: branch notes must not pop into an empty lane"
                );
                let (_, target, age) = snapshot.scene.branch.unwrap();
                let expected = if auto && phase != "preview" { 2 } else { 0 };
                assert_eq!(target, expected, "{name}/{auto}/{phase}");
                if auto && phase == "switch" {
                    assert!((age - 80.0).abs() < 1.0);
                }
                let mut pixels = vec![0; 1280 * 720];
                renderer.render(&mut pixels, 1280, 720, 0.0, &snapshot);
                fs::write(
                    output.join(format!(
                        "{name}-{}-{phase}.argb",
                        if auto { "master" } else { "normal" }
                    )),
                    pixels
                        .iter()
                        .flat_map(|p| p.to_le_bytes())
                        .collect::<Vec<_>>(),
                )
                .unwrap();
            }
        }
    }
}
