//! Test-only API trace of the Lua song select: with `TJA_API_TRACE=1` every engine namespace method call is
//! recorded at the API registration point (`tja_lua::api::trace`), with its arguments and result. The test walks
//! the select with the player's pads and prints the calls around the difficulty choice, to compare with the C#
//! source. Needs `TJA_OWM_CONTENT` for the OWM skin.

use std::path::PathBuf;

use tja_app::lua_select::LuaSelectScreen;
use tja_lua::api::input::Pad;
use tja_lua::api::trace;

fn run(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, ms: f64) {
    let until = *now + ms;
    while *now < until {
        screen.render(pixels, 960, 540, *now);
        *now += 16.667;
    }
}

fn press(screen: &mut LuaSelectScreen, pixels: &mut [u32], now: &mut f64, pad: Pad) {
    screen.pad(pad, true);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
    screen.pad(pad, false);
    screen.render(pixels, 960, 540, *now);
    *now += 16.667;
}

#[test]
fn api_trace_of_the_difficulty_screen() {
    if std::env::var_os("TJA_API_TRACE").is_none() {
        eprintln!("skipped: TJA_API_TRACE is not set");
        return;
    }
    let Some(root) = std::env::var_os("TJA_OWM_CONTENT") else {
        eprintln!("skipped: TJA_OWM_CONTENT is not set");
        return;
    };
    let root = PathBuf::from(root);
    let mut screen = LuaSelectScreen::open(
        &root.join("System/Open-World Memories"),
        &root.join("Global"),
        Some(&root.join("Songs")),
        "ja",
        false,
    )
    .expect("the select opens");
    let mut pixels = vec![0u32; 960 * 540];
    let mut now = 0.0;
    run(&mut screen, &mut pixels, &mut now, 1000.0);
    // open the first folder, then choose its first song
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 600.0);
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 900.0);
    for _ in 0..3 {
        press(&mut screen, &mut pixels, &mut now, Pad::RBLUE);
        run(&mut screen, &mut pixels, &mut now, 150.0);
    }
    press(&mut screen, &mut pixels, &mut now, Pad::RRED);
    run(&mut screen, &mut pixels, &mut now, 500.0);
    let trace = trace::take();
    eprintln!("traced {} calls", trace.len());
    let mut unique: Vec<String> = trace.clone();
    unique.sort();
    unique.dedup();
    for line in unique.iter().take(2000) {
        eprintln!("  {line}");
    }
    // The trace is a diagnostic, not a gate: it shows which API the select calls and what each answers.
}
