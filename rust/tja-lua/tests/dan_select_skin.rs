//! M3 harness: the real Open-World Memories skin (read-only, from the repository's build folder) run
//! through the Lua runtime: modules are loaded like the host does, `dan_select` is activated and drawn
//! at 1920x1080. Skipped when the skin folder is not present on this machine.
//!
//! Outputs: `TJA_LUA_OUT` (a folder, default the temp folder) receives `dan_select-lua-<frame>.png`.

mod common;

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet};
use tja_lua::{Env, ModuleRegistry, World};
use tja_render::Frame;

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}
const W: usize = 1920;
const H: usize = 1080;
/// Frame of the Decide press: after the menu's fly-in (about two seconds at 60 fps).
const DECIDE_FRAME: usize = 150;

fn skin_paths() -> Option<(PathBuf, PathBuf)> {
    let root = pc_reference_dir();
    let skin = root.join("System").join("Open-World Memories");
    let global = root.join("Global");
    (skin.is_dir() && global.is_dir()).then_some((skin, global))
}

fn out_dir() -> PathBuf {
    std::env::var_os("TJA_LUA_OUT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

fn write_frame(path: &Path, pixels: &[u32]) {
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), W as u32, H as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    let mut rgba = Vec::with_capacity(W * H * 4);
    for p in pixels {
        rgba.extend_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, *p as u8, 255]);
    }
    writer.write_image_data(&rgba).unwrap();
}

#[test]
fn dan_select_runs_from_the_real_skin() {
    let Some((skin, global)) = skin_paths() else {
        eprintln!("skip: the Open-World Memories skin is not present");
        return;
    };
    let mut env = Env::new(skin.clone());
    env.global_dir = Some(global);
    env.resolution = (1920, 1080);
    // The reference captures run in Japanese (the app's UI language).
    env.lang = "ja".to_string();
    let songs_root = skin
        .parent()
        .and_then(Path::parent)
        .map(|p| p.join("Songs"));
    let config = tja_skin::SkinConfig::load(&skin).unwrap_or_default();
    let world: Rc<World> = World::new(env);
    // The host's part: the nameplate artwork and the song library the song list reads.
    tja_lua::api::nameplate::install_skin_nameplate(&world, &skin, &config);
    if let Some(songs) = songs_root.filter(|p| p.is_dir()) {
        let report = tja_library::SongIndex::scan(&songs);
        world
            .state::<tja_lua::api::songs::SongLibrary>()
            .set_index(&songs, &report);
    }
    // The capture's state: the debut title over the P1 name with the 新人 dan badge (the
    // NameplateProfile default, which pc-dan-select.png shows), Auto on (the dan run's config), and
    // the Japanese UI. An empty dan text hides the badge, which is a different save state.
    tja_skin::set_player_profile(["初心者".into(), "新人".into(), "P1".into()]);
    let config_store = world.state::<tja_lua::api::config::ConfigStore>();
    config_store.set_language("ja");
    config_store.set_auto_status(0, true);
    let registry = ModuleRegistry::new(world.clone());
    registry.loader().run_to_end();
    let notices_after_load: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();

    let stage = registry
        .stage("dan_select", false)
        .expect("dan_select is a stage of the skin");
    let mut pixels = vec![0u32; W * H];
    stage.borrow_mut().activate();
    // The host finishes song enumeration and tells every stage (`afterSongEnum`).
    registry.propagate_after_song_enum();
    // The player presses Decide on the first entry (Standard Dan Challenge) once the menu has flown in.
    let mut decide = PadSet::default();
    decide.insert(Pad::DECIDE);
    let mut exit = None;
    for frame_index in 0..DECIDE_FRAME + 210 {
        let held = if frame_index == DECIDE_FRAME {
            decide
        } else {
            PadSet::default()
        };
        world.state::<InputState>().begin_frame(InputFrame {
            held,
            ..Default::default()
        });
        world.set_time(frame_index as i64 * 16, 1.0 / 60.0);
        let mut frame = Frame::new(&mut pixels, W, H);
        let requested = world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
        if requested.is_some() {
            exit = requested;
            break;
        }
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    let state_line = stage.borrow().is_crashed();
    eprintln!("state crashed={state_line}");
    let logs = world.drain_logs();
    let path = out_dir().join("dan_select-lua-0.png");
    write_frame(&path, &pixels);
    eprintln!("load notices: {notices_after_load:#?}");
    eprintln!("notices: {notices:#?}");
    eprintln!("logs: {} lines, last: {:?}", logs.len(), logs.last());
    eprintln!(
        "crashed: {}, exit: {:?}, wrote {}",
        stage.borrow().is_crashed(),
        exit.map(|e| e.from),
        path.display()
    );
}
