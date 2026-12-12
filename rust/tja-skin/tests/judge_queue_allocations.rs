use std::path::Path;
#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn queued_judgement_sprite_sampling_allocates_nothing() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut scene = tja_render::SceneState::empty();
    scene.judge_popups = (0..64)
        .map(|index| tja_render::JudgePopupDraw {
            row: index % 5,
            elapsed_ms: 360.0,
        })
        .collect();
    scene.judge_position_offset = (40.0, 20.0);
    let mut commands = 0;
    let mut checksum = 0.0;
    let allocated = allocations::count(|| {
        for _ in 0..1000 {
            assert!(skin.visit_judgement_sprites(&scene, None, 1.0, |command| {
                commands += 1;
                checksum += command.destination.0 + command.opacity;
                true
            }));
        }
    });
    assert_eq!(allocated, 0);
    assert_eq!(commands, 64000);
    assert!(checksum.is_finite());
    println!(
        "{{\"samples\":1000,\"popups\":64,\"commands\":{commands},\"allocations\":{allocated}}}"
    );
}
