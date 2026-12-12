use std::path::Path;
#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn score_animation_commands_allocate_nothing_and_render_all_digits() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = root.join("../../app/build/verification/score-animation-frames");
    std::fs::create_dir_all(&output).unwrap();
    for (skin_name, increment_sprites) in [("pocket-simple", 9), ("jpn-nijiiro", 8)] {
        if !root
            .join("../../app/src/main/assets/skins")
            .join(skin_name)
            .is_dir()
        {
            eprintln!("skip: {skin_name} skin is not present");
            continue;
        }
        let skin =
            tja_skin::GameSkin::load(&root.join("../../app/src/main/assets/skins").join(skin_name))
                .unwrap();
        let mut commands = 0;
        let allocated = allocations::count(|| {
            for age in 0..1000 {
                assert!(
                    skin.visit_score_sprites(12_960_000, Some(age as f32), 1.0, |_| {
                        commands += 1;
                        true
                    })
                );
                assert!(
                    skin.visit_score_add_sprites(12_960_000, age as f32, 1.0, |_| {
                        commands += 1;
                        true
                    })
                );
            }
        });
        assert_eq!(allocated, 0);
        assert_eq!(commands, 1000 * 8 + 422 * increment_sprites, "{skin_name}");
        for age in [0.0, 65.0, 143.0, 382.0, 402.0, 422.0] {
            let mut pixels = vec![0xFFEAF3F6; 640 * 360];
            let mut frame = tja_render::Frame::new(&mut pixels, 640, 360);
            skin.draw_score(&mut frame, 12_960_000, Some(age), 1.0 / 3.0);
            assert!(skin.draw_score_add(&mut frame, 12_960_000, age, 1.0 / 3.0));
            assert!(
                pixels
                    .iter()
                    .any(|p| ((p >> 16) & 255) < 100 && ((p >> 8) & 255) < 100),
                "score must visibly contrast with the skin's paper background"
            );
            std::fs::write(
                output.join(format!("{skin_name}-{age:.0}.argb")),
                pixels
                    .iter()
                    .flat_map(|p| p.to_le_bytes())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        }
        println!("{skin_name}: samples=1000 commands={commands} allocations={allocated}");
    }
}
