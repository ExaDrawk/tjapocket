//! Sandboxed OpenTaiko `Script.lua` bridge.
//!
//! OpenTaiko skins use a deliberately small drawing API.  The bridge keeps
//! the Lua VM isolated from the filesystem and platform APIs, then exposes
//! only immutable draw commands to the Rust renderer.  Asset resolution is
//! performed by Rust relative to the script directory, so a script cannot
//! turn a drawing call into arbitrary file access.

use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Value, VmState};
use tja_render::{font, BlendMode, Frame, Texture};
use crate::texture::normalize_opacity;

const INSTRUCTION_HOOK_INTERVAL: u32 = 1_000;
const MAX_INSTRUCTIONS: usize = 250_000;

/// The subset of OpenTaiko's `func` API used by the bundled skins.
#[derive(Clone, Debug, PartialEq)]
pub enum LuaDrawCommand {
    DrawText {
        x: f32,
        y: f32,
        text: String,
    },
    DrawNum {
        x: f32,
        y: f32,
        value: f64,
    },
    AddGraph {
        filename: String,
    },
    DrawGraph {
        x: f32,
        y: f32,
        filename: String,
    },
    DrawRectGraph {
        x: f32,
        y: f32,
        rect_x: f32,
        rect_y: f32,
        width: f32,
        height: f32,
        filename: String,
    },
    DrawGraphCenter {
        x: f32,
        y: f32,
        filename: String,
    },
    DrawGraphRectCenter {
        x: f32,
        y: f32,
        rect_x: f32,
        rect_y: f32,
        width: f32,
        height: f32,
        filename: String,
    },
    SetOpacity {
        opacity: f32,
        filename: String,
    },
    SetRotation {
        angle: f32,
        filename: String,
    },
    SetScale {
        x: f32,
        y: f32,
        filename: String,
    },
    SetColor {
        r: f32,
        g: f32,
        b: f32,
        filename: String,
    },
    SetBlendMode {
        mode: String,
        filename: String,
    },
}

/// A resolved Lua sprite draw. Keeping the path, source crop, transform, and
/// per-asset state together lets CPU and platform renderers consume the same
/// OpenTaiko command without reimplementing Script.lua semantics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuaSpriteDraw {
    pub source: (usize, usize, usize, usize),
    pub destination: (f32, f32, f32, f32),
    pub opacity: f32,
    pub tint: Option<u32>,
    pub rotation_degrees: f32,
    pub flip_x: bool,
    pub blend_mode: BlendMode,
}

pub enum ResolvedLuaDraw<'a, T = Texture> {
    Sprite {
        filename: &'a str,
        texture: &'a T,
        draw: LuaSpriteDraw,
    },
    Text {
        x: f32,
        y: f32,
        text: &'a str,
    },
    Number {
        x: f32,
        y: f32,
        value: f64,
    },
}

/// Original PNG dimensions only; GPU command generation never needs pixel storage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextureMetadata {
    pub width: usize,
    pub height: usize,
    pub solid: bool,
}

trait LuaTextureSize {
    fn dimensions(&self) -> (usize, usize);
    fn solid(&self) -> bool;
}

impl LuaTextureSize for Texture {
    fn dimensions(&self) -> (usize, usize) { (self.width, self.height) }
    fn solid(&self) -> bool { self.pixels.len() <= 4096 && self.pixels.first().is_some_and(|first| self.pixels.iter().all(|p| p == first)) }
}

impl LuaTextureSize for TextureMetadata {
    fn dimensions(&self) -> (usize, usize) { (self.width, self.height) }
    fn solid(&self) -> bool { self.solid }
}

#[derive(Debug)]
pub enum LuaScriptError {
    Io(String),
    Runtime(String),
    InvalidAssetName(String),
}

impl std::fmt::Display for LuaScriptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(value) => write!(f, "Lua script I/O: {value}"),
            Self::Runtime(value) => write!(f, "Lua script: {value}"),
            Self::InvalidAssetName(value) => write!(f, "Lua asset path rejected: {value}"),
        }
    }
}

impl std::error::Error for LuaScriptError {}

type CommandBuffer = Arc<Mutex<Vec<LuaDrawCommand>>>;

/// One loaded skin script.  A script is single-threaded by design: OpenTaiko
/// updates skin animation on the render thread, and keeping the VM local also
/// prevents accidental cross-thread access to renderer state.
pub struct LuaScript {
    lua: Lua,
    script_dir: PathBuf,
    source: Arc<str>,
    commands: CommandBuffer,
    sprite_states: std::sync::Mutex<std::collections::HashMap<String, SpriteState>>,
    missing_textures: std::sync::Mutex<std::collections::HashSet<String>>,
    instruction_count: Arc<AtomicUsize>,
    initialized: bool,
}

impl LuaScript {
    /// Load a Lua 5.4 script with only table/string/math/UTF-8 libraries.
    /// `io`, `os`, `package`, `debug`, `require`, `loadfile`, and `dofile` are
    /// intentionally unavailable.
    pub fn load(path: &Path) -> Result<Self, LuaScriptError> {
        let bytes = std::fs::read(path).map_err(|e| LuaScriptError::Io(e.to_string()))?;
        let source = tja_core::decode(&bytes);
        Self::from_source(path,&source)
    }

    pub(crate) fn reload(&self) -> Result<Self,LuaScriptError> {
        Self::from_source(&self.script_dir.join("Script.lua"),&self.source)
    }

    pub(crate) fn from_source(path: &Path, source: &str) -> Result<Self,LuaScriptError> {
        let script_dir = path
            .parent()
            .ok_or_else(|| LuaScriptError::Io("script has no parent directory".into()))?
            .to_path_buf();
        let lua = Lua::new_with(
            StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8,
            LuaOptions::default(),
        )
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        let commands = Arc::new(Mutex::new(Vec::new()));
        install_func_api(&lua, &commands, &script_dir)?;
        let blocked = lua.globals();
        for name in [
            "dofile",
            "loadfile",
            "load",
            "loadstring",
            "require",
            "print",
            "warn",
        ] {
            blocked
                .set(name, Value::Nil)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }

        let instruction_count = Arc::new(AtomicUsize::new(0));
        let hook_count = Arc::clone(&instruction_count);
        lua.set_hook(
            HookTriggers::new().every_nth_instruction(INSTRUCTION_HOOK_INTERVAL),
            move |_, _| {
                let count = hook_count
                    .fetch_add(INSTRUCTION_HOOK_INTERVAL as usize, Ordering::Relaxed)
                    + INSTRUCTION_HOOK_INTERVAL as usize;
                if count > MAX_INSTRUCTIONS {
                    Err(mlua::Error::runtime("instruction budget exceeded"))
                } else {
                    Ok(VmState::Continue)
                }
            },
        )
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

        lua.load(source)
            .set_name(path.to_string_lossy())
            .exec()
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

        Ok(Self {
            lua,
            script_dir,
            source: Arc::from(source),
            commands,
            sprite_states: std::sync::Mutex::new(std::collections::HashMap::new()),
            missing_textures: std::sync::Mutex::new(std::collections::HashSet::new()),
            instruction_count,
            initialized: false,
        })
    }

    pub fn script_dir(&self) -> &Path {
        &self.script_dir
    }

    /// Run `init` once.  Re-running a skin's init would duplicate OpenTaiko's
    /// graph registrations and can change animation state, so the guard lives
    /// here instead of in each screen.
    pub fn init(&mut self) -> Result<Vec<LuaDrawCommand>, LuaScriptError> {
        let mut commands = Vec::new();
        self.init_into(&mut commands)?;
        Ok(commands)
    }

    /// Run `init` and write commands into a caller-owned buffer. Gameplay
    /// keeps this buffer across frames so the Lua bridge does not allocate a
    /// command vector for every display refresh.
    pub fn init_into(&mut self, commands: &mut Vec<LuaDrawCommand>) -> Result<(), LuaScriptError> {
        if !self.initialized {
            self.initialized = true;
            self.call_optional("init", ())?;
        }
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn play_anime(&mut self) -> Result<Vec<LuaDrawCommand>, LuaScriptError> {
        let mut commands = Vec::new();
        self.play_anime_into(&mut commands)?;
        Ok(commands)
    }

    pub fn play_anime_into(
        &mut self,
        commands: &mut Vec<LuaDrawCommand>,
    ) -> Result<(), LuaScriptError> {
        self.call_optional("playAnime", ())?;
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn update(
        &mut self,
        delta_time_seconds: f32,
    ) -> Result<Vec<LuaDrawCommand>, LuaScriptError> {
        let mut commands = Vec::new();
        self.update_into(delta_time_seconds, &mut commands)?;
        Ok(commands)
    }

    pub fn update_into(
        &mut self,
        delta_time_seconds: f32,
        commands: &mut Vec<LuaDrawCommand>,
    ) -> Result<(), LuaScriptError> {
        self.lua
            .globals()
            .set("deltaTime", delta_time_seconds)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        self.call_optional("update", ())?;
        self.take_commands_into(commands);
        Ok(())
    }

    /// Populate the globals used by the OpenTaiko result scripts.  OpenTaiko
    /// exposes zero-based Lua arrays for player state, so preserve that shape
    /// instead of translating the script's indexing convention at each call.
    pub fn set_result_context(
        &self,
        player_count: usize,
        p1_is_blue: bool,
        is_clear: &[bool],
        gauge: &[f32],
    ) -> Result<(), LuaScriptError> {
        self.set_context(player_count, p1_is_blue, is_clear, gauge, &[])
    }

    /// Populate the globals used by OpenTaiko gameplay/background scripts.
    /// Keep the zero-based arrays used by the original Lua bridge so scripts
    /// can be copied from an OpenTaiko skin without a per-screen adapter.
    pub fn set_game_context(
        &self,
        player_count: usize,
        p1_is_blue: bool,
        is_clear: &[bool],
        gauge: &[f32],
        bpm: &[f32],
    ) -> Result<(), LuaScriptError> {
        self.set_context(player_count, p1_is_blue, is_clear, gauge, bpm)
    }

    pub fn set_gogo_state(&self, active: bool) -> Result<(), LuaScriptError> {
        let globals = self.lua.globals();
        self.context_table(&globals, "isGogo")?.set(0, active)
            .map_err(|e|LuaScriptError::Runtime(e.to_string()))
    }

    fn set_context(
        &self,
        player_count: usize,
        p1_is_blue: bool,
        is_clear: &[bool],
        gauge: &[f32],
        bpm: &[f32],
    ) -> Result<(), LuaScriptError> {
        let globals = self.lua.globals();
        globals
            .set("playerCount", player_count as i64)
            .and_then(|_| globals.set("p1IsBlue", p1_is_blue))
            .and_then(|_| globals.set("lang", "ja"))
            .and_then(|_| globals.set("simplemode", false))
            .and_then(|_| globals.set("online", false))
            .and_then(|_| globals.set("fps", 60_i64))
            .and_then(|_| globals.set("towerNightNum", 0.0_f32))
            .and_then(|_| globals.set("battleState", 0_i64))
            .and_then(|_| globals.set("battleWin", false))
            .and_then(|_| globals.set("timeStamp", -1.0_f32))
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

        let clear = self.context_table(&globals, "isClear")?;
        for (index, value) in is_clear.iter().copied().enumerate() {
            clear
                .set(index as i64, value)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        let gauge_values = self.context_table(&globals, "gauge")?;
        for (index, value) in gauge.iter().copied().enumerate() {
            gauge_values
                .set(index as i64, value)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        let bpm_values = self.context_table(&globals, "bpm")?;
        for (index, value) in bpm.iter().copied().enumerate() {
            bpm_values
                .set(index as i64, value)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        let gogo = self.context_table(&globals, "gogo")?;
        for index in 0..player_count.max(is_clear.len()).max(5) {
            gogo.set(index as i64, false)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        Ok(())
    }

    fn context_table(
        &self,
        globals: &mlua::Table,
        name: &str,
    ) -> Result<mlua::Table, LuaScriptError> {
        match globals
            .get::<Value>(name)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?
        {
            Value::Table(table) => Ok(table),
            Value::Nil => {
                let table = self
                    .lua
                    .create_table()
                    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
                globals
                    .set(name, table.clone())
                    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
                Ok(table)
            }
            value => Err(LuaScriptError::Runtime(format!(
                "OpenTaiko context {name} must be a table, got {value:?}"
            ))),
        }
    }

    pub fn draw(&mut self) -> Result<Vec<LuaDrawCommand>, LuaScriptError> {
        let mut commands = Vec::new();
        self.draw_into(&mut commands)?;
        Ok(commands)
    }

    pub fn draw_into(&mut self, commands: &mut Vec<LuaDrawCommand>) -> Result<(), LuaScriptError> {
        self.call_optional("draw", ())?;
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn frame_into(&mut self, delta_seconds: f32, commands: &mut Vec<LuaDrawCommand>) -> Result<(), LuaScriptError> {
        self.lua.globals().set("deltaTime", delta_seconds)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        self.call_optional("update", ())?;
        self.call_optional("draw", ())?;
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn kusudama_event(&mut self, result: Option<bool>) -> Result<(), LuaScriptError> {
        self.call_optional(match result { None => "kusuIn", Some(true) => "kusuBroke", Some(false) => "kusuMiss" }, ())
    }

    /// Preserve state produced by intermediate script ticks without decoding
    /// or rasterizing the frames that the display did not present.
    pub fn apply_state_commands(&self, commands: &[LuaDrawCommand], cache: &mut std::collections::HashMap<String, Texture>) -> Result<(), LuaScriptError> {
        for command in commands {
            if matches!(command, LuaDrawCommand::SetOpacity { .. } | LuaDrawCommand::SetScale { .. }
                | LuaDrawCommand::SetRotation { .. } | LuaDrawCommand::SetColor { .. } | LuaDrawCommand::SetBlendMode { .. }) {
                self.visit_resolved_draws(std::slice::from_ref(command), 1.0, cache, |_| {})?;
            }
        }
        Ok(())
    }

    pub fn has_visible_draws(&self, commands: &[LuaDrawCommand]) -> bool {
        let states = self.sprite_states.lock().unwrap_or_else(|e| e.into_inner());
        commands.iter().any(|command| match command {
            LuaDrawCommand::DrawGraph { filename, .. } | LuaDrawCommand::DrawRectGraph { filename, .. }
            | LuaDrawCommand::DrawGraphCenter { filename, .. } | LuaDrawCommand::DrawGraphRectCenter { filename, .. } => {
                let state = states.get(filename).copied().unwrap_or_default();
                state.opacity > 0.0 && state.scale.0 != 0.0 && state.scale.1 != 0.0
            }
            LuaDrawCommand::DrawText { .. } | LuaDrawCommand::DrawNum { .. } => true,
            _ => false,
        })
    }

    /// EndAnimeScript passes a zero-based player to playEndAnime/update/draw.
    /// Keep the original skin script intact instead of rewriting its API.
    pub fn begin_end_anime(&mut self, player: usize) -> Result<(), LuaScriptError> {
        self.lua
            .globals()
            .set("useExtraAnime", false)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        self.call_optional("playEndAnime", player)
    }
    pub fn skip_anime(&mut self) -> Result<(), LuaScriptError> {
        self.call_optional("skipAnime", ())
    }

    pub fn end_frame_into(
        &mut self,
        delta_seconds: f32,
        player: usize,
        commands: &mut Vec<LuaDrawCommand>,
    ) -> Result<(), LuaScriptError> {
        self.lua
            .globals()
            .set("deltaTime", delta_seconds)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        self.call_optional("update", player)?;
        self.call_optional("draw", player)?;
        self.take_commands_into(commands);
        Ok(())
    }

    fn call_optional<A: mlua::IntoLuaMulti>(
        &self,
        name: &str,
        args: A,
    ) -> Result<(), LuaScriptError> {
        self.instruction_count.store(0, Ordering::Relaxed);
        let value: Value = self
            .lua
            .globals()
            .get(name)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        if let Value::Function(function) = value {
            function
                .call::<()>(args)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        Ok(())
    }

    fn take_commands_into(&self, output: &mut Vec<LuaDrawCommand>) {
        output.clear();
        std::mem::swap(
            output,
            &mut *self.commands.lock().unwrap_or_else(|e| e.into_inner()),
        );
    }

    /// Resolve and draw the safe sprite subset. CPU and hardware renderers use
    /// the same resolved sprite representation so crop and transform rules
    /// do not diverge.
    pub fn draw_commands(
        &self,
        frame: &mut Frame,
        commands: &[LuaDrawCommand],
        scale: f32,
        cache: &mut std::collections::HashMap<String, Texture>,
    ) -> Result<(), LuaScriptError> {
        self.visit_resolved_draws(commands, scale, cache, |command| match command {
            ResolvedLuaDraw::Sprite { texture, draw, .. } => {
                draw_resolved_sprite(frame, texture, draw);
            }
            ResolvedLuaDraw::Text { x, y, text } => {
                // ScriptBG's text console is a diagnostic white font. Use
                // the dependency-free bitmap fallback when a screen has no
                // configured font.
                font::draw_text(frame, text, x, y, (2.0 * scale).max(1.0), 0xFFFF_FFFF);
            }
            ResolvedLuaDraw::Number { x, y, value } => {
                font::draw_decimal(
                    frame,
                    value.max(0.0).round() as u32,
                    x,
                    y,
                    (2.0 * scale).max(1.0),
                    0xFFFF_FFFF,
                );
            }
        })
    }

    /// Visit commands in script order after resolving texture metadata and
    /// OpenTaiko per-sprite state. Callbacks should consume each value
    /// immediately; references are borrowed from this script frame/cache.
    pub fn visit_resolved_draws(
        &self,
        commands: &[LuaDrawCommand],
        scale: f32,
        cache: &mut std::collections::HashMap<String, Texture>,
        visit: impl for<'a> FnMut(ResolvedLuaDraw<'a>),
    ) -> Result<(), LuaScriptError> {
        self.visit_draws(commands, scale, cache, |path| {
            crate::texture::from_file(path)
                .map_err(|e| LuaScriptError::Io(format!("{}: {e}", path.display())))
        }, visit)
    }

    pub(crate) fn visit_metadata_draws(
        &self,
        commands: &[LuaDrawCommand],
        scale: f32,
        cache: &mut std::collections::HashMap<String, TextureMetadata>,
        visit: impl for<'a> FnMut(ResolvedLuaDraw<'a, TextureMetadata>),
    ) -> Result<(), LuaScriptError> {
        self.visit_draws(commands, scale, cache, |path| {
            let (width, height) = crate::texture::dimensions(path)
                .map_err(|e| LuaScriptError::Io(format!("{}: {e}", path.display())))?;
            let solid = width.saturating_mul(height) <= 4096 && crate::texture::from_file(path).ok().is_some_and(|texture| texture.solid());
            Ok(TextureMetadata { width, height, solid })
        }, visit)
    }

    fn visit_draws<T: LuaTextureSize>(
        &self,
        commands: &[LuaDrawCommand],
        scale: f32,
        cache: &mut std::collections::HashMap<String, T>,
        mut load: impl FnMut(&Path) -> Result<T, LuaScriptError>,
        mut visit: impl for<'a> FnMut(ResolvedLuaDraw<'a, T>),
    ) -> Result<(), LuaScriptError> {
        let mut state = self
            .sprite_states
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        let mut missing_textures = self
            .missing_textures
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for command in commands {
            match command {
                LuaDrawCommand::AddGraph { filename } => {
                    self.load_texture(filename, cache, &mut missing_textures, &mut load)?;
                }
                LuaDrawCommand::SetOpacity { opacity, filename } => {
                    if !state.contains_key(filename) && !self.texture_state_allowed(filename, cache, &mut missing_textures)? {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().opacity =
                        normalize_opacity(*opacity);
                }
                LuaDrawCommand::SetScale { x, y, filename } => {
                    if !state.contains_key(filename) && !self.texture_state_allowed(filename, cache, &mut missing_textures)? {
                        continue;
                    }
                    let entry = state.entry(filename.clone()).or_default();
                    entry.scale = (*x, *y);
                }
                LuaDrawCommand::SetColor { r, g, b, filename } => {
                    if !state.contains_key(filename) && !self.texture_state_allowed(filename, cache, &mut missing_textures)? {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().tint = Some(rgb_tint(*r, *g, *b));
                }
                LuaDrawCommand::SetRotation { angle, filename } => {
                    if !state.contains_key(filename) && !self.texture_state_allowed(filename, cache, &mut missing_textures)? {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().rotation = *angle;
                }
                LuaDrawCommand::SetBlendMode { mode, filename } => {
                    if !state.contains_key(filename) && !self.texture_state_allowed(filename, cache, &mut missing_textures)? {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().blend_mode = blend_mode(mode);
                }
                LuaDrawCommand::DrawGraph { x, y, filename } => {
                    let Some(texture) =
                        self.load_texture(filename, cache, &mut missing_textures, &mut load)?
                    else {
                        continue;
                    };
                    if let Some(draw) = resolve_sprite(
                        texture.dimensions(),
                        state.get(filename).copied().unwrap_or_default(),
                        *x,
                        *y,
                        0,
                        0,
                        texture.dimensions().0,
                        texture.dimensions().1,
                        scale,
                        (0.0, 0.0),
                    ) {
                        visit(ResolvedLuaDraw::Sprite {
                            filename,
                            texture,
                            draw,
                        });
                    }
                }
                LuaDrawCommand::DrawRectGraph {
                    x,
                    y,
                    rect_x,
                    rect_y,
                    width,
                    height,
                    filename,
                } => {
                    let Some(texture) =
                        self.load_texture(filename, cache, &mut missing_textures, &mut load)?
                    else {
                        continue;
                    };
                    // CTexture repeats texture coordinates beyond the source,
                    // rather than clipping the requested rectangle to the PNG.
                    // Keep each emitted source rect bounded for Android Canvas.
                    let (tw, th) = texture.dimensions();
                    if tw == 0 || th == 0 || *width <= 0.0 || *height <= 0.0 { continue; }
                    let (w, h) = (*width as usize, *height as usize);
                    if w > 16384 || h > 16384 { return Err(LuaScriptError::Runtime("background rectangle too large".into())); }
                    let state = state.get(filename).copied().unwrap_or_default();
                    let (sx, sy) = (rect_x.trunc().rem_euclid(tw as f32) as usize, rect_y.trunc().rem_euclid(th as f32) as usize);
                    // A solid colour texture is equivalent to one stretched
                    // bounded sample; avoid thousands of 16px background tiles.
                    if texture.solid() && (sx + w > tw || sy + h > th) {
                        let mut stretched = state;
                        stretched.scale.0 *= w as f32 / tw as f32;
                        stretched.scale.1 *= h as f32 / th as f32;
                        if let Some(draw) = resolve_sprite((tw, th), stretched, *x, *y,
                            0, 0, tw, th, scale, (0.0, 0.0)) {
                            visit(ResolvedLuaDraw::Sprite { filename, texture, draw });
                        }
                        continue;
                    }
                    if (w / tw + 2).saturating_mul(h / th + 2) > 65536 {
                        return Err(LuaScriptError::Runtime("background repeat budget exceeded".into()));
                    }
                    let mut dy = 0;
                    while dy < h {
                        let source_y = if dy == 0 { sy } else { 0 };
                        let chunk_h = (th - source_y).min(h - dy);
                        let mut dx = 0;
                        while dx < w {
                            let source_x = if dx == 0 { sx } else { 0 };
                            let chunk_w = (tw - source_x).min(w - dx);
                            if let Some(draw) = resolve_sprite((tw, th), state,
                                x.trunc() + dx as f32 * state.scale.0,
                                y.trunc() + dy as f32 * state.scale.1,
                                source_x, source_y, chunk_w, chunk_h, scale, (0.0, 0.0)) {
                                visit(ResolvedLuaDraw::Sprite { filename, texture, draw });
                            }
                            dx += chunk_w;
                        }
                        dy += chunk_h;
                    }
                }

                LuaDrawCommand::DrawGraphCenter { x, y, filename } => {
                    let Some(texture) =
                        self.load_texture(filename, cache, &mut missing_textures, &mut load)?
                    else {
                        continue;
                    };
                    if let Some(draw) = resolve_sprite(
                        texture.dimensions(),
                        state.get(filename).copied().unwrap_or_default(),
                        *x,
                        *y,
                        0,
                        0,
                        texture.dimensions().0,
                        texture.dimensions().1,
                        scale,
                        ((texture.dimensions().0 / 2) as f32, (texture.dimensions().1 / 2) as f32),
                    ) {
                        visit(ResolvedLuaDraw::Sprite {
                            filename,
                            texture,
                            draw,
                        });
                    }
                }
                LuaDrawCommand::DrawGraphRectCenter {
                    x,
                    y,
                    rect_x,
                    rect_y,
                    width,
                    height,
                    filename,
                } => {
                    let Some(texture) =
                        self.load_texture(filename, cache, &mut missing_textures, &mut load)?
                    else {
                        continue;
                    };
                    if let Some(draw) = resolve_sprite(
                        texture.dimensions(),
                        state.get(filename).copied().unwrap_or_default(),
                        *x,
                        *y,
                        *rect_x as usize,
                        *rect_y as usize,
                        *width as usize,
                        *height as usize,
                        scale,
                        (*width / 2.0, *height / 2.0),
                    ) {
                        visit(ResolvedLuaDraw::Sprite {
                            filename,
                            texture,
                            draw,
                        });
                    }
                }
                LuaDrawCommand::DrawText { x, y, text } => {
                    visit(ResolvedLuaDraw::Text {
                        x: *x * scale,
                        y: *y * scale,
                        text,
                    });
                }
                LuaDrawCommand::DrawNum { x, y, value } => {
                    visit(ResolvedLuaDraw::Number {
                        x: *x * scale,
                        y: *y * scale,
                        value: *value,
                    });
                }
            }
        }
        Ok(())
    }

    fn load_texture<'a, T>(
        &self,
        filename: &str,
        cache: &'a mut std::collections::HashMap<String, T>,
        missing: &mut std::collections::HashSet<String>,
        load: &mut impl FnMut(&Path) -> Result<T, LuaScriptError>,
    ) -> Result<Option<&'a T>, LuaScriptError> {
        validate_asset_name(filename)?;
        if !cache.contains_key(filename) {
            let Some(path) = self.texture_asset_path(filename, missing)? else {
                return Ok(None);
            };
            let texture = load(&path)?;
            cache.insert(filename.to_string(), texture);
        }
        Ok(cache.get(filename))
    }

    fn texture_state_allowed<T>(
        &self,
        filename: &str,
        cache: &std::collections::HashMap<String, T>,
        missing: &mut std::collections::HashSet<String>,
    ) -> Result<bool, LuaScriptError> {
        validate_asset_name(filename)?;
        if cache.contains_key(filename) { return Ok(true); }
        // State changes need a valid asset, but no decoded pixel buffer.
        Ok(self.texture_asset_path(filename, missing)?.is_some())
    }

    fn texture_asset_path(
        &self,
        filename: &str,
        missing: &mut std::collections::HashSet<String>,
    ) -> Result<Option<PathBuf>, LuaScriptError> {
        validate_asset_name(filename)?;
        if missing.contains(filename) { return Ok(None); }
        let Some(path) = resolve_optional_asset_path(&self.script_dir, filename)? else {
            missing.insert(filename.to_owned());
            return Ok(None);
        };
        match std::fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {}
                Ok(_) => {
                    return Err(LuaScriptError::Io(format!(
                        "{} is not a file",
                        path.display()
                    )));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    // OpenTaiko keeps absent Script.lua textures as null entries;
                    // drawing those names is a no-op while unrelated assets remain visible.
                    missing.insert(filename.to_owned());
                    return Ok(None);
                }
                Err(error) => {
                    return Err(LuaScriptError::Io(format!("{}: {error}", path.display())));
                }
        }
        Ok(Some(path))
    }
}

#[derive(Clone, Copy, Debug)]
struct SpriteState {
    opacity: f32,
    scale: (f32, f32),
    rotation: f32,
    tint: Option<u32>,
    blend_mode: BlendMode,
}

pub(crate) fn graph_name(command: &LuaDrawCommand) -> Option<&str> {
    match command {
        LuaDrawCommand::AddGraph { filename }
        | LuaDrawCommand::DrawGraph { filename, .. }
        | LuaDrawCommand::DrawRectGraph { filename, .. }
        | LuaDrawCommand::DrawGraphCenter { filename, .. }
        | LuaDrawCommand::DrawGraphRectCenter { filename, .. }
        | LuaDrawCommand::SetOpacity { filename, .. }
        | LuaDrawCommand::SetRotation { filename, .. }
        | LuaDrawCommand::SetScale { filename, .. }
        | LuaDrawCommand::SetColor { filename, .. }
        | LuaDrawCommand::SetBlendMode { filename, .. } => Some(filename),
        LuaDrawCommand::DrawText { .. } | LuaDrawCommand::DrawNum { .. } => None,
    }
}

pub(crate) fn trim_texture_cache(
    textures: &mut std::collections::HashMap<String, Texture>,
    recent: &mut std::collections::VecDeque<String>,
    commands: &[LuaDrawCommand],
    count_limit: usize,
    byte_limit: usize,
) {
    for name in textures.keys() {
        if !recent.contains(name) { recent.push_back(name.clone()); }
    }
    for command in commands {
        if let Some(name) = graph_name(command) {
            if let Some(index) = recent.iter().position(|key| key == name) {
                let key = recent.remove(index).unwrap();
                recent.push_back(key);
            }
        }
    }
    let mut bytes: usize = textures.values().map(|t| t.pixels.len() * 4).sum();
    while textures.len() > count_limit || bytes > byte_limit {
        let Some(index) = recent.iter().position(|name| {
            !commands.iter().any(|command| graph_name(command) == Some(name.as_str()))
        }) else {
            // Required images may exceed the budget; only inactive images can be evicted.
            break;
        };
        let name = recent.remove(index).unwrap();
        if let Some(texture) = textures.remove(&name) { bytes -= texture.pixels.len() * 4; }
    }
}

impl Default for SpriteState {
    fn default() -> Self {
        Self {
            opacity: 1.0,
            scale: (1.0, 1.0),
            rotation: 0.0,
            tint: None,
            blend_mode: BlendMode::Normal,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn resolve_sprite(
    dimensions: (usize, usize),
    state: SpriteState,
    x: f32,
    y: f32,
    sx: usize,
    sy: usize,
    sw: usize,
    sh: usize,
    scale: f32,
    anchor: (f32, f32),
) -> Option<LuaSpriteDraw> {
    let sx = sx.min(dimensions.0);
    let sy = sy.min(dimensions.1);
    let sw = sw.min(dimensions.0.saturating_sub(sx));
    let sh = sh.min(dimensions.1.saturating_sub(sy));
    let dw = sw as f32 * state.scale.0 * scale;
    let dh = sh as f32 * state.scale.1 * scale;
    if sw == 0 || sh == 0 || !x.is_finite() || !y.is_finite() || !dw.is_finite() || !dh.is_finite()
        || dw == 0.0 || dh == 0.0 || !state.rotation.is_finite() || scale <= 0.0
    {
        return None;
    }
    // ScriptBG casts the requested point to int before CTexture applies its
    // scaled anchor. Whole-image halves use integer division; rect halves use float.
    let draw_x = (x.trunc() - anchor.0 * state.scale.0) * scale;
    let draw_y = (y.trunc() - anchor.1 * state.scale.1) * scale;
    if !draw_x.is_finite() || !draw_y.is_finite()
        || !(draw_x + dw).is_finite() || !(draw_y + dh).is_finite() {
        return None;
    }
    Some(LuaSpriteDraw {
        source: (sx, sy, sw, sh),
        // Keep the signed quad's centre while expressing it as positive-size
        // geometry. A local vertical flip equals a 180-degree turn plus an
        // opposite horizontal flip, which both render backends can represent.
        destination: (draw_x + dw.min(0.0), draw_y + dh.min(0.0), dw.abs(), dh.abs()),
        opacity: state.opacity,
        tint: state.tint,
        // CTexture rotates in an upward-positive GL space. Frame/Canvas use
        // downward-positive screen coordinates, so the angle changes sign.
        rotation_degrees: -state.rotation + if dh < 0.0 { 180.0 } else { 0.0 },
        flip_x: (dw < 0.0) != (dh < 0.0),
        blend_mode: state.blend_mode,
    })
}

fn draw_resolved_sprite(frame: &mut Frame, texture: &Texture, draw: LuaSpriteDraw) {
    let (sx, sy, sw, sh) = draw.source;
    let (x, y, width, height) = draw.destination;
    if draw.flip_x || draw.rotation_degrees.abs() > f32::EPSILON {
        texture.blit_rotated_with_opacity_tint_blend_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            x + width / 2.0,
            y + height / 2.0,
            width,
            height,
            draw.rotation_degrees,
            draw.opacity,
            draw.tint,
            draw.blend_mode,
            draw.flip_x,
        );
    } else {
        texture.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            x,
            y,
            width,
            height,
            draw.opacity,
            draw.tint,
            draw.blend_mode,
        );
    }
}

fn blend_mode(value: &str) -> BlendMode {
    match value {
        "Add" => BlendMode::Add,
        "Multi" => BlendMode::Multi,
        "Sub" => BlendMode::Sub,
        "Screen" => BlendMode::Screen,
        _ => BlendMode::Normal,
    }
}

fn rgb_tint(r: f32, g: f32, b: f32) -> u32 {
    // OpenTaiko scripts use both normalized (0..1) and byte (0..255) color
    // values across versions.  Preserve both conventions at the API edge.
    let to_byte = |value: f32| {
        if !value.is_finite() {
            return 0;
        }
        let value = if value.abs() <= 1.0 {
            value * 255.0
        } else {
            value
        };
        value.clamp(0.0, 255.0).round() as u32
    };
    0xFF00_0000 | (to_byte(r) << 16) | (to_byte(g) << 8) | to_byte(b)
}

fn validate_asset_name(filename: &str) -> Result<(), LuaScriptError> {
    let path = Path::new(filename);
    if filename.is_empty()
        || filename.contains('\0')
        || path.is_absolute()
        || filename.starts_with('\\')
        || filename.starts_with('/')
        || filename.contains(':')
        || filename.split(['/', '\\']).any(|part| part == "..")
    {
        return Err(LuaScriptError::InvalidAssetName(filename.to_string()));
    }
    Ok(())
}

pub(crate) fn resolve_asset_path(root: &Path, filename: &str) -> Result<PathBuf, LuaScriptError> {
    resolve_optional_asset_path(root, filename)?
        .ok_or_else(|| LuaScriptError::Io(format!("asset not found: {filename}")))
}

fn resolve_optional_asset_path(
    root: &Path,
    filename: &str,
) -> Result<Option<PathBuf>, LuaScriptError> {
    validate_asset_name(filename)?;
    let root =
        std::fs::canonicalize(root).map_err(|error| LuaScriptError::Io(error.to_string()))?;
    // ScriptBG replaces both slash forms. Android's Path does not interpret
    // backslashes as separators, so normalize after validating both forms.
    let relative = if filename.contains('\\') { std::borrow::Cow::Owned(filename.replace('\\', "/")) }
        else { std::borrow::Cow::Borrowed(filename) };
    match std::fs::canonicalize(root.join(relative.as_ref())) {
        Ok(path) if path.starts_with(&root) => Ok(Some(path)),
        Ok(_) => Err(LuaScriptError::InvalidAssetName(filename.to_string())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(LuaScriptError::Io(error.to_string())),
    }
}

fn install_func_api(
    lua: &Lua,
    commands: &CommandBuffer,
    script_dir: &Path,
) -> Result<(), LuaScriptError> {
    let func = lua
        .create_table()
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    macro_rules! command {
        ($name:literal, $value:expr) => {
            let command_buffer = Arc::clone(commands);
            func.set(
                $name,
                lua.create_function(move |_, args| -> mlua::Result<()> {
                    let command: LuaDrawCommand = $value(args)?;
                    command_buffer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(command);
                    Ok(())
                })
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?,
            )
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        };
    }
    command!("AddGraph", |(_this, filename): (mlua::Table, String)| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::AddGraph { filename })
    });
    command!("DrawText", |(_this, x, y, text): (
        mlua::Table,
        f32,
        f32,
        String
    )| Ok::<LuaDrawCommand, mlua::Error>(
        LuaDrawCommand::DrawText { x, y, text }
    ));
    command!("DrawNum", |(_this, x, y, value): (
        mlua::Table,
        f32,
        f32,
        f64
    )| Ok::<LuaDrawCommand, mlua::Error>(
        LuaDrawCommand::DrawNum { x, y, value }
    ));

    // One immutable geometry entry per graph, shared by width/height calls.
    // Skin callbacks can query these every frame without reopening PNG files.
    let sizes = Arc::new(Mutex::new(std::collections::HashMap::<String, (f32, f32)>::new()));
    for (name, axis) in [("GetTextureWidth", 0), ("GetTextureHeight", 1)] {
        let root = script_dir.to_path_buf();
        let sizes = Arc::clone(&sizes);
        func.set(name, lua.create_function(move |_, (_this, filename): (mlua::Table, String)| {
            validate_asset_name(&filename).map_err(mlua::Error::external)?;
            let mut cache = sizes.lock().unwrap_or_else(|error| error.into_inner());
            let size = if let Some(&size) = cache.get(&filename) { size } else {
                let size = match resolve_asset_path(&root, &filename) {
                    Ok(path) => crate::texture::dimensions(&path)
                        .map(|(width, height)| (width as f32, height as f32))
                        .unwrap_or((-1.0, -1.0)),
                    Err(LuaScriptError::Io(_)) => (-1.0, -1.0),
                    Err(error) => return Err(mlua::Error::external(error)),
                };
                cache.insert(filename, size);
                size
            };
            Ok::<f32, mlua::Error>(if axis == 0 { size.0 } else { size.1 })
        }).map_err(|e| LuaScriptError::Runtime(e.to_string()))?)
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    }

    command!("DrawGraph", |(_this, x, y, filename): (
        mlua::Table,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::DrawGraph { x, y, filename })
    });
    command!("DrawRectGraph", |(
        _this,
        x,
        y,
        rect_x,
        rect_y,
        width,
        height,
        filename,
    ): (
        mlua::Table,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::DrawRectGraph {
            x,
            y,
            rect_x,
            rect_y,
            width,
            height,
            filename,
        })
    });
    command!("DrawGraphCenter", |(_this, x, y, filename): (
        mlua::Table,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::DrawGraphCenter { x, y, filename })
    });
    command!("DrawGraphRectCenter", |(
        _this,
        x,
        y,
        rect_x,
        rect_y,
        width,
        height,
        filename,
    ): (
        mlua::Table,
        f32,
        f32,
        f32,
        f32,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::DrawGraphRectCenter {
            x,
            y,
            rect_x,
            rect_y,
            width,
            height,
            filename,
        })
    });
    command!("SetOpacity", |(_this, opacity, filename): (
        mlua::Table,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::SetOpacity { opacity, filename })
    });
    command!("SetRotation", |(_this, angle, filename): (
        mlua::Table,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::SetRotation { angle, filename })
    });
    command!("SetScale", |(_this, x, y, filename): (
        mlua::Table,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::SetScale { x, y, filename })
    });
    command!("SetColor", |(_this, r, g, b, filename): (
        mlua::Table,
        f32,
        f32,
        f32,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::SetColor { r, g, b, filename })
    });
    command!("SetBlendMode", |(_this, mode, filename): (
        mlua::Table,
        String,
        String
    )| {
        validate_asset_name(&filename).map_err(mlua::Error::external)?;
        Ok::<LuaDrawCommand, mlua::Error>(LuaDrawCommand::SetBlendMode { mode, filename })
    });
    lua.globals()
        .set("func", func)
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_open_taiko_scripts_execute_without_unsafe_libraries() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko/Graphics/3_SongSelect");
        let scripts = [
            root.join("AIBattle/Script.lua"),
            root.join("Difficulty_Select/ExToExtra/0/Script.lua"),
            root.join("Difficulty_Select/ExtraToEx/0/Script.lua"),
        ];
        for path in scripts {
            let mut script = LuaScript::load(&path).expect("bundled script loads");
            script.init().expect("init");
            script.update(1.0 / 60.0).expect("update");
            let commands = script.draw().expect("draw");
            assert!(
                !commands.is_empty(),
                "{} emitted no commands",
                path.display()
            );
        }
    }

    #[test]
    fn open_taiko_game_script_context_matches_table_globals() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../OpenTaiko/OpenTaiko/System/Open-World Memories/Graphics/5_Game/3_Mob/0/Script.lua",
        );
        let mut script = LuaScript::load(&path).expect("bundled mob script loads");
        script
            .set_game_context(1, false, &[false], &[42.0], &[120.0])
            .expect("game context");
        script.init().expect("init calls GetTextureHeight");
        script.update(1.0 / 60.0).expect("update uses bpm[0]");
        script.draw().expect("draw");
    }

    #[test]
    fn legacy_lower_background_waits_for_clear_and_preserves_200ms_fade() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/5_Background/Normal/Down/0/Script.lua");
        let mut script = LuaScript::load(&path).unwrap();
        script
            .set_game_context(1, false, &[false], &[79.0], &[120.0])
            .unwrap();
        script.init().unwrap();
        script.update(0.5).unwrap();
        let before = script.draw().unwrap();
        assert!(!before.iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Down_Scroll.png")));
        script
            .set_game_context(1, false, &[true], &[80.0], &[120.0])
            .unwrap();
        script.update(0.0).unwrap();
        let entry = script.draw().unwrap();
        assert!(entry.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 0.0 && filename == "Down_Scroll.png")));
        script.update(0.1).unwrap();
        let half = script.draw().unwrap();
        assert!(half.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 127.0 && filename == "Down_Scroll.png")));
        script.update(0.1).unwrap();
        let end = script.draw().unwrap();
        assert!(end.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 255.0 && filename == "Down_Scroll.png")));
        script
            .set_game_context(1, false, &[false], &[60.0], &[120.0])
            .unwrap();
        script.update(0.1).unwrap();
        assert!(script.draw().unwrap().iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Down_Scroll.png")));
    }

    #[test]
    fn missing_script_graphs_are_cached_noops_like_opentaiko() {
        let dir = std::env::temp_dir().join(format!(
            "tjaskin_lua_missing_graph_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let png = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/open-taiko/Graphics/5_Game/6_Taiko/Don.png");
        std::fs::copy(png, dir.join("present.png")).unwrap();
        let script_path = dir.join("Script.lua");
        std::fs::write(
            &script_path,
            "function init() func:AddGraph('present.png'); func:AddGraph('optional.png') end\n\
             function draw() func:DrawGraph(0, 0, 'present.png'); func:SetOpacity(128, 'optional.png'); func:DrawGraph(1, 0, 'optional.png') end\n",
        )
        .unwrap();
        let mut script = LuaScript::load(&script_path).unwrap();
        script.init().unwrap();
        let commands = script.draw().unwrap();
        let mut textures = std::collections::HashMap::new();
        let mut visible_graphs = Vec::new();
        script
            .visit_resolved_draws(&commands, 1.0, &mut textures, |draw| {
                if let ResolvedLuaDraw::Sprite { filename, .. } = draw {
                    visible_graphs.push(filename.to_owned());
                }
            })
            .unwrap();
        assert_eq!(visible_graphs, ["present.png"]);
        assert!(script
            .missing_textures
            .lock()
            .unwrap()
            .contains("optional.png"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn nijiiro_result_mountain_and_clouds_use_original_assets_and_skip_clock() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/6_Result/Script.lua");
        let mut script = LuaScript::load(&path).unwrap();
        script
            .set_result_context(1, false, &[false], &[40.0])
            .unwrap();
        script.init().unwrap();
        script.update(2.0).unwrap();
        let commands = script.draw().unwrap();
        assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Background_Mountain_0.png")));
        assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 0.0 && filename == "Background_1.png")));
        script
            .set_result_context(1, false, &[true], &[100.0])
            .unwrap();
        script.skip_anime().unwrap();
        script.update(0.1).unwrap();
        let commands = script.draw().unwrap();
        assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 255.0 && filename == "Background_1.png")));
        let mut textures = std::collections::HashMap::new();
        let mut pixels = vec![0; 1280 * 720];
        let mut frame = tja_render::Frame::new(&mut pixels, 1280, 720);
        script
            .draw_commands(&mut frame, &commands, 1.0, &mut textures)
            .unwrap();
        assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
    }

    #[test]
    fn open_taiko_set_blend_mode_is_captured() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../OpenTaiko/OpenTaiko/System/Open-World Memories/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
        );
        let mut script = LuaScript::load(&path).expect("bundled kusudama script loads");
        let init = script.init().expect("init");
        assert!(init.iter().any(|command| {
            matches!(
                command,
                LuaDrawCommand::SetBlendMode { mode, filename }
                    if mode == "Add" && filename == "Effect_0.png"
            )
        }));
        script.update(1.0 / 60.0).expect("update");
        script.draw().expect("draw");
    }

    #[test]
    fn sandbox_rejects_filesystem_and_path_escape() {
        let dir = std::env::temp_dir().join(format!("tjaskin_lua_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Script.lua");
        std::fs::write(&path, "func:AddGraph('../outside.png')").unwrap();
        let error = match LuaScript::load(&path) {
            Ok(_) => panic!("path escape was accepted"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("asset path rejected"));

        std::fs::write(&path, "dofile('outside.lua')").unwrap();
        let error = match LuaScript::load(&path) {
            Ok(_) => panic!("dofile was accepted"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("attempt to call a nil value"));
    }

    #[test]
    fn portable_asset_paths_accept_legacy_separators_without_relaxing_the_sandbox() {
        let dir=std::env::temp_dir().join(format!("lua-portable-path-{}",std::process::id()));
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::write(dir.join("folder/asset.png"),b"path fixture").unwrap();
        assert_eq!(resolve_asset_path(&dir,"folder/asset.png").unwrap(),resolve_asset_path(&dir,r"folder\asset.png").unwrap());
        for name in [r"..\asset.png",r"folder\..\asset.png",r"\asset.png","../asset.png","/asset.png","C:asset.png"] {
            assert!(matches!(resolve_optional_asset_path(&dir,name),Err(LuaScriptError::InvalidAssetName(_))),"{name}");
        }
    }

    #[test]
    fn instruction_budget_stops_infinite_scripts() {
        let dir = std::env::temp_dir().join(format!("tjaskin_lua_loop_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Script.lua");
        std::fs::write(&path, "function update() while true do end end").unwrap();
        let mut script = LuaScript::load(&path).unwrap();
        script.init().unwrap();
        let error = script.update(0.016).unwrap_err();
        assert!(error.to_string().contains("instruction budget"));
    }

    #[test]
    fn lua_colors_accept_normalized_and_byte_values() {
        assert_eq!(rgb_tint(1.0, 0.5, 0.0), 0xFFFF_8000);
        assert_eq!(rgb_tint(255.0, 128.0, 0.0), 0xFFFF_8000);
    }

    #[test]
    fn background_rectangles_repeat_source_pixels_instead_of_disappearing() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua");
        let script = LuaScript::load(&path).unwrap();
        let colours = vec![0xFFFF0000,0xFF00FF00,0xFF0000FF,0xFFFFFFFF];
        let mut cache = std::collections::HashMap::from([("a.png".into(),Texture::from_argb(2,2,colours.clone()))]);
        let commands = [LuaDrawCommand::DrawRectGraph { x:0.0,y:0.0,rect_x:1.0,rect_y:1.0,width:5.0,height:3.0,filename:"a.png".into() }];
        let mut pixels = vec![0;15];
        script.draw_commands(&mut Frame::new(&mut pixels,5,3),&commands,1.0,&mut cache).unwrap();
        for y in 0..3 { for x in 0..5 { assert_eq!(pixels[y*5+x],colours[((y+1)%2)*2+(x+1)%2]); } }
        let mut cache = std::collections::HashMap::from([("a.png".into(),Texture::solid(16,16,0xFFFF7898))]);
        let commands = [LuaDrawCommand::DrawRectGraph { x:0.0,y:0.0,rect_x:0.0,rect_y:0.0,width:1920.0,height:288.0,filename:"a.png".into() }];
        let mut count = 0;
        script.visit_resolved_draws(&commands,1.0,&mut cache,|resolved| {
            if let ResolvedLuaDraw::Sprite { draw,.. } = resolved {
                count+=1;
                assert_eq!(draw.destination,(0.0,0.0,1920.0,288.0));
                assert_eq!(draw.source,(0,0,16,16));
            }
        }).unwrap();
        assert_eq!(count,1,"solid OpenTaiko upper background fits in one hardware command");
    }

    #[test]
    fn scaled_center_anchors_and_script_integer_coordinates_match_ctexture() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua");
        let script = LuaScript::load(&path).unwrap();
        let mut cache = std::collections::HashMap::from([("a.png".to_owned(), Texture::solid(5,3,0xFFFFFFFF))]);
        let commands = [
            LuaDrawCommand::SetScale { x:2.0,y:3.0,filename:"a.png".into() },
            LuaDrawCommand::DrawGraphCenter { x:10.9,y:13.9,filename:"a.png".into() },
            LuaDrawCommand::DrawGraphRectCenter { x:10.9,y:13.9,rect_x:1.0,rect_y:1.0,width:3.0,height:1.0,filename:"a.png".into() },
            LuaDrawCommand::DrawGraph { x:-3.9,y:-4.9,filename:"a.png".into() },
            LuaDrawCommand::DrawRectGraph { x:3.9,y:4.9,rect_x:1.0,rect_y:1.0,width:3.0,height:1.0,filename:"a.png".into() },
        ];
        let mut draws=Vec::new();
        script.visit_resolved_draws(&commands,1.5,&mut cache,|command| {
            if let ResolvedLuaDraw::Sprite { draw,.. }=command { draws.push(draw); }
        }).unwrap();
        assert_eq!(draws[0].destination,(9.0,15.0,15.0,13.5),"whole-image integer half then scale");
        assert_eq!(draws[1].destination,(10.5,17.25,9.0,4.5),"rect uses floating half then scale");
        assert_eq!(draws[1].source,(1,1,3,1));
        assert_eq!(draws[2].destination,(-4.5,-6.0,15.0,13.5),"truncate negative coordinates toward zero");
        assert_eq!(draws[3].destination,(4.5,6.0,9.0,4.5));
        let mut metadata = std::collections::HashMap::from([("a.png".to_owned(), TextureMetadata { width: 5, height: 3, solid: true })]);
        let mut gpu_draws = Vec::new();
        script.visit_metadata_draws(&commands, 1.5, &mut metadata, |command| {
            if let ResolvedLuaDraw::Sprite { draw, .. } = command { gpu_draws.push(draw); }
        }).unwrap();
        assert_eq!(gpu_draws, draws, "GPU metadata and CPU pixels must share every transform");
        let mut pixels=vec![0;32*32];
        script.draw_commands(&mut Frame::new(&mut pixels,32,32),&commands[..2],1.0,&mut cache).unwrap();
        assert_eq!(pixels[10*32+6],0xFFFFFFFF);
        assert_eq!(pixels[9*32+6],0);
        assert_eq!(pixels[10*32+5],0);
    }

    #[test]
    fn lua_rotation_matches_ctexture_screen_direction_in_cpu_and_gpu_commands() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua");
        let script = LuaScript::load(&path).unwrap();
        // A different colour in each corner makes the rotation direction observable.
        let texture = Texture::from_argb(2, 2, vec![0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF]);
        let mut cache = std::collections::HashMap::from([("a.png".to_owned(), texture)]);
        let mut metadata = std::collections::HashMap::from([("a.png".to_owned(), TextureMetadata { width: 2, height: 2, solid: true })]);
        for (angle, corners) in [
            (90.0, [0xFF00FF00, 0xFFFFFFFF, 0xFFFF0000, 0xFF0000FF]),
            (-90.0, [0xFF0000FF, 0xFFFF0000, 0xFFFFFFFF, 0xFF00FF00]),
        ] {
            let commands = [
                LuaDrawCommand::SetRotation { angle, filename: "a.png".into() },
                LuaDrawCommand::DrawGraph { x: 3.0, y: 3.0, filename: "a.png".into() },
            ];
            let mut cpu = Vec::new();
            script.visit_resolved_draws(&commands, 1.0, &mut cache, |command| {
                if let ResolvedLuaDraw::Sprite { draw, .. } = command { cpu.push(draw); }
            }).unwrap();
            let mut gpu = Vec::new();
            script.visit_metadata_draws(&commands, 1.0, &mut metadata, |command| {
                if let ResolvedLuaDraw::Sprite { draw, .. } = command { gpu.push(draw); }
            }).unwrap();
            assert_eq!(cpu, gpu);
            assert_eq!(gpu[0].rotation_degrees, -angle);
            let mut pixels = vec![0; 8 * 8];
            script.draw_commands(&mut Frame::new(&mut pixels, 8, 8), &commands, 1.0, &mut cache).unwrap();
            assert_eq!([pixels[3 * 8 + 3], pixels[3 * 8 + 4], pixels[4 * 8 + 3], pixels[4 * 8 + 4]], corners, "Lua angle {angle}");
        }
    }

    #[test]
    fn signed_lua_scales_match_the_source_quad_for_all_draw_anchors_and_rotation() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua");
        let script = LuaScript::load(&path).unwrap();
        let texture = Texture::from_argb(3, 3, (1..=9).map(|value| 0xFF000000 | value * 0x00170B05).collect());
        let mut cache = std::collections::HashMap::from([("a.png".to_owned(), texture.clone())]);
        let mut metadata = std::collections::HashMap::from([("a.png".to_owned(), TextureMetadata { width: 3, height: 3, solid: true })]);
        for (scale_x, scale_y) in [(2.0, 4.0), (-2.0, 4.0), (2.0, -4.0), (-2.0, -4.0)] {
            for angle in [0.0f32, 90.0, 37.0] {
                for api in 0..4 {
                    let crop = api >= 2;
                    let centered = api % 2 == 1;
                    let draw = match api {
                        0 => LuaDrawCommand::DrawGraph { x:16.9,y:16.9,filename:"a.png".into() },
                        1 => LuaDrawCommand::DrawGraphCenter { x:16.9,y:16.9,filename:"a.png".into() },
                        2 => LuaDrawCommand::DrawRectGraph { x:16.9,y:16.9,rect_x:1.0,rect_y:1.0,width:2.0,height:2.0,filename:"a.png".into() },
                        _ => LuaDrawCommand::DrawGraphRectCenter { x:16.9,y:16.9,rect_x:1.0,rect_y:1.0,width:2.0,height:2.0,filename:"a.png".into() },
                    };
                    let commands = [
                        LuaDrawCommand::SetScale { x:scale_x,y:scale_y,filename:"a.png".into() },
                        LuaDrawCommand::SetRotation { angle,filename:"a.png".into() }, draw,
                    ];
                    let mut cpu = Vec::new();
                    let mut gpu = Vec::new();
                    script.visit_resolved_draws(&commands,1.0,&mut cache,|resolved| {
                        if let ResolvedLuaDraw::Sprite { draw,.. }=resolved { cpu.push(draw); }
                    }).unwrap();
                    script.visit_metadata_draws(&commands,1.0,&mut metadata,|resolved| {
                        if let ResolvedLuaDraw::Sprite { draw,.. }=resolved { gpu.push(draw); }
                    }).unwrap();
                    assert_eq!(cpu,gpu);
                    assert!(gpu[0].destination.2 > 0.0 && gpu[0].destination.3 > 0.0);
                    let mut actual=vec![0;32*32];
                    script.draw_commands(&mut Frame::new(&mut actual,32,32),&commands,1.0,&mut cache).unwrap();
                    // Independent inverse of CTexture's signed S * R matrix,
                    // after converting upward-positive GL Y to screen Y.
                    let side=if crop {2}else{3};
                    let start=if crop {1}else{0};
                    let half=if centered {1.0}else{0.0};
                    let signed_w=side as f32*scale_x;
                    let signed_h=side as f32*scale_y;
                    let center_x=16.0-half*scale_x+signed_w/2.0;
                    let center_y=16.0-half*scale_y+signed_h/2.0;
                    let (sin,cos)=angle.to_radians().sin_cos();
                    let mut expected=vec![0;32*32];
                    for y in 0..32 { for x in 0..32 {
                        let dx=x as f32+0.5-center_x;
                        let dy=y as f32+0.5-center_y;
                        let u=(cos*dx-sin*dy)/signed_w+0.5;
                        let v=(sin*dx+cos*dy)/signed_h+0.5;
                        if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                            let sx=start+(u*side as f32) as usize;
                            let sy=start+(v*side as f32) as usize;
                            expected[y*32+x]=texture.pixels[sy*3+sx];
                        }
                    }}
                    assert!(actual==expected,"scale=({scale_x},{scale_y}) angle={angle} API={api}");
                }
            }
        }
    }

    #[test]
    fn zero_and_nonfinite_lua_transforms_emit_no_pixels_or_gpu_commands() {
        for (x,y,angle) in [(0.0,1.0,0.0),(1.0,0.0,0.0),(f32::NAN,1.0,0.0),(1.0,f32::INFINITY,0.0),(1.0,1.0,f32::NAN)] {
            let state=super::SpriteState { scale:(x,y),rotation:angle,..Default::default() };
            assert!(super::resolve_sprite((2,2),state,0.0,0.0,0,0,2,2,1.0,(0.0,0.0)).is_none());
        }
    }

    #[test]
    fn texture_size_queries_read_headers_once_without_decoding_pixels() {
        let dir = std::env::temp_dir().join(format!("lua-header-query-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/pocket-simple/Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png");
        let bytes = std::fs::read(source).unwrap();
        let idat = bytes.windows(4).position(|value| value == b"IDAT").unwrap();
        let path = dir.join("header.png");
        // A valid IHDR followed by an incomplete IDAT cannot decode pixels.
        std::fs::write(&path, &bytes[..idat+4]).unwrap();
        assert!(crate::texture::from_file(&path).is_err());
        let size = crate::texture::dimensions(&path).unwrap();
        std::fs::write(dir.join("Script.lua"), format!(r#"
function init() assert(func:GetTextureWidth('header.png') == {}) end
function draw() assert(func:GetTextureHeight('header.png') == {}) end
"#, size.0, size.1)).unwrap();
        let mut script = LuaScript::load(&dir.join("Script.lua")).unwrap();
        script.init().unwrap();
        std::fs::remove_file(path).unwrap();
        script.draw().unwrap(); // height shares width's cached geometry.
    }

    #[test]
    fn script_state_changes_do_not_decode_pixels_before_the_first_draw() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua");
        let mut script=LuaScript::load(&path).unwrap();
        let mut commands=Vec::new();
        script.init_into(&mut commands).unwrap();
        let mut cache=std::collections::HashMap::new();
        script.apply_state_commands(&commands,&mut cache).unwrap();
        assert!(cache.is_empty(),"init's three SetBlendMode calls must not decode full-screen effects");
        assert_eq!(script.sprite_states.lock().unwrap()["Effect_0.png"].blend_mode,BlendMode::Add);
        script.kusudama_event(None).unwrap();
        script.frame_into(0.2,&mut commands).unwrap();
        script.apply_state_commands(&commands,&mut cache).unwrap();
        assert!(cache.is_empty(),"simulation should preserve state without decoding its draw calls");
        assert!(script.has_visible_draws(&commands));
    }

    #[test]
    fn lua_opacity_uses_open_taiko_byte_range() {
        assert_eq!(normalize_opacity(255.0), 1.0);
        assert!((normalize_opacity(128.0) - 128.0 / 255.0).abs() < f32::EPSILON);
        assert_eq!(normalize_opacity(-1.0), 0.0);
        assert_eq!(normalize_opacity(127.9),127.0/255.0,"ScriptBG casts opacity to int");
    }
}
