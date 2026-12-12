//! NAMEPLATE (LuaNameplateFunc, src/Lua/Scripts/Accessors/LuaNameplate.cs) and the nameplate ROActivity it
//! draws through (CNamePlate.cs). The drawing belongs to that script: once the host has activated it with
//! the player's profile (`activate`, CNamePlate.tNamePlateRefreshTitles), `DrawPlayerNameplate` runs its
//! `draw(0, x, y, opacity, player, side)` (CNamePlate.Draw). Without the script, or without a renderer, the
//! call draws nothing, which is what `OpenTaiko.NamePlate?.Draw` does when the nameplate is not loaded.
//!
//! The renderer gets the World, not a frame: the script draws its textures through `World::with_frame`,
//! which is busy while a frame is held here.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Lua, MultiValue, Result, Value};
use tja_render::Frame;
use tja_skin::NameplateProfile;

use crate::api::color::{color_value, LuaColor};
use crate::api::savefile::MAX_PLAYERS;
use crate::api::virtual_slots;
use crate::ctx::Ctx;
use crate::modules::{ModuleHandle, ModuleStore};
use crate::world::World;

/// Draws one player's full nameplate: `NamePlate.Draw(x, y, opacity, player)`.
pub trait PlayerNameplateDraw {
    /// `x` and `y` are the skin's logical coordinates, as the Lua call gives them. `opacity` is 0..1
    /// (the Lua 0..255 divided by 255). `player` is the 0-based slot. `now_ms` is the World clock the
    /// Rust nameplate's animations run on.
    fn draw(&self, world: &World, x: f32, y: f32, opacity: f32, player: usize, now_ms: f64);

    /// `CNamePlate.DrawDan` (mode 1) and `DrawTitlePlate` (mode 2): the script's `draw(mode, ...)` with the arguments the
    /// Lua call gave (CNamePlate.cs:149-164). The Rust artwork has no dan or title plate, so it draws nothing.
    fn draw_plate(&self, _world: &World, _mode: i64, _args: MultiValue) {}
}

/// The skin's Rust nameplate artwork (the hand-written screens draw it too). Only player 0 has a profile
/// in this build, so the other slots draw nothing.
pub struct SkinNameplate(pub tja_skin::PlayerNameplate);

impl PlayerNameplateDraw for SkinNameplate {
    fn draw(&self, world: &World, x: f32, y: f32, opacity: f32, player: usize, now_ms: f64) {
        if player == 0 {
            world.with_frame(|frame: &mut Frame| self.0.draw(frame, x, y, opacity, now_ms));
        }
    }
}

/// The nameplate ROActivity's `draw(0, x, y, opacity, player, side)`, with its `activate` already given the
/// profile. Only player 0 has a profile in this build.
pub struct ScriptNameplate {
    module: ModuleHandle,
    side: i64,
}

impl PlayerNameplateDraw for ScriptNameplate {
    fn draw(&self, _world: &World, x: f32, y: f32, opacity: f32, player: usize, _now_ms: f64) {
        if player != 0 {
            return;
        }
        let opacity = (opacity * 255.0).round() as i64;
        self.module.borrow_mut().call(
            "draw",
            (
                0i64,
                f64::from(x),
                f64::from(y),
                opacity,
                player as i64,
                self.side,
            ),
        );
    }

    fn draw_plate(&self, _world: &World, mode: i64, args: MultiValue) {
        let mut values = vec![Value::Integer(mode)];
        values.extend(args);
        self.module
            .borrow_mut()
            .call("draw", MultiValue::from_vec(values));
    }
}

/// Loads the skin's Rust nameplate and installs it as the World's renderer. Without artwork nothing is
/// installed and `DrawPlayerNameplate` keeps drawing nothing.
pub fn install_skin_nameplate(
    world: &World,
    skin_dir: &std::path::Path,
    config: &tja_skin::SkinConfig,
) {
    if let Some(plate) = tja_skin::PlayerNameplate::load(skin_dir, config) {
        set_player_nameplate_renderer(world, Rc::new(SkinNameplate(plate)));
    }
}

/// Activates the nameplate ROActivity with the player's profile and makes its `draw` the renderer. Returns
/// false when the skin has no nameplate ROActivity (the renderer installed before stays in place).
pub fn install_script_nameplate(world: &World) -> Result<bool> {
    let Some(module) = world.state::<ModuleStore>().roactivity("nameplate", false) else {
        return Ok(false);
    };
    let profile = tja_skin::player_nameplate();
    activate_script(&module, &profile)?;
    if module.borrow().is_crashed() {
        return Err(mlua::Error::RuntimeError(
            "the nameplate script stopped while it was activated".into(),
        ));
    }
    let side = i64::from(profile.side);
    *world.state::<NameplateState>().script.borrow_mut() = Some(module.clone());
    set_player_nameplate_renderer(world, Rc::new(ScriptNameplate { module, side }));
    Ok(true)
}

/// `CNamePlate.tNamePlateRefreshTitles` for player 1 after its mount changed (CVirtualSlotManager.cs:124-125): the script
/// is activated again with the mounted slot's name, title, dan and plate data, or with the profile when unmounted.
/// Does nothing without a nameplate script.
pub fn refresh_script_nameplate(world: &World) -> Result<()> {
    let Some(module) = world.state::<NameplateState>().script.borrow().clone() else {
        return Ok(());
    };
    let mut profile = tja_skin::player_nameplate();
    if let Some(plate) = virtual_slots::mounted_plate(world, 0) {
        profile.name = plate.name;
        profile.title = plate.title;
        profile.dan = plate.dan;
        profile.title_id = plate.title_id;
        profile.title_type = plate.title_type as u8;
        profile.title_rarity = plate.title_rarity as u8;
        profile.dan_grade = plate.dan_type as u8;
        profile.dan_gold = plate.dan_gold;
    }
    activate_script(&module, &profile)
}

/// `activate(player, name, title, dan, data)` with the profile as `SaveFile.Data` carries it. A gold dan
/// wraps its text in the gold colour tag, as CNamePlate does.
fn activate_args(lua: &Lua, profile: &NameplateProfile) -> Result<mlua::MultiValue> {
    let data = lua.create_table()?;
    data.set("Name", profile.name.as_str())?;
    data.set("Title", profile.title.as_str())?;
    data.set("Dan", profile.dan.as_str())?;
    data.set("DanGold", profile.dan_gold)?;
    data.set("DanType", i64::from(profile.dan_grade))?;
    data.set("TitleType", i64::from(profile.title_type))?;
    data.set("TitleRarityInt", i64::from(profile.title_rarity))?;
    data.set("TitleId", profile.title_id.as_str())?;
    let dan = if profile.dan_gold {
        format!("<g.#FFE34A.#EA9622>{}</g>", profile.dan)
    } else {
        profile.dan.clone()
    };
    let mut args = mlua::MultiValue::new();
    args.push_back(Value::Integer(0));
    args.push_back(Value::String(lua.create_string(&profile.name)?));
    args.push_back(Value::String(lua.create_string(&profile.title)?));
    args.push_back(Value::String(lua.create_string(&dan)?));
    args.push_back(Value::Table(data));
    Ok(args)
}

fn activate_script(module: &ModuleHandle, profile: &NameplateProfile) -> Result<()> {
    let lua: Lua = module.borrow().vm.lua.clone();
    let args = activate_args(&lua, profile)?;
    module.borrow_mut().activate(args);
    Ok(())
}

/// Starts the nameplate ROActivity's `activate` as a coroutine the host resumes one 8 ms slice
/// per frame (the staged process load). None when the skin has no nameplate ROActivity.
pub fn begin_script_nameplate(world: &World) -> Result<Option<ModuleHandle>> {
    let Some(module) = world.state::<ModuleStore>().roactivity("nameplate", false) else {
        return Ok(None);
    };
    let lua: Lua = module.borrow().vm.lua.clone();
    let args = activate_args(&lua, &tja_skin::player_nameplate())?;
    module.borrow_mut().begin_activate(args);
    Ok(Some(module))
}

/// One slice of [`begin_script_nameplate`]: true when the activation finished and the script became
/// the World's nameplate renderer.
pub fn step_script_nameplate(world: &World, module: &ModuleHandle) -> Result<bool> {
    if module.borrow_mut().step_activate().is_some() {
        return Ok(false);
    }
    if module.borrow().is_crashed() {
        return Err(mlua::Error::RuntimeError(
            "the nameplate script stopped while it was activated".into(),
        ));
    }
    let side = i64::from(tja_skin::player_nameplate().side);
    *world.state::<NameplateState>().script.borrow_mut() = Some(module.clone());
    set_player_nameplate_renderer(
        world,
        Rc::new(ScriptNameplate {
            module: module.clone(),
            side,
        }),
    );
    Ok(true)
}

/// The renderer a World draws nameplates with, and the nameplate script it was made from.
#[derive(Default)]
pub struct NameplateState {
    renderer: RefCell<Option<Rc<dyn PlayerNameplateDraw>>>,
    script: RefCell<Option<ModuleHandle>>,
}

impl NameplateState {
    fn renderer(&self) -> Option<Rc<dyn PlayerNameplateDraw>> {
        self.renderer.borrow().clone()
    }
}

/// Installs the nameplate renderer of a World (the host, after it loads the skin).
pub fn set_player_nameplate_renderer(world: &World, renderer: Rc<dyn PlayerNameplateDraw>) {
    *world.state::<NameplateState>().renderer.borrow_mut() = Some(renderer);
}

/// Hands a dan or title plate to the renderer, outside a frame nothing is drawn (as DrawPlayerNameplate).
fn draw_plate(world: &World, mode: i64, args: MultiValue) {
    if !world.has_frame() {
        return;
    }
    if let Some(renderer) = world.state::<NameplateState>().renderer() {
        renderer.draw_plate(world, mode, args);
    }
}

/// `NAMEPLATE` table: `DrawPlayerNameplate(x, y, opacity, player)`, `DrawDanPlate(x, y, opacity, danGrade, text)`,
/// `DrawTitlePlate(x, y, opacity, type, text, rarity, nameplateId)` and `DrawNameplateTitleById(id, x, y, opacity, font)`
/// (LuaNameplate.cs:12-38).
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let c = ctx.clone();
    let draw = lua.create_function(
        move |_, (_this, x, y, opacity, player): (Value, f64, f64, f64, i64)| {
            // Outside a draw there is no frame: nothing is drawn and nothing fails.
            if !c.world().has_frame() {
                return Ok(());
            }
            let Some(renderer) = c.world().state::<NameplateState>().renderer() else {
                return Ok(());
            };
            let opacity = (opacity.clamp(0.0, 255.0) / 255.0) as f32;
            let player = player.clamp(0, MAX_PLAYERS as i64 - 1) as usize;
            let now_ms = c.world().time_ms() as f64;
            renderer.draw(c.world(), x as f32, y as f32, opacity, player, now_ms);
            Ok(())
        },
    )?;
    let table = lua.create_table()?;
    table.set("DrawPlayerNameplate", draw)?;

    // DrawDan(x, y, opacity, danGrade, text): the script's mode 1 with the arguments as the call gave them (CNamePlate.cs:149)
    let c_dan = ctx.clone();
    let dan =
        lua.create_function(
            move |_,
                  (_this, x, y, opacity, grade, text): (
                Value,
                Value,
                Value,
                Value,
                Value,
                Value,
            )| {
                draw_plate(
                    c_dan.world(),
                    1,
                    MultiValue::from_vec(vec![x, y, opacity, grade, text]),
                );
                Ok(())
            },
        )?;
    table.set("DrawDanPlate", dan)?;

    // DrawTitlePlate(x, y, opacity, type, text, rarity, nameplateId): mode 2, the id as its key (CNamePlate.cs:158-160,
    // LuaNameplate.cs:12-14: `DBNameplateUnlockables.tKey(nameplateId)`)
    let c_title = ctx.clone();
    let title = lua.create_function(
        move |lua,
              (_this, x, y, opacity, plate_type, text, rarity, id): (
            Value,
            Value,
            Value,
            Value,
            Value,
            Value,
            Value,
            Value,
        )| {
            let key = Value::String(lua.create_string(super::savefile::nameplate_key(&id))?);
            draw_plate(
                c_title.world(),
                2,
                MultiValue::from_vec(vec![x, y, opacity, plate_type, text, rarity, key]),
            );
            Ok(())
        },
    )?;
    table.set("DrawTitlePlate", title)?;

    // DrawNameplateTitleById(id, x, y, opacity, font): the catalogue's name baked by `font:GetText(name, false, 1000,
    // black, transparent)`, drawn as the title plate with the catalogue's type and lang rarity (LuaNameplate.cs:33-41,
    // HRarity.cs:14-18)
    let c_by_id = ctx.clone();
    let by_id = lua.create_function(move |lua, (_this, id, x, y, opacity, font): (Value, Value, Value, Value, Value, Value)| {
        let key = super::savefile::nameplate_key(&id);
        let Some((name, plate_type, rarity)) = super::customize_catalog::nameplate_row(&c_by_id, &key) else {
            return Ok(());
        };
        if !c_by_id.world().has_frame() {
            return Ok(());
        }
        let Value::UserData(font) = font else {
            return Ok(());
        };
        let black = color_value(lua, LuaColor::new(0, 0, 0, 255))?;
        let transparent = color_value(lua, LuaColor::new(255, 255, 255, 0))?;
        // `font:GetText(name, false, 1000, black, transparent)` through a chunk, since the userdata has no method call here
        let text: Value = lua
            .load("local font, name, black, transparent = ...; return font:GetText(name, false, 1000, black, transparent)")
            .call((Value::UserData(font), name.as_str(), black, transparent))?;
        let values = vec![
            x,
            y,
            opacity,
            Value::Integer(plate_type),
            text,
            Value::Integer(rarity as i64),
            Value::String(lua.create_string(&key)?),
        ];
        draw_plate(c_by_id.world(), 2, MultiValue::from_vec(values));
        Ok(())
    })?;
    table.set("DrawNameplateTitleById", by_id)?;
    lua.globals().set("NAMEPLATE", table)
}
