//! Host cost of the performance-time character drawn by CharaScript: per frame, the character's VM is updated and
//! drawn once (CCharacterController.Draw -> CCharacter.GetCharacter -> CCharacterLua, 0.7.0.7). The character is an
//! old-format one (the Nijiiro 0 folder) placed in a temporary Global folder with the default CharaScript.lua;
//! the repository is not changed. A baseline stage without the character gives the stage's own cost, so the
//! delta is the CharaScript cost. Run in release: a debug build is not a timing. The Lua instruction count is not
//! measured: the sandbox has no `debug` library, so no count hook can be set. The Lua calls per frame are
//! counted instead (draw, Update, DrawAtAnchor). Skipped when the assets are not present.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use common::{logs, Tree};
use tja_lua::{StageHandle, World};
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
fn chara_src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/11_Characters/0")
}
fn chara_script_src() -> PathBuf {
    pc_reference_dir().join("CharaScript.lua")
}
const W: usize = 1920;
const H: usize = 1080;
const WARM_UP_FRAMES: usize = 60;
const FRAMES: usize = 600;

/// The stage with the character: one `Update` and one `DrawAtAnchor` per frame, the centre of the screen.
const WITH_CHARACTER: &str = r#"
local hero = CHARACTER:CreateCharacter("Nijiiro0")
hero:LoadAnimation(CHARACTER.ANIM_GAME_NORMAL)
local frames = 0
function activate() end
function draw()
    frames = frames + 1
    hero:Update(CHARACTER.ANIM_GAME_NORMAL, true)
    hero:DrawAtAnchor(960, 540, CHARACTER.ANIM_GAME_NORMAL, "center", 1.0, 1.0, 255)
    if frames % 60 == 0 then debugLog("PERF " .. frames) end
end
"#;

/// The baseline: the same stage with no character.
const BASELINE: &str = r#"
local frames = 0
function activate() end
function draw()
    frames = frames + 1
    if frames % 60 == 0 then debugLog("PERF " .. frames) end
end
"#;

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

struct Measured {
    mean: Duration,
    p95: Duration,
    max: Duration,
    non_zero: usize,
    notices: Vec<String>,
    last_report: String,
}

fn measure(world: &Rc<World>, stage: &StageHandle) -> Measured {
    stage.borrow_mut().activate();
    let mut pixels = vec![0u32; W * H];
    let mut times: Vec<Duration> = Vec::with_capacity(FRAMES);
    for index in 0..(WARM_UP_FRAMES + FRAMES) {
        world.set_time(index as i64 * 16, 1.0 / 60.0);
        pixels.fill(0);
        let started = Instant::now();
        {
            let mut frame = Frame::new(&mut pixels, W, H);
            world.scope_frame(&mut frame, || stage.borrow_mut().draw_frame());
        }
        if index >= WARM_UP_FRAMES {
            times.push(started.elapsed());
        }
    }
    let notices: Vec<String> = world
        .drain_notices()
        .into_iter()
        .map(|n| format!("{}: {}", n.script, n.message))
        .collect();
    let last_report = logs(world)
        .into_iter()
        .rev()
        .find(|l| l.starts_with("PERF "))
        .unwrap_or_default();
    let mut sorted = times.clone();
    sorted.sort();
    let total: Duration = times.iter().sum();
    Measured {
        mean: total / times.len() as u32,
        p95: sorted[sorted.len() * 95 / 100],
        max: *sorted.last().unwrap(),
        non_zero: pixels.iter().filter(|p| **p != 0).count(),
        notices,
        last_report,
    }
}

#[test]
fn chara_script_performance_frame_cost() {
    if !chara_src().is_dir() || !chara_script_src().is_file() {
        eprintln!("skip: the character or the default CharaScript.lua is not present");
        return;
    }
    let tree = Tree::new("chara-perf");
    copy_dir(
        &chara_src(),
        &tree.global().join("Characters").join("Nijiiro0"),
    );
    fs::copy(chara_script_src(), tree.global().join("CharaScript.lua")).unwrap();
    let world = tree.world();
    let with = tree.stage(&world, "perf", WITH_CHARACTER);
    let base = tree.stage(&world, "perf_base", BASELINE);

    let baseline = measure(&world, &base);
    let character = measure(&world, &with);
    eprintln!(
        "baseline stage (no character): mean {:?}, p95 {:?}, max {:?}",
        baseline.mean, baseline.p95, baseline.max
    );
    eprintln!(
        "CharaScript character: mean {:?}, p95 {:?}, max {:?}",
        character.mean, character.p95, character.max
    );
    eprintln!(
        "CharaScript delta per frame: mean {:?}, p95 {:?}, max {:?}",
        character.mean.saturating_sub(baseline.mean),
        character.p95.saturating_sub(baseline.p95),
        character.max.saturating_sub(baseline.max)
    );
    eprintln!(
        "non-zero pixels in the last frame: character {}, baseline {}",
        character.non_zero, baseline.non_zero
    );
    eprintln!(
        "Lua calls per frame: draw, Update, DrawAtAnchor (3); last report: {}",
        character.last_report
    );
    let notices: Vec<String> = baseline
        .notices
        .into_iter()
        .chain(character.notices)
        .collect();
    assert!(
        notices.iter().all(|n| !n.contains("perf")),
        "the stages raised errors: {notices:?}"
    );
}
