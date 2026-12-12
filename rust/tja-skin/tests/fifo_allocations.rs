use std::path::Path;
use tja_skin::song_loading::FifoStart;
#[path = "../../test-support/counting_allocator.rs"]
mod allocations;

#[test]
fn closing_and_opening_curtain_commands_allocate_nothing_after_skin_loading() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let fifo = FifoStart::load(&root).unwrap();
    let mut count = 0usize;
    let mut checksum = 0.0f32;
    let allocated = allocations::count(|| {
        for time in 0..1001 {
            let mut visit = |draw: tja_skin::song_loading::FifoDraw| {
                count += 1;
                checksum += draw.destination.0 + draw.opacity;
            };
            fifo.visit_fade_out_draws(2580.0 + time as f64, 0.5, &mut visit);
            fifo.visit_fade_in_draws(time as f64, 0.5, &mut visit);
        }
    });
    assert_eq!(allocated, 0);
    assert!(count > 4000 && checksum.is_finite());
}
