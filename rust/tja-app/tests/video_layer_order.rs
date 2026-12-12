//! The video layer is a background: the lane, notes and judge frame stay above it.
//!
//! C# draws the AVI background first (`CStagePlayDrumsScreen.cs:443-459`) and the lane after it
//! (`:503-506`), so nothing of the lane can be hidden by the picture. These tests pin that order on
//! the one composition the CPU and GPU paths share (`GameplayRenderer::render_frame`) and check that
//! the hardware sprite stream does not lose its lane or gauge commands when a video is shown.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tja_app::session::{GameplayRenderer, VideoSnapshot, NOTE_SPRITE_STRIDE};
use tja_app::Session;

const WIDTH: usize = 1280;
const HEIGHT: usize = 720;
const VIDEO_COLOR: u32 = 0xFFFF00FF;

fn skin_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple")
}

fn solid_video_frame() -> tja_video::VideoFrame {
    let (width, height) = (64usize, 36usize);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for _ in 0..width * height {
        rgba.extend_from_slice(&[0xFF, 0x00, 0xFF, 0xFF]);
    }
    tja_video::VideoFrame {
        rgba: Arc::new(rgba),
        width: width as u32,
        height: height as u32,
        timestamp_ms: 0.0,
    }
}

fn video_snapshot(lane_alpha: u8) -> VideoSnapshot {
    VideoSnapshot {
        frame: Some(solid_video_frame()),
        background: true,
        window: false,
        lane_alpha,
        layer: true,
    }
}

fn session() -> (Session, GameplayRenderer) {
    let root = skin_root();
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let chart = "TITLE:Video Layers\nSUBTITLE:video over the lane\nBPM:120\nOFFSET:0\n\
                 COURSE:Oni\nLEVEL:1\n#START\n1111,\n1111,\n1111,\n#END\n";
    let mut game =
        Session::new_with_skin(chart, &layout, None, None, None, 0.0, Some(&root), true).unwrap();
    game.set_debug_chart_ms(Some(3000.0));
    (game, GameplayRenderer::new(Some(&root)))
}

#[test]
fn a_background_video_is_behind_the_lane_the_notes_and_the_judge_frame() {
    let (mut game, mut renderer) = session();
    let snapshot = game.render_snapshot(WIDTH, HEIGHT);
    assert!(
        !snapshot.skin_notes.is_empty(),
        "the chart must have notes on screen"
    );

    let mut without = vec![0u32; WIDTH * HEIGHT];
    renderer.render(&mut without, WIDTH, HEIGHT, &snapshot);

    let mut with = snapshot.clone();
    with.video = Some(video_snapshot(100));
    let mut drawn = vec![0u32; WIDTH * HEIGHT];
    renderer.render(&mut drawn, WIDTH, HEIGHT, &with);

    // The picture is drawn: the plain background is now the video colour somewhere.
    assert!(
        drawn.contains(&VIDEO_COLOR),
        "the video picture must reach the frame"
    );

    // The lane band (below the judge line, full width): the lane, notes and judge frame are drawn
    // there. The raw video colour may only show through the lane's nBGAlpha translucency (a blend),
    // never as bare pixels.
    let lane_top = (snapshot.layout.note_y + 8.0) as usize;
    let lane_bottom =
        (snapshot.layout.note_y + snapshot.layout.note_radius - 8.0).min(HEIGHT as f32) as usize;
    let lane_left = (snapshot.layout.judge_x + 40.0) as usize;
    let lane_right = WIDTH - 40;
    let mut bare_video = 0;
    let mut total = 0;
    for y in lane_top..lane_bottom {
        for x in lane_left..lane_right {
            total += 1;
            if drawn[y * WIDTH + x] == VIDEO_COLOR {
                bare_video += 1;
            }
        }
    }
    assert!(total > 0);
    assert_eq!(bare_video, 0, "no bare video pixel inside the lane band");

    // With an opaque lane (nBGAlpha 255) the whole lane band is identical to the frame without a
    // video: the picture only replaces what is below the lane.
    let mut opaque = snapshot.clone();
    opaque.video = Some(video_snapshot(255));
    let mut opaque_drawn = vec![0u32; WIDTH * HEIGHT];
    renderer.render(&mut opaque_drawn, WIDTH, HEIGHT, &opaque);
    for y in lane_top..lane_bottom {
        for x in lane_left..lane_right {
            assert_eq!(
                opaque_drawn[y * WIDTH + x],
                without[y * WIDTH + x],
                "lane pixel ({x},{y}) differs from the frame without a video"
            );
        }
    }
}

#[test]
fn the_character_and_actor_layers_carry_no_background_video() {
    // C# draws the characters as their own transparent texture (actChara.Draw), so the layer the
    // device composites above the lane must stay transparent where there is no character. A video
    // copied into it is an opaque full-screen picture over every layer below (the reported bug).
    let (mut game, mut renderer) = session();
    let mut snapshot = game.render_snapshot(WIDTH, HEIGHT);
    snapshot.video = Some(video_snapshot(100));
    for (actors_only, characters_only) in [(false, true), (true, false)] {
        let mut pixels = vec![0u32; WIDTH * HEIGHT];
        renderer.render_background(
            &mut pixels,
            WIDTH,
            HEIGHT,
            0.0,
            &snapshot,
            actors_only,
            characters_only,
        );
        let video_pixels = pixels.iter().filter(|&&pixel| pixel == VIDEO_COLOR).count();
        assert_eq!(
            video_pixels, 0,
            "actors_only={actors_only} characters_only={characters_only}: the video must not be in an overlay layer"
        );
    }
}

#[test]
fn a_background_video_keeps_the_lane_and_gauge_in_the_sprite_stream() {
    let (mut game, _) = session();
    let snapshot = game.render_snapshot(WIDTH, HEIGHT);
    let mut without = vec![0.0f32; NOTE_SPRITE_STRIDE * 4096];
    let count_without = game
        .write_hardware_sprites(&snapshot, &mut without, false, false)
        .unwrap();
    let slots_without: Vec<u16> = without[..count_without * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .map(|command| command[0] as u16)
        .collect();

    let mut with = snapshot.clone();
    with.video = Some(video_snapshot(100));
    let mut buffer = vec![0.0f32; NOTE_SPRITE_STRIDE * 4096];
    let count_with = game
        .write_hardware_sprites(&with, &mut buffer, false, false)
        .unwrap();
    let slots_with: Vec<u16> = buffer[..count_with * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .map(|command| command[0] as u16)
        .collect();
    assert_eq!(
        slots_without, slots_with,
        "a video must not remove lane sprites"
    );
    use tja_skin::GameplaySpriteTexture as T;
    let gauge_slots = [
        T::GaugeBase as u16,
        T::GaugeFill as u16,
        T::GaugeClear as u16,
    ];
    assert!(
        slots_with.iter().any(|slot| gauge_slots.contains(slot)),
        "the gauge must be part of the stream"
    );
}
