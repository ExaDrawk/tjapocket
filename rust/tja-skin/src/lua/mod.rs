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

use crate::texture::normalize_opacity;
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
    fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    fn solid(&self) -> bool {
        self.pixels.len() <= 4096
            && self
                .pixels
                .first()
                .is_some_and(|first| self.pixels.iter().all(|p| p == first))
    }
}

impl LuaTextureSize for TextureMetadata {
    fn dimensions(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    fn solid(&self) -> bool {
        self.solid
    }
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
    modern_background: bool,
    modern_clear: Option<bool>,
}

impl LuaScript {
    /// Load a Lua 5.4 script with only table/string/math/UTF-8 libraries.
    /// `io`, `package`, `debug`, `loadfile`, and `dofile` are unavailable; `os` has only `time`.
    /// In a skin, `require` can only load Lua modules from that skin.
    /// A result background (`Graphics/6_Result/Script.lua`, CStageResult.cs:790): the `(timestamp, state)` API of
    /// `update` and `draw`, whether or not the script defines `onStart`. Its state table is `__background_state`.
    pub fn load_background(path: &Path) -> Result<Self, LuaScriptError> {
        let bytes = std::fs::read(path).map_err(|e| LuaScriptError::Io(e.to_string()))?;
        let source = tja_core::decode(&bytes);
        Self::from_source_with(path, &source, true)
    }

    pub fn load(path: &Path) -> Result<Self, LuaScriptError> {
        let bytes = std::fs::read(path).map_err(|e| LuaScriptError::Io(e.to_string()))?;
        let source = tja_core::decode(&bytes);
        Self::from_source(path, &source)
    }

    pub(crate) fn reload(&self) -> Result<Self, LuaScriptError> {
        Self::from_source_with(
            &self.script_dir.join("Script.lua"),
            &self.source,
            self.modern_background,
        )
    }

    pub(crate) fn from_source(path: &Path, source: &str) -> Result<Self, LuaScriptError> {
        Self::from_source_with(path, source, false)
    }

    fn from_source_with(
        path: &Path,
        source: &str,
        force_modern: bool,
    ) -> Result<Self, LuaScriptError> {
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
        blocked
            .set("require", Value::Nil)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        if let Some(skin_root) = script_dir
            .ancestors()
            .find(|p| p.join("SkinConfig.ini").is_file())
        {
            install_skin_require(&lua, &script_dir, skin_root)?;
        }
        install_os_time(&lua)?;
        for name in ["dofile", "loadfile", "load", "loadstring", "print", "warn"] {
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

        let modern_background = force_modern
            || matches!(
                lua.globals().get::<Value>("onStart"),
                Ok(Value::Function(_))
            );
        if modern_background {
            // The current background API exposes texture objects; its assets
            // still go through the same bounded, skin-relative func bridge.
            lua.load(r#"
                TEXTURE = {}
                local methods = {}
                function TEXTURE:CreateTextureSync(name)
                    func:AddGraph(name)
                    return setmetatable({ name=name, Width=func:GetTextureWidth(name), Height=func:GetTextureHeight(name) }, {__index=methods})
                end
                TEXTURE.CreateTexture = TEXTURE.CreateTextureSync
                function methods:Draw(x,y) func:DrawGraph(x,y,self.name) end
                function methods:DrawRect(x,y,sx,sy,w,h) func:DrawRectGraph(x,y,sx,sy,w,h,self.name) end
                function methods:DrawAtAnchor(x,y,anchor)
                    if anchor == 'center' then func:DrawGraphCenter(x,y,self.name)
                    else func:DrawGraph(x,y,self.name) end
                end
                function methods:DrawRectAtAnchor(x,y,sx,sy,w,h,anchor)
                    if anchor == 'center' then func:DrawGraphRectCenter(x,y,sx,sy,w,h,self.name)
                    else func:DrawRectGraph(x,y,sx,sy,w,h,self.name) end
                end
                function methods:SetOpacity(a) func:SetOpacity(a * 255,self.name) end
                function methods:SetRotation(a) func:SetRotation(a,self.name) end
                function methods:SetScale(x,y) func:SetScale(x,y,self.name) end
                function methods:SetColor(r,g,b) func:SetColor(r,g,b,self.name) end
                function methods:SetBlendMode(mode) func:SetBlendMode(mode,self.name) end
                function methods:Dispose() end
                fps = {deltaTime=0}
                __background_state = {}
            "#).exec().map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }

        Ok(Self {
            lua,
            script_dir,
            source: Arc::from(source),
            commands,
            sprite_states: std::sync::Mutex::new(std::collections::HashMap::new()),
            missing_textures: std::sync::Mutex::new(std::collections::HashSet::new()),
            instruction_count,
            initialized: false,
            modern_background,
            modern_clear: None,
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
            self.call_optional(
                if self.modern_background {
                    "onStart"
                } else {
                    "init"
                },
                (),
            )?;
            if self.modern_background {
                let state = self
                    .lua
                    .globals()
                    .get::<mlua::Table>("__background_state")
                    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
                self.call_optional("activate", (state,))?;
            }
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
        if self.modern_background {
            self.lua
                .globals()
                .get::<mlua::Table>("fps")
                .and_then(|fps| fps.set("deltaTime", delta_time_seconds))
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
            let state = self
                .lua
                .globals()
                .get::<mlua::Table>("__background_state")
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
            let clear = state
                .get::<mlua::Table>("isClear")
                .and_then(|values| values.get::<bool>(0))
                .unwrap_or(false);
            if self.modern_clear != Some(clear) && (self.modern_clear.is_some() || clear) {
                self.call_optional(if clear { "clearIn" } else { "clearOut" }, (0_i64,))?;
            }
            self.modern_clear = Some(clear);
            self.call_optional("update", (0.0_f64, state))?;
        } else {
            self.call_optional("update", ())?;
        }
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
        for name in ["isGogo", "gogo"] {
            self.context_table(&globals, name)?
                .set(0, active)
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        }
        Ok(())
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
            if matches!(gogo.get::<Value>(index as i64), Ok(Value::Nil)) {
                gogo.set(index as i64, false)
                    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
            }
        }
        if self.modern_background {
            let state = self.context_table(&globals, "__background_state")?;
            state
                .set("playerCount", player_count)
                .and_then(|_| state.set("p1IsBlue", p1_is_blue))
                .and_then(|_| state.set("lang", "ja"))
                .and_then(|_| state.set("simplemode", false))
                .and_then(|_| state.set("towerNightNum", 0.0_f32))
                .and_then(|_| state.set("towerFloor", 0))
                .and_then(|_| state.set("towerMaxFloor", 0))
                .and_then(|_| state.set("battleState", 0))
                .and_then(|_| state.set("battleWin", false))
                .and_then(|_| state.set("timeStamp", -1.0_f32))
                .and_then(|_| state.set("paused", false))
                .and_then(|_| state.set("player", 0))
                .and_then(|_| state.set("isClear", clear))
                .and_then(|_| state.set("gauge", gauge_values))
                .and_then(|_| state.set("bpm", bpm_values))
                .and_then(|_| state.set("gogo", gogo))
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        } else {
            globals
                .set("fps", 60_i64)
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
        if self.modern_background {
            let state = self
                .lua
                .globals()
                .get::<mlua::Table>("__background_state")
                .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
            self.call_optional("draw", (state,))?;
        } else {
            self.call_optional("draw", ())?;
        }
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn frame_into(
        &mut self,
        delta_seconds: f32,
        commands: &mut Vec<LuaDrawCommand>,
    ) -> Result<(), LuaScriptError> {
        if self.modern_background {
            self.update_into(delta_seconds, commands)?;
            let mut draws = Vec::new();
            self.draw_into(&mut draws)?;
            commands.extend(draws);
            return Ok(());
        }
        self.lua
            .globals()
            .set("deltaTime", delta_seconds)
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
        self.call_optional("update", ())?;
        self.call_optional("draw", ())?;
        self.take_commands_into(commands);
        Ok(())
    }

    pub fn kusudama_event(&mut self, result: Option<bool>) -> Result<(), LuaScriptError> {
        self.call_optional(
            match result {
                None => "kusuIn",
                Some(true) => "kusuBroke",
                Some(false) => "kusuMiss",
            },
            (),
        )
    }

    /// Preserve state produced by intermediate script ticks without decoding
    /// or rasterizing the frames that the display did not present.
    pub fn apply_state_commands(
        &self,
        commands: &[LuaDrawCommand],
        cache: &mut std::collections::HashMap<String, Texture>,
    ) -> Result<(), LuaScriptError> {
        for command in commands {
            if matches!(
                command,
                LuaDrawCommand::SetOpacity { .. }
                    | LuaDrawCommand::SetScale { .. }
                    | LuaDrawCommand::SetRotation { .. }
                    | LuaDrawCommand::SetColor { .. }
                    | LuaDrawCommand::SetBlendMode { .. }
            ) {
                self.visit_resolved_draws(std::slice::from_ref(command), 1.0, cache, |_| {})?;
            }
        }
        Ok(())
    }

    pub fn has_visible_draws(&self, commands: &[LuaDrawCommand]) -> bool {
        let states = self.sprite_states.lock().unwrap_or_else(|e| e.into_inner());
        commands.iter().any(|command| match command {
            LuaDrawCommand::DrawGraph { filename, .. }
            | LuaDrawCommand::DrawRectGraph { filename, .. }
            | LuaDrawCommand::DrawGraphCenter { filename, .. }
            | LuaDrawCommand::DrawGraphRectCenter { filename, .. } => {
                let state = states.get(filename).copied().unwrap_or_default();
                state.opacity > 0.0 && state.scale.0 != 0.0 && state.scale.1 != 0.0
            }
            LuaDrawCommand::DrawText { .. } | LuaDrawCommand::DrawNum { .. } => true,
            _ => false,
        })
    }

    /// `playEndAnime(player)` with a zero-based player, once when the ending's mode starts
    /// (CActImplClearAnimation.cs:354 `script?.Call("playEndAnime", iPlayer)`).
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

    /// One ending frame. A legacy EndAnime script (no `onStart`, e.g. the shipped open-taiko endings) takes the
    /// zero-based player as `update(player)` and `draw(player)`. A background-style script (`onStart`,
    /// `update(timestamp, state)`, `draw(state)`, as the 9_End scripts of Open-World Memories) is driven like
    /// LuaBackgroundWrapper (CActImplClearAnimation.cs:341-365), which passes the state.
    pub fn end_frame_into(
        &mut self,
        delta_seconds: f32,
        player: usize,
        commands: &mut Vec<LuaDrawCommand>,
    ) -> Result<(), LuaScriptError> {
        if self.modern_background {
            return self.frame_into(delta_seconds, commands);
        }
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
        self.visit_draws(
            commands,
            scale,
            cache,
            |path| {
                crate::texture::from_file(path)
                    .map_err(|e| LuaScriptError::Io(format!("{}: {e}", path.display())))
            },
            visit,
        )
    }

    pub(crate) fn visit_metadata_draws(
        &self,
        commands: &[LuaDrawCommand],
        scale: f32,
        cache: &mut std::collections::HashMap<String, TextureMetadata>,
        visit: impl for<'a> FnMut(ResolvedLuaDraw<'a, TextureMetadata>),
    ) -> Result<(), LuaScriptError> {
        self.visit_draws(
            commands,
            scale,
            cache,
            |path| {
                let (width, height) = crate::texture::dimensions(path)
                    .map_err(|e| LuaScriptError::Io(format!("{}: {e}", path.display())))?;
                let solid = width.saturating_mul(height) <= 4096
                    && crate::texture::from_file(path)
                        .ok()
                        .is_some_and(|texture| texture.solid());
                Ok(TextureMetadata {
                    width,
                    height,
                    solid,
                })
            },
            visit,
        )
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
                    if !state.contains_key(filename)
                        && !self.texture_state_allowed(filename, cache, &mut missing_textures)?
                    {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().opacity =
                        normalize_opacity(*opacity);
                }
                LuaDrawCommand::SetScale { x, y, filename } => {
                    if !state.contains_key(filename)
                        && !self.texture_state_allowed(filename, cache, &mut missing_textures)?
                    {
                        continue;
                    }
                    let entry = state.entry(filename.clone()).or_default();
                    entry.scale = (*x, *y);
                }
                LuaDrawCommand::SetColor { r, g, b, filename } => {
                    if !state.contains_key(filename)
                        && !self.texture_state_allowed(filename, cache, &mut missing_textures)?
                    {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().tint = Some(rgb_tint(*r, *g, *b));
                }
                LuaDrawCommand::SetRotation { angle, filename } => {
                    if !state.contains_key(filename)
                        && !self.texture_state_allowed(filename, cache, &mut missing_textures)?
                    {
                        continue;
                    }
                    state.entry(filename.clone()).or_default().rotation = *angle;
                }
                LuaDrawCommand::SetBlendMode { mode, filename } => {
                    if !state.contains_key(filename)
                        && !self.texture_state_allowed(filename, cache, &mut missing_textures)?
                    {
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
                    if tw == 0 || th == 0 || *width <= 0.0 || *height <= 0.0 {
                        continue;
                    }
                    let (w, h) = (*width as usize, *height as usize);
                    if w > 16384 || h > 16384 {
                        return Err(LuaScriptError::Runtime(
                            "background rectangle too large".into(),
                        ));
                    }
                    let state = state.get(filename).copied().unwrap_or_default();
                    let (sx, sy) = (
                        rect_x.trunc().rem_euclid(tw as f32) as usize,
                        rect_y.trunc().rem_euclid(th as f32) as usize,
                    );
                    // A solid colour texture is equivalent to one stretched
                    // bounded sample; avoid thousands of 16px background tiles.
                    if texture.solid() && (sx + w > tw || sy + h > th) {
                        let mut stretched = state;
                        stretched.scale.0 *= w as f32 / tw as f32;
                        stretched.scale.1 *= h as f32 / th as f32;
                        if let Some(draw) = resolve_sprite(
                            (tw, th),
                            stretched,
                            *x,
                            *y,
                            0,
                            0,
                            tw,
                            th,
                            scale,
                            (0.0, 0.0),
                        ) {
                            visit(ResolvedLuaDraw::Sprite {
                                filename,
                                texture,
                                draw,
                            });
                        }
                        continue;
                    }
                    if (w / tw + 2).saturating_mul(h / th + 2) > 65536 {
                        return Err(LuaScriptError::Runtime(
                            "background repeat budget exceeded".into(),
                        ));
                    }
                    let mut dy = 0;
                    while dy < h {
                        let source_y = if dy == 0 { sy } else { 0 };
                        let chunk_h = (th - source_y).min(h - dy);
                        let mut dx = 0;
                        while dx < w {
                            let source_x = if dx == 0 { sx } else { 0 };
                            let chunk_w = (tw - source_x).min(w - dx);
                            if let Some(draw) = resolve_sprite(
                                (tw, th),
                                state,
                                x.trunc() + dx as f32 * state.scale.0,
                                y.trunc() + dy as f32 * state.scale.1,
                                source_x,
                                source_y,
                                chunk_w,
                                chunk_h,
                                scale,
                                (0.0, 0.0),
                            ) {
                                visit(ResolvedLuaDraw::Sprite {
                                    filename,
                                    texture,
                                    draw,
                                });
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
                        (
                            (texture.dimensions().0 / 2) as f32,
                            (texture.dimensions().1 / 2) as f32,
                        ),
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
        if cache.contains_key(filename) {
            return Ok(true);
        }
        // State changes need a valid asset, but no decoded pixel buffer.
        Ok(self.texture_asset_path(filename, missing)?.is_some())
    }

    fn texture_asset_path(
        &self,
        filename: &str,
        missing: &mut std::collections::HashSet<String>,
    ) -> Result<Option<PathBuf>, LuaScriptError> {
        validate_asset_name(filename)?;
        if missing.contains(filename) {
            return Ok(None);
        }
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

/// `os.time()` (Unix seconds) and nothing else of `os`: the skins seed their random lines from it (Dan_Fail's
/// `playEndAnime`). Files and processes stay out of reach.
fn install_os_time(lua: &Lua) -> Result<(), LuaScriptError> {
    let time = lua
        .create_function(|_, ()| {
            Ok(std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_secs() as i64))
        })
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    let os = lua
        .create_table()
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    os.set("time", time)
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    lua.globals()
        .set("os", os)
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))
}

/// OpenTaiko searches the script folder, then the selected skin's Modules/Lib, then the shared
/// `Global/Modules/Lib` that sits beside `System` (the dan-fail ending's `PlayStrings` requires `Songs.PlayStrings`
/// from there). Every path is canonicalized before reading to prevent symlink escapes.
fn install_skin_require(
    lua: &Lua,
    script_dir: &Path,
    skin_root: &Path,
) -> Result<(), LuaScriptError> {
    let root = std::fs::canonicalize(skin_root).map_err(|e| LuaScriptError::Io(e.to_string()))?;
    let script =
        std::fs::canonicalize(script_dir).map_err(|e| LuaScriptError::Io(e.to_string()))?;
    if !script.starts_with(&root) {
        return Err(LuaScriptError::InvalidAssetName(
            script.display().to_string(),
        ));
    }
    // `<base>/System/<skin>` -> `<base>/Global/Modules/Lib`; absent when the skin is not laid out that way
    let global_lib = root
        .parent()
        .and_then(Path::parent)
        .and_then(|base| std::fs::canonicalize(base.join("Global/Modules/Lib")).ok());
    let mut roots = vec![script, root.join("Modules/Lib")];
    roots.extend(global_lib.clone());
    let reader = lua
        .create_function(move |_, name: String| {
            if name.is_empty()
                || name.split('.').any(|part| {
                    part.is_empty()
                        || !part
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                })
            {
                return Err(mlua::Error::runtime("invalid skin module name"));
            }
            let relative = format!("{}.lua", name.replace('.', "/"));
            for base in &roots {
                let path = match std::fs::canonicalize(base.join(&relative)) {
                    Ok(path) => path,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(mlua::Error::external(e)),
                };
                let shared = global_lib.as_ref().is_some_and(|dir| path.starts_with(dir));
                if !path.starts_with(&root) && !shared {
                    return Err(mlua::Error::runtime("skin module escapes selected skin"));
                }
                let metadata = std::fs::metadata(&path).map_err(mlua::Error::external)?;
                if !metadata.is_file() || metadata.len() > 2 * 1024 * 1024 {
                    return Err(mlua::Error::runtime("invalid skin module file"));
                }
                let bytes = std::fs::read(&path).map_err(mlua::Error::external)?;
                return Ok((
                    tja_core::decode(&bytes),
                    path.to_string_lossy().into_owned(),
                ));
            }
            Err(mlua::Error::runtime(format!(
                "skin module not found: {name}"
            )))
        })
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    lua.globals()
        .set("__skin_module_read", reader)
        .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    // Lua's loader is captured before it is removed from the public globals.
    // Loading text only prevents binary chunks from bypassing the sandbox.
    lua.load(
        r#"
        local read, compile = __skin_module_read, load
        local loaded, loading = {}, {}
        function require(name)
            if loaded[name] ~= nil then return loaded[name] end
            if loading[name] then error('cyclic skin module: ' .. name) end
            local source, path = read(name)
            local chunk, err = compile(source, '@' .. path, 't')
            if not chunk then error(err) end
            loading[name] = true
            local ok, result = pcall(chunk, name)
            loading[name] = nil
            if not ok then error(result) end
            if result == nil then result = true end
            loaded[name] = result
            return result
        end
        __skin_module_read = nil
    "#,
    )
    .exec()
    .map_err(|e| LuaScriptError::Runtime(e.to_string()))?;
    Ok(())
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
        if !recent.contains(name) {
            recent.push_back(name.clone());
        }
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
            !commands
                .iter()
                .any(|command| graph_name(command) == Some(name.as_str()))
        }) else {
            // Required images may exceed the budget; only inactive images can be evicted.
            break;
        };
        let name = recent.remove(index).unwrap();
        if let Some(texture) = textures.remove(&name) {
            bytes -= texture.pixels.len() * 4;
        }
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
    if sw == 0
        || sh == 0
        || !x.is_finite()
        || !y.is_finite()
        || !dw.is_finite()
        || !dh.is_finite()
        || dw == 0.0
        || dh == 0.0
        || !state.rotation.is_finite()
        || scale <= 0.0
    {
        return None;
    }
    // ScriptBG casts the requested point to int before CTexture applies its
    // scaled anchor. Whole-image halves use integer division; rect halves use float.
    let draw_x = (x.trunc() - anchor.0 * state.scale.0) * scale;
    let draw_y = (y.trunc() - anchor.1 * state.scale.1) * scale;
    if !draw_x.is_finite()
        || !draw_y.is_finite()
        || !(draw_x + dw).is_finite()
        || !(draw_y + dh).is_finite()
    {
        return None;
    }
    // The signed-quad mapping (mirror, 180-degree turn, angle sign) is tja-render's one definition.
    let quad = tja_render::sprite::screen_quad(draw_x, draw_y, dw, dh, state.rotation);
    Some(LuaSpriteDraw {
        source: (sx, sy, sw, sh),
        destination: (quad.left, quad.top, quad.width, quad.height),
        opacity: state.opacity,
        tint: state.tint,
        rotation_degrees: quad.rotation_degrees,
        flip_x: quad.flip_x,
        blend_mode: state.blend_mode,
    })
}

fn draw_resolved_sprite(frame: &mut Frame, texture: &Texture, draw: LuaSpriteDraw) {
    let (left, top, width, height) = draw.destination;
    let quad = tja_render::sprite::ScreenQuad {
        left,
        top,
        width,
        height,
        flip_x: draw.flip_x,
        rotation_degrees: draw.rotation_degrees,
    };
    tja_render::sprite::draw_quad(
        frame,
        texture,
        draw.source,
        quad,
        draw.opacity,
        draw.tint,
        draw.blend_mode,
    );
}

/// Guards the hand-written Lua sprite path after the shared quad mapping moved to tja-render: the
/// geometry follows the old formulas (destination `draw + min(d, 0)`, mirror on a sign change, 180
/// degrees for a vertical mirror), and the pixels equal the explicit blit calls the path used before.
#[cfg(test)]
mod sprite_path_tests;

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
    let relative = if filename.contains('\\') {
        std::borrow::Cow::Owned(filename.replace('\\', "/"))
    } else {
        std::borrow::Cow::Borrowed(filename)
    };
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
    let sizes = Arc::new(Mutex::new(
        std::collections::HashMap::<String, (f32, f32)>::new(),
    ));
    for (name, axis) in [("GetTextureWidth", 0), ("GetTextureHeight", 1)] {
        let root = script_dir.to_path_buf();
        let sizes = Arc::clone(&sizes);
        func.set(
            name,
            lua.create_function(move |_, (_this, filename): (mlua::Table, String)| {
                validate_asset_name(&filename).map_err(mlua::Error::external)?;
                let mut cache = sizes.lock().unwrap_or_else(|error| error.into_inner());
                let size = if let Some(&size) = cache.get(&filename) {
                    size
                } else {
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
            })
            .map_err(|e| LuaScriptError::Runtime(e.to_string()))?,
        )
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
mod tests;
