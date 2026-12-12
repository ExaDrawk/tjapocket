//! Host frames of the kusudama states for pocket-simple: the 0.7.0.7 script art,
//! the HUD count and the break/miss actor, each paired with the pre-fix fields
//! (no script cue, and a count hidden at zero hits).
//!
//! Writes .argb next to the other verification frames:
//! `app/build/verification/kusudama-pocket/`.
use std::path::Path;
use std::sync::Arc;

use tja_app::session::{LaneRenderer, Session};
use tja_render::{BalloonActorDraw, KusudamaDraw, RollHudDraw};

fn output(name: &str, pixels: &[u32]) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/kusudama-pocket");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join(format!("{name}.argb")),
        pixels
            .iter()
            .flat_map(|p| p.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
}

#[test]
fn kusudama_states_host_frames() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let chart = "TITLE:くす玉\nBPM:120\nCOURSE:Oni\nBALLOON:4\n#START\n90000080,\n#END\n";
    let mut session =
        Session::new_with_skin(chart, &layout, None, None, None, 0.0, Some(&root), true).unwrap();
    let mut renderer = LaneRenderer::new(Some(&root));
    session.report_played(4_800);
    let base = session.render_snapshot(1280, 720);

    let hud = |hits| RollHudDraw {
        kind: tja_core::NoteType::Kusudama,
        hits,
        total: 4,
        frame_elapsed_ms: 400.0,
        hit_elapsed_ms: 120.0,
        position_offset: (0.0, 0.0),
    };
    let actor = |phase, elapsed| BalloonActorDraw {
        kind: tja_core::NoteType::Kusudama,
        phase,
        elapsed_ms: elapsed,
        entry_elapsed_ms: 400.0,
        position_offset: (0.0, 0.0),
    };
    let cue = |note_id, now_ms, outcome| KusudamaDraw {
        note_id,
        start_time_ms: 0.0,
        now_ms,
        outcome,
    };

    // (name, roll_hud, actor, script cue). Every cue has its own note id so the
    // script resets between states (the same id would keep the previous state).
    let states = [
        (
            "appear",
            Some(hud(0)),
            Some(actor(3, 0.0)),
            Some(cue(1, 700.0, None)),
        ),
        (
            "count",
            Some(hud(2)),
            Some(actor(0, 300.0)),
            Some(cue(2, 700.0, None)),
        ),
        (
            "pop",
            None,
            Some(actor(1, 300.0)),
            Some(cue(3, 1000.0, Some((true, 700.0)))),
        ),
        (
            "miss",
            None,
            Some(actor(2, 300.0)),
            Some(cue(4, 1000.0, Some((false, 700.0)))),
        ),
    ];
    for (name, roll_hud, balloon_actor, kusudama) in states {
        for (label, old) in [("after", false), ("before", true)] {
            let mut snapshot = base.clone();
            snapshot.fifo_counter_ms = 1000.0;
            {
                let scene = Arc::make_mut(&mut snapshot.scene);
                scene.roll_hud = if old && roll_hud.is_some_and(|hud| hud.hits == 0) {
                    // The pre-fix guard `active.hits > 0` hid a kusudama before its first hit.
                    None
                } else {
                    roll_hud
                };
                scene.balloon_actor = balloon_actor;
                scene.kusudama = if old { None } else { kusudama };
            }
            let mut pixels = vec![0; 1280 * 720];
            renderer.render(&mut pixels, 1280, 720, 0.0, &snapshot);
            output(&format!("{name}-{label}"), &pixels);
        }
    }
}
