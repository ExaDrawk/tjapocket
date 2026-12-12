//! The skin-facing nameplate and hitsound catalogues used by the Customize activity.

use std::cell::OnceCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mlua::{Lua, Result, Table, UserData, UserDataFields, UserDataMethods, Value};
use serde_json::Value as Json;

use crate::api::character::{localized, read_content_json};
use crate::api::unlock::{UnlockConditionHandle, UnlockRaw};
use crate::ctx::Ctx;
use crate::world::Env;

#[derive(Default)]
struct Nameplate {
    id: String,
    title: String,
    plate_type: i64,
    rarity: usize,
    pack: String,
    pack_name: String,
    /// The `unlock` object's condition, when the nameplate has one.
    unlock: Option<Arc<UnlockRaw>>,
}

const RARITIES: &[&str] = &[
    "Poor",
    "Common",
    "Uncommon",
    "Rare",
    "Epic",
    "Legendary",
    "Mythical",
];

impl Nameplate {
    fn table(&self, lua: &Lua, ctx: &Ctx) -> Result<Table> {
        let row = lua.create_table()?;
        row.set("Id", self.id.as_str())?;
        row.set("Title", self.title.as_str())?;
        row.set("Type", self.plate_type)?;
        row.set("Rarity", RARITIES[self.rarity])?;
        row.set("RarityInt", self.rarity)?;
        row.set("Pack", self.pack.as_str())?;
        row.set("PackName", self.pack_name.as_str())?;
        row.set(
            "UnlockCondition",
            UnlockConditionHandle::new(ctx, self.unlock.clone()),
        )?;
        Ok(row)
    }
}

struct Hitsound {
    folder: String,
    label: String,
    dir: PathBuf,
}

impl Hitsound {
    fn table(&self, lua: &Lua) -> Result<Table> {
        let row = lua.create_table()?;
        row.set("FolderName", self.folder.as_str())?;
        row.set("DisplayName", self.label.as_str())?;
        for (field, stem) in [("DonPath", "dong"), ("KaPath", "ka")] {
            let ogg = self.dir.join(format!("{stem}.ogg"));
            let path = if ogg.is_file() {
                ogg
            } else {
                self.dir.join(format!("{stem}.wav"))
            };
            row.set(field, path.to_string_lossy().as_ref())?;
        }
        Ok(row)
    }
}

#[derive(Default)]
struct Catalogs {
    nameplates: OnceCell<Vec<Nameplate>>,
    hitsounds: OnceCell<Vec<Hitsound>>,
}
crate::single_thread!(Catalogs);

fn directories(path: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(path) else {
        return Vec::new();
    };
    let mut dirs: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    dirs.sort();
    dirs
}

fn nameplates(env: &Env) -> Vec<Nameplate> {
    let mut folders = Vec::new();
    if let Some(root) = env.global_dir.as_deref().and_then(Path::parent) {
        folders.push((root.join("Databases/Nameplates"), true));
    }
    folders.push((env.skin_dir.join("Nameplates"), false));
    if let Some(global) = &env.global_dir {
        folders.extend(
            directories(&global.join("Nameplates"))
                .into_iter()
                .map(|dir| (dir, false)),
        );
    }

    let mut entries = Vec::new();
    let mut packs = HashSet::new();
    let mut ids = HashSet::new();
    for (dir, base) in folders {
        let json = read_content_json(&dir.join("Nameplates.json"));
        let Some(rows) = json
            .as_ref()
            .and_then(|doc| doc.get("nameplates"))
            .and_then(Json::as_array)
        else {
            continue;
        };
        let pack = if base {
            "opentaiko"
        } else {
            json.as_ref()
                .and_then(|doc| doc.get("pack"))
                .and_then(Json::as_str)
                .unwrap_or_default()
        };
        if pack.is_empty()
            || !pack
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            || (!base && pack == "opentaiko")
            || !packs.insert(pack.to_owned())
        {
            continue;
        }
        let pack_name = localized(&json, "name", &env.lang);
        let locale = read_content_json(&dir.join("Lang").join(format!("{}.json", env.lang)));
        for row in rows {
            let Some(key) = row
                .get("key")
                .and_then(Json::as_str)
                .filter(|key| !key.is_empty())
            else {
                continue;
            };
            let Some(title) = row.get("title").and_then(Json::as_str) else {
                continue;
            };
            let id = if base {
                key.to_owned()
            } else {
                format!("{pack}:{key}")
            };
            if !ids.insert(id.clone()) {
                continue;
            }
            let title = locale
                .as_ref()
                .and_then(|locale| locale.get(key))
                .and_then(Json::as_str)
                .unwrap_or(title);
            entries.push(Nameplate {
                id,
                title: title.to_owned(),
                plate_type: row.get("type").and_then(Json::as_i64).unwrap_or(0),
                rarity: row
                    .get("rarity")
                    .and_then(Json::as_str)
                    .and_then(|rarity| RARITIES.iter().position(|name| *name == rarity))
                    .unwrap_or(1),
                pack: if base { String::new() } else { pack.to_owned() },
                pack_name: if pack_name.is_empty() {
                    pack.to_owned()
                } else {
                    pack_name.clone()
                },
                unlock: row
                    .get("unlock")
                    .and_then(UnlockRaw::from_json)
                    .filter(|raw| !raw.condition.is_empty())
                    .map(Arc::new),
            });
        }
    }
    entries
}

fn hitsounds(env: &Env) -> Vec<Hitsound> {
    let Some(global) = &env.global_dir else {
        return Vec::new();
    };
    directories(&global.join("HitSounds"))
        .into_iter()
        .filter_map(|dir| {
            let folder = dir.file_name()?.to_str()?.to_owned();
            let label = localized(
                &read_content_json(&dir.join("HitSounds.json")),
                "name",
                &env.lang,
            );
            Some(Hitsound {
                label: if label.is_empty() {
                    folder.clone()
                } else {
                    label
                },
                folder,
                dir,
            })
        })
        .collect()
}

struct Nameplates(Ctx);
crate::single_thread!(Nameplates);
unsafe impl Sync for Nameplates {}

impl Nameplates {
    fn with<T>(&self, f: impl FnOnce(&[Nameplate]) -> T) -> T {
        let world = self.0.world();
        f(world
            .state::<Catalogs>()
            .nameplates
            .get_or_init(|| nameplates(&world.env())))
    }
}

impl UserData for Nameplates {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.with(|rows| rows.len())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetByIndex", |lua, this, index: i64| {
            this.with(|rows| {
                rows.get(index as usize)
                    .map(|row| row.table(lua, &this.0))
                    .transpose()
            })
        });
        methods.add_method("GetById", |lua, this, id: Value| {
            let key = super::savefile::nameplate_key(&id);
            this.with(|rows| {
                rows.iter()
                    .find(|row| row.id == key)
                    .map(|row| row.table(lua, &this.0))
                    .transpose()
            })
        });
        methods.add_method("GetAll", |lua, this, ()| {
            this.with(|rows| {
                rows.iter()
                    .map(|row| row.table(lua, &this.0))
                    .collect::<Result<Vec<_>>>()
            })
        });
        methods.add_method("FindWhere", |lua, this, predicate: mlua::Function| {
            this.with(|rows| {
                let mut found = Vec::new();
                for row in rows {
                    let entry = row.table(lua, &this.0)?;
                    if matches!(
                        predicate.call::<Value>(entry.clone())?,
                        Value::Boolean(true)
                    ) {
                        found.push(entry);
                    }
                }
                Ok(found)
            })
        });
    }
}

struct Hitsounds(Ctx);
crate::single_thread!(Hitsounds);
unsafe impl Sync for Hitsounds {}

impl Hitsounds {
    fn with<T>(&self, f: impl FnOnce(&[Hitsound]) -> T) -> T {
        let world = self.0.world();
        f(world
            .state::<Catalogs>()
            .hitsounds
            .get_or_init(|| hitsounds(&world.env())))
    }
}

impl UserData for Hitsounds {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Count", |_, this| Ok(this.with(|rows| rows.len())));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetByIndex", |lua, this, index: i64| {
            this.with(|rows| {
                rows.get(index as usize)
                    .map(|row| row.table(lua))
                    .transpose()
            })
        });
        methods.add_method("GetByName", |lua, this, name: String| {
            this.with(|rows| {
                rows.iter()
                    .find(|row| row.folder.eq_ignore_ascii_case(&name))
                    .map(|row| row.table(lua))
                    .transpose()
            })
        });
    }
}

/// The catalogue row of a nameplate key (`DBNameplateUnlockables.data[key]`, LuaNameplate.cs:37-38): its title, plate
/// type, and rarity, which is the index in `RARITIES` and so the lang int (Poor 0, Common 1, HRarity.cs:14-18).
pub(super) fn nameplate_row(ctx: &Ctx, key: &str) -> Option<(String, i64, usize)> {
    Nameplates(ctx.clone()).with(|rows| {
        rows.iter()
            .find(|row| row.id == key)
            .map(|row| (row.title.clone(), row.plate_type, row.rarity))
    })
}

pub(super) fn equipped_nameplate(lua: &Lua, ctx: &Ctx, id: &str) -> Result<Table> {
    Nameplates(ctx.clone()).with(|rows| {
        rows.iter()
            .find(|row| row.id == id)
            .unwrap_or(&Nameplate {
                rarity: 1,
                ..Default::default()
            })
            .table(lua, ctx)
    })
}

pub(super) fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    lua.globals()
        .set("NAMEPLATESLIST", Nameplates(ctx.clone()))?;
    lua.globals().set("HITSOUNDSLIST", Hitsounds(ctx.clone()))
}
