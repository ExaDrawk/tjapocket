use std::time::Instant;
use tja_app::Session;
use tja_render::Frame;

#[test]
fn big_note_firework_raster_cost() {
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let root = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    if !root.join("GameConfig.ini").is_file() {
        eprintln!("skipped: local Open-World Memories fixture not installed");
        return;
    }
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n3000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    assert!(game.tap(true).is_some(), "fixture must hit the big note");
    game.report_played(240 * 48);
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(
        snapshot.scene.firework_flights.len(),
        1,
        "hit must start a trail"
    );
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut commands = Vec::new();
    skin.visit_fireworks(
        &snapshot.scene.firework_flights[0],
        snapshot.scale,
        &mut |command| {
            commands.push(command);
            true
        },
    );
    assert!(!commands.is_empty(), "fixture must draw smoke");
    let pixels: f32 = commands
        .iter()
        .map(|c| c.destination.2 * c.destination.3)
        .sum();
    let mut buffer = vec![0u32; 1280 * 720];
    let mut samples = Vec::with_capacity(120);
    for iteration in 0..130 {
        buffer.fill(0);
        let start = Instant::now();
        let mut frame = Frame::new(&mut buffer, 1280, 720);
        for &command in &commands {
            assert!(skin.draw_gameplay_sprite(&mut frame, command));
        }
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        if iteration >= 10 {
            samples.push(elapsed);
        }
    }
    samples.sort_by(f64::total_cmp);
    println!(
        "firework sprites={} bounding_pixels={pixels:.0} p50_ms={:.3} p95_ms={:.3}",
        commands.len(),
        samples[60],
        samples[114]
    );
}
