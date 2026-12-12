//! CharaScript.lua runtime (src/Lua/Scripts/CLuaCharacterScript.cs). Each character folder gets its
//! own VM that runs the folder's `CharaScript.lua`, or the asset default when the folder has none
//! (`DefaultScript`, CLuaCharacterScript.cs:152). `LuaCharacter` (api/character.rs) routes its
//! animation, voice and draw calls here, as CLuaCharacter.cs forwards them to this script.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use mlua::{MultiValue, Value};

use crate::api::color::{effective_palette, gradient_value, ActiveGradient};
use crate::ctx::{Ctx, ScriptInfo, ScriptKind};
use crate::script::ScriptVm;
use crate::world::World;

/// The functions CLuaCharacterScript binds (its `Load` calls, CLuaCharacterScript.cs:154-167).
pub const CHARA_CALLBACKS: &[&str] = &[
    "loadAnimation",
    "disposeAnimation",
    "availableAnimation",
    "avaialbeAnimation",
    "setAnimationDuration",
    "resetAnimationCounter",
    "update",
    "draw",
    "getDrawSize",
    "getAIBattlePosition",
    "loadVoice",
    "disposeVoice",
    "playVoice",
];

/// The script file a character folder may provide (CLuaCharacterScript.cs:7).
const SCRIPT_FILE: &str = "CharaScript.lua";

/// `DefaultScript` (CLuaCharacterScript.cs:152): OpenTaiko's own `CharaScript.lua`, used when neither the skin,
/// the Global folder nor the content root provides one. Without it a character has no `draw`/`availableAnimation`
/// at all and silently never appears.
const DEFAULT_SCRIPT: &str = include_str!("../chara_script_default.lua");

/// `CCharacter.ANIM_NONE` (CCharacter.cs:8): no animation; the script draws nothing for it.
pub const ANIM_NONE: &str = "None";

/// `CCharacter.ALTERNATIVE_MAX_TRY` (CCharacter.cs:124).
pub const ALTERNATIVE_MAX_TRY: usize = 5;

/// `CCharacter.AlternativeAnimations` (CCharacter.cs:89-121), in source order. A missing animation is replaced by its
/// entry here, up to `ALTERNATIVE_MAX_TRY` times.
pub const ALTERNATIVE_ANIMATIONS: &[(&str, &str)] = &[
    ("Game/Clear", "Game/Normal"),
    ("Game/Max", "Game/Clear"),
    ("Game/Miss", "Game/Normal"),
    ("Game/Miss_Down", "Game/Miss"),
    ("Game/Gogo", "Game/Normal"),
    ("Game/Gogo_Max", "Game/Gogo"),
    ("Game/10combo_Max", "Game/10combo"),
    ("Game/GoGoStart_Clear", "Game/GoGoStart"),
    ("Game/GoGoStart_Max", "Game/GoGoStart_Clear"),
    ("Game/Tower/Standing_Tired", "Game/Tower/Standing"),
    ("Game/Tower/Climbing_Tired", "Game/Tower/Climbing"),
    ("Game/Tower/Running_Tired", "Game/Tower/Running"),
    ("Game/Tower/Clear_Tired", "Game/Tower/Clear"),
    ("Game/Tower/Fail", "Game/Tower/Standing_Tired"),
    ("Game/Kusudama_Idle", "Game/Normal"),
    ("Menu/Wait", "Game/Gogo"),
    ("Menu/Start", "Game/10combo"),
    ("Menu/Normal", "Game/Normal"),
    ("Menu/Select", "Game/10combo"),
    ("Entry/Normal", "Game/Normal"),
    ("Entry/Jump", "Game/10combo"),
    ("Result/Normal", "Game/Normal"),
    ("Result/Clear", "Game/Clear"),
    ("Result/Failed_In", "Game/Miss_In"),
    ("Result/Failed", "Game/Miss"),
];

pub(crate) fn alternative_animation<'a>(name: &str) -> &'a str {
    ALTERNATIVE_ANIMATIONS
        .iter()
        .find(|(from, _)| *from == name)
        .map_or(ANIM_NONE, |&(_, to)| to)
}

/// `CCharacter.GetAnimation` (CCharacter.cs:236-243): the first of `name` and its alternatives that `has` answers for,
/// or `None` when the chain runs out.
pub fn resolve_animation(name: &str, has: impl Fn(&str) -> bool) -> &str {
    let mut current = name;
    for _ in 0..ALTERNATIVE_MAX_TRY {
        if current == ANIM_NONE || has(current) {
            return current;
        }
        current = alternative_animation(current);
    }
    ANIM_NONE
}

/// `CCharacter.AvailableAnimation` (CCharacter.cs:245-254): whether `name` or one of its alternatives is available.
pub fn animation_available(name: &str, has: impl Fn(&str) -> bool) -> bool {
    let mut current = name;
    for _ in 0..ALTERNATIVE_MAX_TRY {
        if current == ANIM_NONE {
            return false;
        }
        if has(current) {
            return true;
        }
        current = alternative_animation(current);
    }
    false
}

/// The player-1 palette spot (`PaletteManager.GetEffectivePalette(iPlayer)` with iPlayer 0, CCharacterController.cs:58).
const PALETTE_SPOT_1P: usize = 0;

/// One VM per character directory, and the asset default they fall back to.
#[derive(Default)]
pub struct CharaScripts {
    vms: RefCell<HashMap<PathBuf, Rc<RefCell<ScriptVm>>>>,
    default: RefCell<Option<Rc<str>>>,
}

impl CharaScripts {
    /// `ResolveAssetPath("CharaScript.lua")`: the skin's copy, then the Global folder, then the
    /// asset root above it. Missing everywhere, the default is empty and such a character runs no
    /// callbacks.
    fn default_script(&self, world: &World) -> Rc<str> {
        if let Some(script) = self.default.borrow().as_ref() {
            return script.clone();
        }
        let text = {
            let env = world.env();
            let mut candidates = vec![env.skin_dir.join(SCRIPT_FILE)];
            if let Some(global) = &env.global_dir {
                candidates.push(global.join(SCRIPT_FILE));
                if let Some(root) = global.parent() {
                    candidates.push(root.join(SCRIPT_FILE));
                }
            }
            candidates
                .iter()
                .find_map(|path| std::fs::read(path).ok())
                .map(|bytes| {
                    String::from_utf8_lossy(&bytes)
                        .trim_start_matches('\u{feff}')
                        .to_string()
                })
                .unwrap_or_else(|| DEFAULT_SCRIPT.to_string())
        };
        let script: Rc<str> = Rc::from(text);
        *self.default.borrow_mut() = Some(script.clone());
        script
    }
}

/// Where a character's script runs: the folder's context, its name, directory and whether it lives
/// under `Global/Characters` (the built-in "0" does not).
#[derive(Clone)]
pub struct CharaTarget {
    pub ctx: Ctx,
    pub folder: String,
    pub dir: PathBuf,
    pub from_global: bool,
}

/// The arguments of one `draw` call (CLuaCharacterScript.cs:120-133 `SetDrawArgs`).
pub struct DrawCall<'a> {
    pub animation: &'a str,
    /// `contextType`: the requested animation when `animation` is one of its alternatives (CCharacterLua.cs:40).
    pub context: Option<&'a str>,
    pub x: f32,
    pub y: f32,
    pub scale: (f32, f32),
    pub opacity: i64,
    /// RGB, 0..1, as CLuaCharacter stores it.
    pub color: (f32, f32, f32),
    /// `None` for `Draw`; `Some` for `DrawAtAnchor`.
    pub anchor: Option<&'a str>,
    pub rotation: f32,
    pub blend: &'a str,
    pub wrap: &'a str,
    /// The palette gradient the character draws with (`CCharacterController` passes the player's
    /// `PaletteManager` map; `CLuaCharacter.DrawGradient` for a name-bound handle).
    pub gradient: Option<Arc<ActiveGradient>>,
}

impl CharaTarget {
    /// The VM for this target, created on first use (its chunk runs once here).
    fn vm(&self) -> Rc<RefCell<ScriptVm>> {
        let world = self.ctx.world().clone();
        let scripts = world.state::<CharaScripts>();
        let cached = scripts.vms.borrow().get(&self.dir).cloned();
        if let Some(vm) = cached {
            return vm;
        }
        let fallback = scripts.default_script(&world);
        let mut info = ScriptInfo::new(
            ScriptKind::Character,
            &self.folder,
            self.dir.clone(),
            self.from_global,
        );
        info.short = format!("{}/{SCRIPT_FILE}", self.folder);
        let vm = Rc::new(RefCell::new(ScriptVm::new(
            Ctx::new(world.clone(), info),
            CHARA_CALLBACKS,
            &fallback,
            |_, _| Ok(()),
        )));
        scripts
            .vms
            .borrow_mut()
            .insert(self.dir.clone(), vm.clone());
        vm
    }

    /// Runs `run` on the VM unless it crashed, is disposed, or is already running (a re-entrant
    /// call from its own script gets nothing).
    fn with<R>(&self, run: impl FnOnce(&mut ScriptVm) -> Option<R>) -> Option<R> {
        let vm = self.vm();
        let mut vm = vm.try_borrow_mut().ok()?;
        if vm.is_crashed() || vm.is_disposed() {
            return None;
        }
        run(&mut vm)
    }

    /// `loadAnimation`, `disposeAnimation`, `resetAnimationCounter`: one animation name.
    pub fn animation_call(&self, name: &str, animation: &str) {
        let animation = animation.to_string();
        self.with(|vm| vm.call(name, animation.clone()));
    }

    /// `setAnimationDuration(animation, duration)`.
    pub fn set_animation_duration(&self, animation: &str, duration: f64) {
        let animation = animation.to_string();
        self.with(|vm| vm.call("setAnimationDuration", (animation.clone(), duration)));
    }

    /// `availableAnimation(animation)`.
    pub fn available_animation(&self, animation: &str) -> bool {
        let animation = animation.to_string();
        self.with(|vm| Some(vm.call_truthy("availableAnimation", animation.clone())))
            .unwrap_or(false)
    }

    /// `update(delta, animation, looping)`: the script's answer (CLuaCharacterScript.cs:88-94).
    /// The callers pass the frame time in milliseconds, but CharaScript.lua advances by
    /// `1000 / duration / beat * delta` with `delta` in seconds, as C# passes
    /// `OpenTaiko.FPS.DeltaTime` (CCharacterLua.cs:35); convert at this boundary.
    pub fn update(&self, delta_ms: f64, animation: &str, looping: bool) -> bool {
        let animation = animation.to_string();
        let delta_seconds = delta_ms / 1000.0;
        self.with(|vm| Some(vm.call_truthy("update", (delta_seconds, animation.clone(), looping))))
            .unwrap_or(false)
    }

    /// `getDrawSize(animation)`: `(width, height)`, zero when the script says nothing.
    pub fn draw_size(&self, animation: &str) -> (f64, f64) {
        let animation = animation.to_string();
        let values = self.with(|vm| vm.call("getDrawSize", animation.clone()));
        let number = |value: Option<&Value>| match value {
            Some(Value::Number(n)) => *n,
            Some(Value::Integer(i)) => *i as f64,
            _ => 0.0,
        };
        match values {
            Some(values) => (number(values.front()), number(values.get(1))),
            None => (0.0, 0.0),
        }
    }

    /// `loadVoice`, `disposeVoice`, `playVoice`: one voice name.
    pub fn voice_call(&self, name: &str, voice: &str) {
        let voice = voice.to_string();
        self.with(|vm| vm.call(name, voice.clone()));
    }

    /// `draw(...)` with the 17 arguments of CLuaCharacterScript.cs:120-133.
    pub fn draw(&self, call: &DrawCall) {
        self.with(|vm| {
            let lua = vm.lua.clone();
            let (r, g, b) = call.color;
            let color = lua.create_table().ok()?;
            let channel = |v: f32| (v * 255.0).round() as i64;
            color.set("R", channel(r)).ok()?;
            color.set("G", channel(g)).ok()?;
            color.set("B", channel(b)).ok()?;
            color.set("A", 255).ok()?;
            let text = |s: &str| lua.create_string(s).ok().map(Value::String);
            let gradient = match &call.gradient {
                Some(map) => gradient_value(&lua, map.clone()).ok()?,
                None => Value::Nil,
            };
            // an empty blend or wrap is nil, as CCharacterLua.Draw passes null (CCharacterLua.cs:38-42)
            let optional = |s: &str| {
                if s.is_empty() {
                    Some(Value::Nil)
                } else {
                    text(s)
                }
            };
            let args = vec![
                text(call.animation)?,
                Value::Number(f64::from(call.x)),
                Value::Number(f64::from(call.y)),
                Value::Number(f64::from(call.scale.0)),
                Value::Number(f64::from(call.scale.1)),
                Value::Integer(call.opacity),
                Value::Table(color),
                call.context.and_then(text).unwrap_or(Value::Nil),
                call.anchor.and_then(text).unwrap_or(Value::Nil),
                Value::Nil, // clip_w
                Value::Nil, // clip_h
                Value::Nil, // clip_x
                Value::Nil, // clip_y
                Value::Number(f64::from(call.rotation)),
                optional(call.blend)?,
                optional(call.wrap)?,
                gradient,
            ];
            vm.call("draw", MultiValue::from_vec(args));
            Some(())
        });
    }
}

/// The `CharaTarget` for a `LuaCharacter` handle's folder. Its directory is the one the handle
/// resolved (`character_dir`), so the same folder always maps to the same VM.
pub fn target(ctx: &Ctx, folder: &str, dir: &Path) -> CharaTarget {
    CharaTarget {
        ctx: ctx.clone(),
        folder: folder.to_string(),
        dir: dir.to_path_buf(),
        from_global: folder != crate::api::character::BUILTIN_FOLDER,
    }
}

/// One frame of a gameplay character: the arguments CCharacterController gives its CCharacterLua.
pub struct Play<'a> {
    pub animation: &'a str,
    /// `!bPlayingAction && bLooping` (CCharacterController.cs:47): an action does not loop.
    pub looping: bool,
    /// `bPlayingAction` (CCharacterController.cs:17): an action that ends is not drawn; the controller switches to its
    /// loop (CCharacterController.cs:49-53) and the loop is drawn instead.
    pub action: bool,
    /// `ResetAnimationCounter` before the update (CCharacterController.cs:51, PlayAction:28).
    pub reset_counter: bool,
    /// `dbDuration` = `msPerGameBeatAbs` (CActImplCharacter.cs:138).
    pub beat_ms: f64,
    /// The frame time (`OpenTaiko.FPS.DeltaTime`, CCharacterLua.cs:35).
    pub delta_ms: f64,
    /// The draw position and scale in the world's pixels (CActImplCharacter.cs:447).
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

/// One entry of the per-frame character draw memo: the last texture draw of the
/// character, with the pixels under and over it.
struct MemoEntry {
    key: u64,
    rect: (usize, usize, usize, usize),
    before: Vec<u32>,
    after: Vec<u32>,
}

/// The 1P character draws every frame (CActImplCharacter.cs:137-140), but most
/// frames show the same animation frame at the same place: the memo keeps the
/// composed pixels of the last draw and reuses them while the draw is identical
/// and the destination still holds the same pixels.
#[derive(Default)]
pub struct CharaDrawMemo {
    active: std::cell::Cell<bool>,
    entry: std::cell::RefCell<Option<MemoEntry>>,
}

/// The integer pixel rectangle a signed quad can touch, clipped to the frame, or
/// `None` when it is empty or too large to keep.
fn memo_rect(
    rect: (f32, f32, f32, f32),
    width: usize,
    height: usize,
) -> Option<(usize, usize, usize, usize)> {
    let (x, y, w, h) = rect;
    if !(x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite()) {
        return None;
    }
    let (left, top) = (x + w.min(0.0), y + h.min(0.0));
    let (right, bottom) = (left + w.abs(), top + h.abs());
    let (x0, y0) = (left.floor().max(0.0), top.floor().max(0.0));
    let (x1, y1) = (
        right.ceil().min(width as f32),
        bottom.ceil().min(height as f32),
    );
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let rect = (
        x0 as usize,
        y0 as usize,
        (x1 - x0) as usize,
        (y1 - y0) as usize,
    );
    // The memo holds before and after copies: cap what one character frame may keep.
    (rect.2 * rect.3 <= 2_000_000).then_some(rect)
}

impl CharaDrawMemo {
    fn begin(&self) {
        self.active.set(true);
    }

    fn end(&self) {
        self.active.set(false);
    }

    /// Draws `draw`, or copies the previous result when `key` and the destination pixels match it.
    pub fn draw(
        &self,
        frame: &mut tja_render::Frame,
        key: u64,
        rect: (f32, f32, f32, f32),
        draw: impl FnOnce(&mut tja_render::Frame),
    ) {
        if !self.active.get()
            || !frame.rasterizes()
            || frame.clip_rect().is_some()
            || frame.draw_opacity() != 1.0
        {
            return draw(frame);
        }
        let Some(rect) = memo_rect(rect, frame.width, frame.height) else {
            return draw(frame);
        };
        let (x, y, w, h) = rect;
        let stride = frame.width;
        let take = |pixels: &[u32]| -> Vec<u32> {
            let mut out = Vec::with_capacity(w * h);
            for row in 0..h {
                out.extend_from_slice(&pixels[(y + row) * stride + x..(y + row) * stride + x + w]);
            }
            out
        };
        let before = take(frame.pixels);
        if let Some(entry) = self.entry.borrow().as_ref() {
            if entry.key == key && entry.rect == rect && entry.before == before {
                for row in 0..h {
                    frame.pixels[(y + row) * stride + x..(y + row) * stride + x + w]
                        .copy_from_slice(&entry.after[row * w..(row + 1) * w]);
                }
                return;
            }
        }
        draw(frame);
        let after = take(frame.pixels);
        *self.entry.borrow_mut() = Some(MemoEntry {
            key,
            rect,
            before,
            after,
        });
    }
}

/// The 1P gameplay character of a skin, driven as CActImplCharacter drives its CCharacterLua
/// (CCharacterController.cs:43-59): `SetAnimationDuration`, `Update` (its answer says whether a non-looping
/// animation ended), then `Draw`. The draw goes to the world's current frame, so `play` runs in `scope_frame`.
pub struct PerformanceCharacter {
    target: CharaTarget,
    /// `availableAnimation` answers per animation name. CLuaCharacterScript.cs:35-61 caches them and
    /// clears the cache only when an animation is loaded or disposed; this character loads its
    /// essentials once at open and never disposes one.
    available: std::cell::RefCell<std::collections::HashMap<String, bool>>,
}

/// The 1P character animations the gameplay loads when it starts (CActImplCharacter.cs:28-50, every
/// `AddEssentialAnimation` call, balloon and kusudama included).
const ESSENTIAL_GAME_ANIMATIONS: [&str; 28] = [
    "Game/Normal",
    "Game/Clear",
    "Game/Max",
    "Game/Gogo",
    "Game/Gogo_Max",
    "Game/Miss",
    "Game/Miss_Down",
    "Game/10combo",
    "Game/10combo_Max",
    "Game/Cleared",
    "Game/Failed",
    "Game/Clear_Out",
    "Game/Clear_In",
    "Game/Max_Out",
    "Game/Max_In",
    "Game/Miss_In",
    "Game/Miss_Down_In",
    "Game/Return",
    "Game/GoGoStart",
    "Game/GoGoStart_Clear",
    "Game/GoGoStart_Max",
    "Game/Balloon_Breaking",
    "Game/Balloon_Broke",
    "Game/Balloon_Miss",
    "Game/Kusudama_Breaking",
    "Game/Kusudama_Broke",
    "Game/Kusudama_Miss",
    "Game/Kusudama_Idle",
];

impl PerformanceCharacter {
    /// The character folder `dir` (named `folder`), read through the world's skin and Global folders, with its
    /// essential game animations loaded so that `available` answers as the gameplay does.
    pub fn open(world: &Rc<World>, folder: &str, dir: &Path) -> PerformanceCharacter {
        let info = ScriptInfo::new(ScriptKind::Character, folder, dir.to_path_buf(), true);
        let ctx = Ctx::new(world.clone(), info);
        let target = target(&ctx, folder, dir);
        for animation in ESSENTIAL_GAME_ANIMATIONS {
            target.animation_call("loadAnimation", animation);
        }
        PerformanceCharacter {
            target,
            available: std::cell::RefCell::new(std::collections::HashMap::new()),
        }
    }

    /// `AvailableAnimation` (CCharacter.cs:245-254, reached from CCharacterController.PlayAction): the animation or one of
    /// its alternatives is in the script. The answer is cached like CLuaCharacterScript's.
    pub fn available(&self, animation: &str) -> bool {
        animation_available(animation, |name| self.cached_available(name))
    }

    fn cached_available(&self, name: &str) -> bool {
        if let Some(answer) = self.available.borrow().get(name) {
            return *answer;
        }
        let answer = self.target.available_animation(name);
        self.available.borrow_mut().insert(name.to_string(), answer);
        answer
    }

    /// Plays one frame; returns whether the animation ended. Every call resolves the animation through its alternatives
    /// first (`CCharacter.GetAnimation`, CCharacterLua.cs:27-47), and draws with the player's palette
    /// (CCharacterController.cs:58).
    pub fn play(&self, play: &Play) -> bool {
        let animation = resolve_animation(play.animation, |name| self.cached_available(name));
        let context = (animation != play.animation).then_some(play.animation);
        self.target.set_animation_duration(animation, play.beat_ms);
        if play.reset_counter {
            self.target
                .animation_call("resetAnimationCounter", animation);
        }
        let ended = self.target.update(play.delta_ms, animation, play.looping);
        if play.action && ended {
            return true;
        }
        let gradient = effective_palette(self.target.ctx.world(), PALETTE_SPOT_1P);
        let memo = self.target.ctx.world().state::<CharaDrawMemo>();
        memo.begin();
        self.target.draw(&DrawCall {
            animation,
            context,
            x: play.x,
            y: play.y,
            scale: (play.scale, play.scale),
            opacity: 255,
            color: (1.0, 1.0, 1.0),
            anchor: None,
            rotation: 0.0,
            blend: "",
            wrap: "",
            gradient,
        });
        memo.end();
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unchanged_character_draw_reuses_its_composed_pixels() {
        let mut pixels = vec![0u32; 64 * 64];
        let mut frame = tja_render::Frame::new(&mut pixels, 64, 64);
        let memo = CharaDrawMemo::default();
        memo.begin();
        let calls = std::cell::Cell::new(0);
        let draw = |frame: &mut tja_render::Frame| {
            calls.set(calls.get() + 1);
            frame.fill_rect(4.0, 4.0, 10.0, 10.0, 0xFF11_2233);
        };
        memo.draw(&mut frame, 7, (4.0, 4.0, 10.0, 10.0), draw);
        let first = frame.pixels.to_vec();
        // The next display frame starts from the same cleared surface.
        frame.pixels.fill(0);
        memo.draw(&mut frame, 7, (4.0, 4.0, 10.0, 10.0), draw);
        assert_eq!(calls.get(), 1, "the second identical draw must be reused");
        assert_eq!(frame.pixels, first.as_slice());
    }

    #[test]
    fn a_changed_key_or_destination_redraws_the_character() {
        let mut pixels = vec![0u32; 64 * 64];
        let mut frame = tja_render::Frame::new(&mut pixels, 64, 64);
        let memo = CharaDrawMemo::default();
        memo.begin();
        let calls = std::cell::Cell::new(0);
        let draw = |frame: &mut tja_render::Frame| {
            calls.set(calls.get() + 1);
            frame.fill_rect(4.0, 4.0, 10.0, 10.0, 0xFF11_2233);
        };
        memo.draw(&mut frame, 7, (4.0, 4.0, 10.0, 10.0), draw);
        memo.draw(&mut frame, 8, (4.0, 4.0, 10.0, 10.0), draw);
        assert_eq!(calls.get(), 2, "a new key must draw");
        frame.pixels[5 * 64 + 5] = 0xFFAA_BBCC;
        memo.draw(&mut frame, 8, (4.0, 4.0, 10.0, 10.0), draw);
        assert_eq!(calls.get(), 3, "a changed destination must draw");
    }

    #[test]
    fn a_missing_animation_falls_back_along_the_alternatives() {
        // CCharacter.cs:89-121 (Miss_Down -> Miss -> Normal, Clear -> Normal, Max -> Clear), 236-254
        let has = |name: &str| matches!(name, "Game/Normal" | "Game/Miss");
        assert_eq!(resolve_animation("Game/Miss_Down", has), "Game/Miss");
        assert_eq!(resolve_animation("Game/Clear", has), "Game/Normal");
        assert_eq!(resolve_animation("Game/Max", has), "Game/Normal");
        assert!(animation_available("Game/Miss_Down", has));
    }

    #[test]
    fn a_chain_with_no_art_resolves_to_none_and_is_not_available() {
        // a folder without art: GetAnimation gives "None" and AvailableAnimation is false (CCharacter.cs:238-242, 247-248)
        let none = |_: &str| false;
        assert_eq!(resolve_animation("Game/Normal", none), ANIM_NONE);
        assert!(!animation_available("Game/Normal", none));
        assert_eq!(resolve_animation(ANIM_NONE, |_| true), ANIM_NONE);
        assert!(!animation_available(ANIM_NONE, |_| true));
    }

    #[test]
    fn the_alternatives_table_has_the_source_entries() {
        assert_eq!(ALTERNATIVE_ANIMATIONS.len(), 25);
        assert!(ALTERNATIVE_ANIMATIONS.contains(&("Game/Miss_Down", "Game/Miss")));
        assert!(ALTERNATIVE_ANIMATIONS.contains(&("Game/10combo_Max", "Game/10combo")));
        assert!(ALTERNATIVE_ANIMATIONS.contains(&("Game/GoGoStart_Max", "Game/GoGoStart_Clear")));
    }
}
