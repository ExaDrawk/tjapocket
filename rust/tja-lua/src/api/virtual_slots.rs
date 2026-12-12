//! `VIRTUALSLOTS` (LuaVirtualSlotManager.cs) over the state of CVirtualSlotManager.cs: five virtual slots (V1-V5) that a
//! skin sets up for itself, and a mount per player spot that redirects what the spot shows (its character and its
//! nameplate). Nothing is written to disk; the slots and mounts live as long as the process.
//!
//! The Lua world keeps the state; every change also publishes each spot's mounted character (`published_character`), so
//! the play screen's performer, which is built outside the Lua world, draws what the spot is mounted to (cs:137-150).
//!
//! Not on the Pocket side yet: the AI slot (its character and nameplate come from the skin's AI battle settings, so an AI
//! mount shows the spot's own character), and the other save slots' nameplates (only slot 1 has a profile).

use std::cell::RefCell;
use std::sync::RwLock;

use mlua::{Lua, Result, Value};

use crate::api::customize_catalog::nameplate_row;
use crate::api::savefile::{slot_character, MAX_PLAYERS};
use crate::ctx::Ctx;
use crate::world::World;

/// The virtual slots V1-V5 (CVirtualSlotManager.V).
pub const VIRTUAL_SLOTS: usize = 5;

/// One virtual slot: the character and nameplate data it shows (CVirtualSlotData and its `VirtualData`, CVirtualSlotManager.cs:7-23).
#[derive(Clone, Debug, PartialEq)]
pub struct VirtualSlot {
    /// `CharacterFolderName`.
    pub character: String,
    /// `PuchicharaFolderName`.
    pub puchichara: String,
    /// `NameplatePlayerName`.
    pub name: String,
    /// `NameplateTitle`.
    pub title: String,
    /// `NameplateDan`.
    pub dan: String,
    /// `VirtualData.TitleId`: the catalogue key, "" for none.
    pub title_id: String,
    /// `VirtualData.TitleType` (SaveFile.cs:222-223).
    pub title_type: i64,
    /// `VirtualData.TitleRarityInt` (SaveFile.cs:225-226): the lang int, Common 1.
    pub title_rarity: i64,
    /// `VirtualData.DanType`.
    pub dan_type: i64,
    /// `VirtualData.DanGold`.
    pub dan_gold: bool,
}

impl Default for VirtualSlot {
    /// `CVirtualSlotData`'s field initialisers with a fresh `SaveFile.Data` (CVirtualSlotManager.cs:8-13, SaveFile.cs:206-230).
    fn default() -> Self {
        Self {
            character: "None".into(),
            puchichara: "None".into(),
            name: "VSlot".into(),
            title: String::new(),
            dan: String::new(),
            title_id: String::new(),
            title_type: 0,
            title_rarity: 1,
            dan_type: 0,
            dan_gold: false,
        }
    }
}

/// The virtual slots and the mounts of the player spots, kept in the World.
pub struct VirtualSlots {
    slots: RefCell<[VirtualSlot; VIRTUAL_SLOTS]>,
    /// `_mounts`: "1P".."5P", "AI" or "V1".."V5" per spot; None when the spot shows its own data.
    mounts: RefCell<[Option<String>; MAX_PLAYERS]>,
}

impl Default for VirtualSlots {
    fn default() -> Self {
        Self {
            slots: RefCell::new(std::array::from_fn(|_| VirtualSlot::default())),
            mounts: RefCell::new(std::array::from_fn(|_| None)),
        }
    }
}

/// Each spot's mounted character folder as of the last change (`None` when the spot shows its own), for the performer.
static PUBLISHED: RwLock<[Option<String>; MAX_PLAYERS]> =
    RwLock::new([None, None, None, None, None]);

/// `TryParseSaveSlot` (CVirtualSlotManager.cs:215-225): "1P".."5P" to the 0-based save slot.
fn save_slot(mount: &str) -> Option<usize> {
    let bytes = mount.as_bytes();
    (bytes.len() == 2 && bytes[1] == b'P' && (b'1'..=b'5').contains(&bytes[0]))
        .then(|| usize::from(bytes[0] - b'1'))
}

/// `GetVirtualData` (CVirtualSlotManager.cs:204-212): "V1".."V5" to the virtual slot's index. The AI slot is not here.
fn virtual_slot(mount: &str) -> Option<usize> {
    ["V1", "V2", "V3", "V4", "V5"]
        .iter()
        .position(|name| *name == mount)
}

/// `CVirtualSlotManager.GetMount` (cs:129-130).
pub fn mount_of(world: &World, spot: usize) -> Option<String> {
    world
        .state::<VirtualSlots>()
        .mounts
        .borrow()
        .get(spot)?
        .clone()
}

/// The character folder a spot draws through its mount (`GetCharacterIndex`, cs:137-150): another save's character, or a
/// virtual slot's. None when the spot shows its own character, or the mount is the AI slot (not on the Pocket side).
pub fn mounted_character(world: &World, spot: usize) -> Option<String> {
    let mount = mount_of(world, spot)?;
    if let Some(source) = save_slot(&mount) {
        return Some(slot_character(world, source));
    }
    let index = virtual_slot(&mount)?;
    Some(
        world.state::<VirtualSlots>().slots.borrow()[index]
            .character
            .clone(),
    )
}

/// The nameplate a spot shows through its mount (`GetNameplateOverride`, cs:172-186): a virtual slot's data. None for an
/// unmounted spot, for a spot mounted to its own save, for another save (not on the Pocket side), and for the AI slot.
pub fn mounted_plate(world: &World, spot: usize) -> Option<VirtualSlot> {
    let mount = mount_of(world, spot)?;
    if save_slot(&mount).is_some() {
        return None;
    }
    let index = virtual_slot(&mount)?;
    Some(world.state::<VirtualSlots>().slots.borrow()[index].clone())
}

/// The character folder spot `spot` (0-based) is mounted to, as the performer of the play screen draws it, as of the
/// last change of a mount or a virtual slot. None: the spot's own character.
pub fn published_character(spot: usize) -> Option<String> {
    PUBLISHED
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(spot)
        .cloned()
        .flatten()
}

/// Publishes every spot's mounted character (see `published_character`).
fn publish(world: &World) {
    let snapshot: [Option<String>; MAX_PLAYERS] =
        std::array::from_fn(|spot| mounted_character(world, spot));
    *PUBLISHED
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = snapshot;
}

/// `CVirtualSlotManager.MountSlot` (cs:106-126): redirects a spot (1-5) to `info`. Spot 1's nameplate is refreshed
/// (`tNamePlateRefreshTitles`, cs:124-125) when a nameplate script is active; the script draws player 1 only.
pub fn mount(world: &World, spot: i64, info: &str) -> mlua::Result<()> {
    let Some(index) = usize::try_from(spot - 1)
        .ok()
        .filter(|index| *index < MAX_PLAYERS)
    else {
        return Ok(());
    };
    world.state::<VirtualSlots>().mounts.borrow_mut()[index] = Some(info.to_string());
    publish(world);
    if index == 0 {
        crate::api::nameplate::refresh_script_nameplate(world)?;
    }
    Ok(())
}

/// The virtual slot a Lua call names (1-5); outside the range the call does nothing (cs:153-155).
fn slot_index(slot: i64) -> Option<usize> {
    usize::try_from(slot - 1)
        .ok()
        .filter(|index| *index < VIRTUAL_SLOTS)
}

/// Reads one virtual slot's field.
fn read<R>(ctx: &Ctx, slot: i64, f: impl FnOnce(&VirtualSlot) -> R) -> Option<R> {
    let index = slot_index(slot)?;
    Some(f(&ctx.world().state::<VirtualSlots>().slots.borrow()[index]))
}

/// Writes one virtual slot's field when the module may write (`BlockWrite` and no change in a read-only module,
/// LuaVirtualSlotManager.cs:15-19), then publishes the mounts it may have changed.
fn write(ctx: &Ctx, member: &str, slot: i64, f: impl FnOnce(&mut VirtualSlot)) {
    if blocked(ctx, member) {
        return;
    }
    if let Some(index) = slot_index(slot) {
        f(&mut ctx.world().state::<VirtualSlots>().slots.borrow_mut()[index]);
        publish(ctx.world());
    }
}

/// The write guard of a read-only module (`Blocked`, cs:15-19).
fn blocked(ctx: &Ctx, member: &str) -> bool {
    if ctx.writable() {
        return false;
    }
    ctx.block_write(&format!("VIRTUALSLOTS.{member}"));
    true
}

fn set_method(table: &mlua::Table, name: &str, function: impl mlua::IntoLua) -> Result<()> {
    table.set(name, function)
}

/// `VIRTUALSLOTS` (LuaVirtualSlotManager.cs:9-156): the V-slot getters and setters, and `MountSlot`.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    // getters: a missing slot reads as the C# defaults (cs:24-26, 37-39, 50-52, 63-65, 76-78)
    let c = ctx.clone();
    set_method(
        &table,
        "GetCharacter",
        lua.create_function(move |_, (_this, slot): (Value, i64)| {
            Ok(read(&c, slot, |s| s.character.clone()).unwrap_or_else(|| "None".into()))
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetPuchichara",
        lua.create_function(move |_, (_this, slot): (Value, i64)| {
            Ok(read(&c, slot, |s| s.puchichara.clone()).unwrap_or_else(|| "None".into()))
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetNameplateName",
        lua.create_function(move |_, (_this, slot): (Value, i64)| {
            Ok(read(&c, slot, |s| s.name.clone()).unwrap_or_else(|| "VSlot".into()))
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetNameplateTitle",
        lua.create_function(move |_, (_this, slot): (Value, i64)| {
            Ok(read(&c, slot, |s| s.title.clone()).unwrap_or_default())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetNameplateDan",
        lua.create_function(move |_, (_this, slot): (Value, i64)| {
            Ok(read(&c, slot, |s| s.dan.clone()).unwrap_or_default())
        })?,
    )?;

    // setters: `folderName ?? "None"` and `name ?? "VSlot"` as cs:30-33, 56-59
    let c = ctx.clone();
    set_method(
        &table,
        "SetCharacter",
        lua.create_function(
            move |_, (_this, slot, value): (Value, i64, Option<String>)| {
                write(&c, "SetCharacter", slot, |s| {
                    s.character = value.unwrap_or_else(|| "None".into())
                });
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetPuchichara",
        lua.create_function(
            move |_, (_this, slot, value): (Value, i64, Option<String>)| {
                write(&c, "SetPuchichara", slot, |s| {
                    s.puchichara = value.unwrap_or_else(|| "None".into())
                });
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateName",
        lua.create_function(
            move |_, (_this, slot, value): (Value, i64, Option<String>)| {
                write(&c, "SetNameplateName", slot, |s| {
                    s.name = value.unwrap_or_else(|| "VSlot".into())
                });
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateTitle",
        lua.create_function(
            move |_, (_this, slot, value): (Value, i64, Option<String>)| {
                write(&c, "SetNameplateTitle", slot, |s| {
                    s.title = value.unwrap_or_default()
                });
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateDan",
        lua.create_function(
            move |_, (_this, slot, value): (Value, i64, Option<String>)| {
                write(&c, "SetNameplateDan", slot, |s| {
                    s.dan = value.unwrap_or_default()
                });
                Ok(())
            },
        )?,
    )?;

    // SetNameplateById (cs:96-103): the catalogue's title, type and lang rarity; an unknown id shows the plate without a
    // title (the C# defaults TitleType 0 and rarity 1 stand)
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateById",
        lua.create_function(move |_, (_this, slot, id): (Value, i64, Value)| {
            let key = crate::api::savefile::nameplate_key(&id);
            let (title, plate_type, rarity) = match nameplate_row(&c, &key) {
                Some((title, plate_type, rarity)) => (title, plate_type, rarity as i64),
                None => (String::new(), 0, 1),
            };
            write(&c, "SetNameplateById", slot, move |s| {
                s.title_id = key;
                s.title = title;
                s.title_type = plate_type;
                s.title_rarity = rarity;
            });
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateType",
        lua.create_function(move |_, (_this, slot, value): (Value, i64, i64)| {
            write(&c, "SetNameplateType", slot, |s| s.title_type = value);
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateRarity",
        lua.create_function(move |_, (_this, slot, value): (Value, i64, i64)| {
            write(&c, "SetNameplateRarity", slot, |s| s.title_rarity = value);
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateDanType",
        lua.create_function(move |_, (_this, slot, value): (Value, i64, i64)| {
            write(&c, "SetNameplateDanType", slot, |s| s.dan_type = value);
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetNameplateDanGold",
        lua.create_function(move |_, (_this, slot, value): (Value, i64, bool)| {
            write(&c, "SetNameplateDanGold", slot, |s| s.dan_gold = value);
            Ok(())
        })?,
    )?;

    // MountSlot(playerSpot, slotInfo) (cs:106), refused in a read-only module like the setters
    let c = ctx.clone();
    set_method(
        &table,
        "MountSlot",
        lua.create_function(move |_, (_this, spot, info): (Value, i64, String)| {
            if blocked(&c, "MountSlot") {
                return Ok(());
            }
            mount(c.world(), spot, &info)
        })?,
    )?;

    lua.globals().set("VIRTUALSLOTS", table)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_strings_parse_as_the_source_does() {
        // TryParseSaveSlot (cs:215-225) accepts 1P..5P only; GetVirtualData (cs:204-212) V1..V5 and AI
        assert_eq!(save_slot("1P"), Some(0));
        assert_eq!(save_slot("5P"), Some(4));
        assert_eq!(save_slot("6P"), None);
        assert_eq!(save_slot("V1"), None);
        assert_eq!(virtual_slot("V5"), Some(4));
        assert_eq!(virtual_slot("AI"), None);
        assert_eq!(virtual_slot("V6"), None);
    }

    #[test]
    fn a_fresh_virtual_slot_has_the_source_defaults() {
        // CVirtualSlotData (cs:7-15) and SaveFile.Data (cs:206-230)
        let slot = VirtualSlot::default();
        assert_eq!(
            (slot.character.as_str(), slot.name.as_str()),
            ("None", "VSlot")
        );
        assert_eq!(
            (
                slot.title_type,
                slot.title_rarity,
                slot.dan_type,
                slot.dan_gold
            ),
            (0, 1, 0, false)
        );
    }
}
