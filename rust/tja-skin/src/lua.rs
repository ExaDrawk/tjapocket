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
    pub blend_mode: BlendMode,
}

pub enum ResolvedLuaDraw<'a> {
    Sprite {
        filename: &'a str,
        texture: &'a Texture,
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
    commands: CommandBuffer,
    sprite_states: std::sync::Mutex<std::collections::HashMap<String, SpriteState>>,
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

        lua.load(&source)
            .set_name(path.to_string_lossy())
            .exec()
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

        Ok(Self {
            lua,
            script_dir,
            commands,
            sprite_states: std::sync::Mutex::new(std::collections::HashMap::new()),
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
        mut visit: impl for<'a> FnMut(ResolvedLuaDraw<'a>),
    ) -> Result<(), LuaScriptError> {
        let mut state = self
            .sprite_states
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        for command in commands {
            match command {
                LuaDrawCommand::AddGraph { filename } => {
                    self.load_texture(filename, cache)?;
                }
                LuaDrawCommand::SetOpacity { opacity, filename } => {
                    self.load_texture(filename, cache)?;
                    state.entry(filename.clone()).or_default().opacity =
                        normalize_opacity(*opacity);
                }
                LuaDrawCommand::SetScale { x, y, filename } => {
                    self.load_texture(filename, cache)?;
                    let entry = state.entry(filename.clone()).or_default();
                    entry.scale = (*x, *y);
                }
                LuaDrawCommand::SetColor { r, g, b, filename } => {
                    self.load_texture(filename, cache)?;
                    state.entry(filename.clone()).or_default().tint = Some(rgb_tint(*r, *g, *b));
                }
                LuaDrawCommand::SetRotation { angle, filename } => {
                    self.load_texture(filename, cache)?;
                    state.entry(filename.clone()).or_default().rotation = *angle;
                }
                LuaDrawCommand::SetBlendMode { mode, filename } => {
                    self.load_texture(filename, cache)?;
                    state.entry(filename.clone()).or_default().blend_mode = blend_mode(mode);
                }
                LuaDrawCommand::DrawGraph { x, y, filename } => {
                    let texture = self.load_texture(filename, cache)?;
                    if let Some(draw) = resolve_sprite(
                        texture,
                        state.get(filename).copied().unwrap_or_default(),
                        *x,
                        *y,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        scale,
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
                    let texture = self.load_texture(filename, cache)?;
                    if let Some(draw) = resolve_sprite(
                        texture,
                        state.get(filename).copied().unwrap_or_default(),
                        *x,
                        *y,
                        *rect_x as usize,
                        *rect_y as usize,
                        *width as usize,
                        *height as usize,
                        scale,
                    ) {
                        visit(ResolvedLuaDraw::Sprite {
                            filename,
                            texture,
                            draw,
                        });
                    }
                }
                LuaDrawCommand::DrawGraphCenter { x, y, filename } => {
                    let texture = self.load_texture(filename, cache)?;
                    let sx = *x - texture.width as f32 / 2.0;
                    let sy = *y - texture.height as f32 / 2.0;
                    if let Some(draw) = resolve_sprite(
                        texture,
                        state.get(filename).copied().unwrap_or_default(),
                        sx,
                        sy,
                        0,
                        0,
                        texture.width,
                        texture.height,
                        scale,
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
                    let texture = self.load_texture(filename, cache)?;
                    let sx = *x - *width / 2.0;
                    let sy = *y - *height / 2.0;
                    if let Some(draw) = resolve_sprite(
                        texture,
                        state.get(filename).copied().unwrap_or_default(),
                        sx,
                        sy,
                        *rect_x as usize,
                        *rect_y as usize,
                        *width as usize,
                        *height as usize,
                        scale,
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

    fn load_texture<'a>(
        &self,
        filename: &str,
        cache: &'a mut std::collections::HashMap<String, Texture>,
    ) -> Result<&'a Texture, LuaScriptError> {
        validate_asset_name(filename)?;
        if !cache.contains_key(filename) {
            let path = resolve_asset_path(&self.script_dir, filename)?;
            let texture = crate::texture::from_file(&path)
                .map_err(|e| LuaScriptError::Io(format!("{}: {e}", path.display())))?;
            cache.insert(filename.to_string(), texture);
        }
        cache
            .get(filename)
            .ok_or_else(|| LuaScriptError::Io(filename.into()))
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
    texture: &Texture,
    state: SpriteState,
    x: f32,
    y: f32,
    sx: usize,
    sy: usize,
    sw: usize,
    sh: usize,
    scale: f32,
) -> Option<LuaSpriteDraw> {
    let sx = sx.min(texture.width);
    let sy = sy.min(texture.height);
    let sw = sw.min(texture.width.saturating_sub(sx));
    let sh = sh.min(texture.height.saturating_sub(sy));
    let dw = sw as f32 * state.scale.0 * scale;
    let dh = sh as f32 * state.scale.1 * scale;
    if sw == 0 || sh == 0 || !x.is_finite() || !y.is_finite() || !dw.is_finite() || !dh.is_finite()
    {
        return None;
    }
    let draw_x = x * scale;
    let draw_y = y * scale;
    Some(LuaSpriteDraw {
        source: (sx, sy, sw, sh),
        destination: (draw_x, draw_y, dw, dh),
        opacity: state.opacity,
        tint: state.tint,
        rotation_degrees: state.rotation,
        blend_mode: state.blend_mode,
    })
}

fn draw_resolved_sprite(frame: &mut Frame, texture: &Texture, draw: LuaSpriteDraw) {
    let (sx, sy, sw, sh) = draw.source;
    let (x, y, width, height) = draw.destination;
    if draw.rotation_degrees.is_finite() && draw.rotation_degrees.abs() > f32::EPSILON {
        texture.blit_rotated_with_opacity_tint_blend(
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

fn normalize_opacity(value: f32) -> f32 {
    if !value.is_finite() {
        return 0.0;
    }
    (value / 255.0).clamp(0.0, 1.0)
}

fn validate_asset_name(filename: &str) -> Result<(), LuaScriptError> {
    let path = Path::new(filename);
    if filename.is_empty()
        || filename.contains('\0')
        || path.is_absolute()
        || filename.contains(':')
        || path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(LuaScriptError::InvalidAssetName(filename.to_string()));
    }
    Ok(())
}

fn resolve_asset_path(root: &Path, filename: &str) -> Result<PathBuf, LuaScriptError> {
    validate_asset_name(filename)?;
    let root =
        std::fs::canonicalize(root).map_err(|error| LuaScriptError::Io(error.to_string()))?;
    let path = std::fs::canonicalize(root.join(filename))
        .map_err(|error| LuaScriptError::Io(error.to_string()))?;
    if !path.starts_with(&root) {
        return Err(LuaScriptError::InvalidAssetName(filename.to_string()));
    }
    Ok(path)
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

    let width_dir = script_dir.to_path_buf();
    func.set(
        "GetTextureWidth",
        lua.create_function(move |_, (_this, filename): (mlua::Table, String)| {
            validate_asset_name(&filename).map_err(mlua::Error::external)?;
            let path = match resolve_asset_path(&width_dir, &filename) {
                Ok(path) => path,
                Err(LuaScriptError::Io(_)) => return Ok(-1.0),
                Err(error) => return Err(mlua::Error::external(error)),
            };
            Ok::<f32, mlua::Error>(
                crate::texture::from_file(&path)
                    .map(|texture| texture.width as f32)
                    .unwrap_or(-1.0),
            )
        })
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?,
    )
    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

    let height_dir = script_dir.to_path_buf();
    func.set(
        "GetTextureHeight",
        lua.create_function(move |_, (_this, filename): (mlua::Table, String)| {
            validate_asset_name(&filename).map_err(mlua::Error::external)?;
            let path = match resolve_asset_path(&height_dir, &filename) {
                Ok(path) => path,
                Err(LuaScriptError::Io(_)) => return Ok(-1.0),
                Err(error) => return Err(mlua::Error::external(error)),
            };
            Ok::<f32, mlua::Error>(
                crate::texture::from_file(&path)
                    .map(|texture| texture.height as f32)
                    .unwrap_or(-1.0),
            )
        })
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?,
    )
    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;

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
            "../../OpenTaiko/publish/System/SimpleStyle (1080p)/Graphics/5_Game/3_Mob/0/Script.lua",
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
            "../../OpenTaiko/publish/System/SimpleStyle (1080p)/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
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
    fn lua_opacity_uses_open_taiko_byte_range() {
        assert_eq!(normalize_opacity(255.0), 1.0);
        assert!((normalize_opacity(128.0) - 128.0 / 255.0).abs() < f32::EPSILON);
        assert_eq!(normalize_opacity(-1.0), 0.0);
    }
}
