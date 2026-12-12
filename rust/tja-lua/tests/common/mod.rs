//! Shared fixture for the integration tests: a temporary skin tree, stage helpers and PNG writers.
#![allow(dead_code)]

use std::fs;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tja_lua::lifecycle::Stage;
use tja_lua::{Env, StageHandle, World};

pub struct Tree {
    pub root: PathBuf,
}

impl Tree {
    pub fn new(name: &str) -> Tree {
        let root = std::env::temp_dir().join(format!("tja-lua-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("skin")).unwrap();
        fs::create_dir_all(root.join("global")).unwrap();
        Tree { root }
    }
    pub fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }
    pub fn global(&self) -> PathBuf {
        self.root.join("global")
    }
    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }
    pub fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    pub fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.global());
        World::new(env)
    }
    /// A stage `name` under `skin/Modules/Stages/<name>/Script.lua`.
    pub fn stage(&self, world: &Rc<World>, name: &str, script: &str) -> StageHandle {
        self.write(&format!("skin/Modules/Stages/{name}/Script.lua"), script);
        Stage::load(
            world,
            name,
            self.skin().join("Modules/Stages").join(name),
            false,
        )
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// `debugLog` lines with the `<Lua Log>: ` prefix removed.
pub fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|l| l.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

/// Writes an RGBA8 PNG (`rgba` is row-major, 4 bytes per pixel).
pub fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(rgba).unwrap();
}

/// 4x2 image: columns 0-1 opaque red, columns 2-3 opaque blue.
pub fn two_tone_png(path: &Path) {
    const RED: [u8; 4] = [255, 0, 0, 255];
    const BLUE: [u8; 4] = [0, 0, 255, 255];
    let mut rgba = Vec::new();
    for _row in 0..2 {
        for column in 0..4 {
            rgba.extend_from_slice(if column < 2 { &RED } else { &BLUE });
        }
    }
    write_png(path, 4, 2, &rgba);
}

pub const RED: u32 = 0xFFFF_0000;
pub const BLUE: u32 = 0xFF00_00FF;
