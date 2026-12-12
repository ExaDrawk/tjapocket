use std::path::Path;
#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn rank_popup_commands_allocate_nothing_after_loading() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro");
    if !root.is_dir() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    let mut commands = 0;
    let mut checksum = 0.0;
    let allocated = allocations::count(|| {
        for time in 0..3001 {
            assert!(
                skin.visit_score_rank_sprites(&[Some(time as f32); 7], 1.0, 3, |command| {
                    commands += 1;
                    checksum += command.destination.1 + command.opacity;
                    true
                })
            );
        }
    });
    assert_eq!(allocated, 0);
    assert_eq!(commands, 2999 * 7);
    assert!(checksum.is_finite());
    println!("{{\"samples\":3001,\"commands\":{commands},\"allocations\":{allocated}}}");
}
