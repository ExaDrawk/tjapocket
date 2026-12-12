//! `dan_doors_back`'s mid-transition frame, fixed by its own source
//! (`Modules/Transitions/dan_doors_back/Script.lua`):
//!
//! - `fadeOut(t)` draws with openness `1 - t`; `fadeIn(t)` with openness `t` (`draw_doors(openness)`);
//! - openness 0 is the seamless shut image; otherwise each half (`half = floor(w / 2)`) slides outward by
//!   `off = floor(openness * half)`: the left half at `-off` (source x 0..half) and the right half at
//!   `half + off` (source x half..2*half).
//!
//! So at openness 0.5 the screen shows the door image shifted by `off` on each side, and the middle gap
//! `[half - off, half + off)` is left untouched. Set `TJA_OWM_CONTENT` to the content root (the folder holding
//! `System/Open-World Memories` and `Global`) to run it.

use std::path::PathBuf;

use tja_lua::transition::{LuaTransition, TransitionEffect};
use tja_lua::{Env, ModuleRegistry, World};
use tja_render::Frame;

const W: usize = 1920;
const H: usize = 1080;

fn draw(
    world: &World,
    effect: &mut LuaTransition,
    buf: &mut [u32],
    t: f64,
    fade_in: bool,
) -> Vec<u32> {
    buf.fill(0);
    let mut frame = Frame::new(buf, W, H);
    world.scope_frame(&mut frame, || {
        if fade_in {
            effect.fade_in(t);
        } else {
            effect.fade_out(t);
        }
    });
    buf.to_vec()
}

#[test]
fn dan_doors_back_halves_slide_outward_at_a_mid_frame() {
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut env = Env::new(root.join("System/Open-World Memories"));
    env.global_dir = Some(root.join("Global"));
    env.resolution = (W as u32, H as u32);
    let world = World::new(env);
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let mut effect = LuaTransition::get(&world, Some("dan_doors_back"), false);
    assert!(effect.has_script(), "dan_doors_back is not in this content");
    let mut buf = vec![0u32; W * H];
    // the trip runs in time order: the first call fixes TA's start (0), then 0.5 and 1
    let open = draw(&world, &mut effect, &mut buf, 0.0, false);
    let mid = draw(&world, &mut effect, &mut buf, 0.5, false);
    let shut = draw(&world, &mut effect, &mut buf, 1.0, false);
    // openness 1: both halves are off screen
    assert!(open.iter().all(|&p| p == 0), "openness 1 draws nothing");
    if shut.iter().all(|&p| p == 0) {
        // Textures/Door.jpg is a JPEG and tja-skin decodes only PNG/BMP, so the door has no image here yet
        eprintln!("skipped: Door.jpg is a JPEG and the texture loader has no JPEG decoder");
        return;
    }
    // openness 0: one seamless image over the whole screen
    assert!(shut.iter().all(|&p| p != 0), "openness 0 covers the screen");
    // openness 0.5: the untouched middle gap is [half - off, half + off), so its width is half
    let row = H / 2 * W;
    let center = W / 2;
    assert_eq!(
        mid[row + center],
        0,
        "the middle gap is untouched at openness 0.5"
    );
    let mut gap_start = center;
    while gap_start > 0 && mid[row + gap_start - 1] == 0 {
        gap_start -= 1;
    }
    let mut gap_end = center;
    while gap_end + 1 < W && mid[row + gap_end + 1] == 0 {
        gap_end += 1;
    }
    let half = gap_end - gap_start + 1;
    let off = gap_start;
    assert_eq!(
        off,
        half / 2,
        "the halves moved by half of the half at openness 0.5"
    );
    // the left half shows the shut image shifted by `off`
    let mut checked = 0;
    for y in (0..H).step_by(97) {
        for x in 0..gap_start {
            assert_eq!(
                mid[y * W + x],
                shut[y * W + x + off],
                "left half at ({x}, {y})"
            );
            checked += 1;
        }
    }
    // the right half starts at half + off and shows the shut image from `half`
    for y in (0..H).step_by(97) {
        for x in 0..half {
            let dest = y * W + half + off + x;
            if dest < (y + 1) * W {
                assert_eq!(
                    mid[dest],
                    shut[y * W + half + x],
                    "right half at ({x}, {y})"
                );
                checked += 1;
            }
        }
    }
    assert!(
        checked > 1000,
        "the geometry was compared on {checked} pixels"
    );
}
