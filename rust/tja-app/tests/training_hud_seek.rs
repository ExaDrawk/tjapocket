use tja_app::session::Session;

#[test]
fn a_real_roll_hit_cannot_leave_its_counter_after_training_seek() {
    let mut game = Session::new(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n2000,\n5008,\n1000,\n#END",
        "training_mode=1",
        None,
        None,
        None,
        0.0,
    )
    .unwrap();
    game.training_command(0, 0.0);
    game.training_command(15, 4000.0);
    game.tap(true);
    assert!(game.render_snapshot(1280, 720).scene.roll_hud.is_some());
    for target in [0.0, 6000.0, 2000.0] {
        game.training_command(15, target);
        let scene = game.render_snapshot(1280, 720).scene;
        assert!(scene.roll_hud.is_none());
        assert!(scene.balloon_actor.is_none());
        assert!(scene.combo_balloon.is_none());
    }
}
