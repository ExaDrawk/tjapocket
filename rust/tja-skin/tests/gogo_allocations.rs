use std::path::Path;
use tja_render::GogoEffectDraw;
#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn gogo_sprite_sampling_allocates_nothing_after_loading_actual_skin_assets() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut count = 0;
    let mut fire_count = 0;
    let mut checksum = 0.0;
    let allocated = allocations::count(|| {
        for index in 0..2000 {
            let cue = Some(GogoEffectDraw {
                elapsed_ms: (index % 465) as f64,
                animation_ms: index as f64,
                position_offset: (0.0, 0.0),
            });
            if let Some(command) = skin.gogo_fire_sprite(index % 465 < 100, cue, 0.5) {
                fire_count += 1;
                checksum += command.destination.0;
            }
            assert!(skin.visit_gogo_splash_sprites(cue, 0.5, 3, |command| {
                count += 1;
                checksum += command.destination.0 + command.rotation_degrees;
                true
            }));
        }
    });
    assert_eq!(allocated, 0);
    assert!(count > 10_000 && fire_count > 400 && checksum.is_finite());
    println!("{{\"samples\":2000,\"allocations\":{allocated},\"splash_commands\":{count},\"fire_commands\":{fire_count}}}");
}
