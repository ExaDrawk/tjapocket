//! Safe no-op tables for the APIs Android has no implementation for (NET, AVIUTL2, 3D,
//! physics, colliders, pathfinding, heightmaps, Discord presence). VIDEO lives in `api/video.rs`.
//!
//! A skin must keep running when these globals exist but do nothing: every member access answers a
//! callable that returns nil, every call is ignored, and `Create*`/`Load*`/`New*` answer a no-op
//! object of the same kind so `local v = VIDEO:CreateVideo(p); v:Start()` stays harmless.
//!
//! The few members whose *result* is inspected take a neutral value instead (`IsFinished` → true,
//! `Width` → 0, `Connected` → false), so the calling script takes its "nothing to play / not
//! connected" path rather than holding a black screen or comparing nil with a number. Sources:
//! `Lua/Classes/LuaVideo.cs`, `Lua/Networking/LuaNetworking.cs`, `Lua/Classes/LuaAviUtl2.cs`,
//! `Lua/3D/Lua3DScene.cs`, `Lua/Classes/LuaHeightmap.cs`, `Lua/3D/Physics/PhysicsWorld.cs`,
//! `Lua/Classes/LuaDiscord.cs`.

use mlua::{Lua, MultiValue, Result, Table, Value};

use crate::ctx::Ctx;

/// What a member answers when it is not a plain nil.
#[derive(Clone, Copy)]
enum Neutral {
    Nil,
    /// `-1`: C#'s "not loaded" measure (LuaVideo.Width/Height).
    NegativeOne,
    /// `1`: C#'s `LuaVideo.Duration ?? 1`.
    One,
    Zero,
    True,
    False,
    /// `""` — a handle a script concatenates or compares with a string.
    EmptyString,
    /// `"[]"` — an empty JSON array for `JSONLOADER:JsonParseStringAny(...)`.
    EmptyJsonArray,
    /// A fresh no-op object shaped by [`NoOpShape::object`].
    Object,
}

/// One no-op table: value members, call results and the kind of object its factories make.
struct NoOpShape {
    /// Read as a property (`video.Duration`), never called.
    values: &'static [(&'static str, Neutral)],
    /// Called (`video:IsFinished()`); the neutral is the call's result.
    results: &'static [(&'static str, Neutral)],
    /// The object `Create*`/`Load*`/`New*` members hand out (`None`: a plain no-op object).
    object: Option<&'static NoOpShape>,
}

impl NoOpShape {
    fn object_shape(&self) -> &'static NoOpShape {
        self.object.unwrap_or(&PLAIN)
    }
}

/// A no-op object that is neither a video nor a 3D model: every member is a call.
static PLAIN: NoOpShape = NoOpShape {
    values: &[],
    results: &[],
    object: None,
};

/// `LuaVideoFunc`'s objects: a decoder that never produces a frame reports itself finished (a
/// deliberate Android no-op so `cutscene`/`video_player` advance instead of holding a black screen)
/// and measures itself like C#'s unloaded video (`LuaVideo.Width/Height ?? -1`, `Duration ?? 1`).
static VIDEO_OBJECT: NoOpShape = NoOpShape {
    values: &[
        ("Width", Neutral::NegativeOne),
        ("Height", Neutral::NegativeOne),
        ("Duration", Neutral::One),
        ("Texture", Neutral::Nil),
    ],
    results: &[
        ("IsFinished", Neutral::True),
        ("GetTimestampMs", Neutral::Zero),
        ("GetPlayPosition", Neutral::Zero),
    ],
    object: None,
};

static SCENE3D: NoOpShape = NoOpShape {
    values: &[],
    results: &[("CreateScene", Neutral::Object)],
    object: None,
};

/// `LuaPhysicsFunc`: every body kind and the world itself are no-op objects.
static PHYSICS: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("NewWorld", Neutral::Object),
        ("NewCharacter", Neutral::Object),
        ("NewVehicle", Neutral::Object),
        ("NewRigid", Neutral::Object),
        ("NewBox", Neutral::Object),
        ("NewMeshCollider", Neutral::Object),
    ],
    object: None,
};

/// `LuaCollidersFunc`.
static COLLIDERS: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("Sphere", Neutral::Object),
        ("Box", Neutral::Object),
        ("Capsule", Neutral::Object),
        ("CapsuleY", Neutral::Object),
        ("Ray", Neutral::Object),
        ("Raycast", Neutral::NegativeOne),
    ],
    object: None,
};

/// `LuaPathfindFunc`.
static PATHFIND: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("NewGraph", Neutral::Object),
        ("CreateGraph", Neutral::Object),
    ],
    object: None,
};

/// `LuaModelFunc`.
static MODEL: NoOpShape = NoOpShape {
    values: &[],
    results: &[("Load", Neutral::Object)],
    object: None,
};

/// `LuaHeightmapFunc`.
static HEIGHTMAP: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("Load", Neutral::Object),
        ("LoadSplat", Neutral::Object),
        ("BuildTerrain", Neutral::Zero),
    ],
    object: None,
};

/// `LuaNetworking`: not connected, alone, no room — the lobby's offline path.
static NET: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("CreateRoom", Neutral::EmptyString),
        ("PeekStageId", Neutral::EmptyString),
        ("PeersJson", Neutral::EmptyJsonArray),
        ("SelfId", Neutral::Zero),
        ("HostRoleId", Neutral::Zero),
        ("PeerCount", Neutral::Zero),
        ("Connected", Neutral::False),
        ("IsHost", Neutral::False),
        ("HasHostRole", Neutral::False),
        ("Poll", Neutral::Nil),
    ],
    object: None,
};

static AVIUTL2: NoOpShape = NoOpShape {
    values: &[],
    results: &[
        ("LoadProjectFromAbsolutePath", Neutral::Object),
        ("LoadProject", Neutral::Object),
        ("CreateProject", Neutral::Object),
    ],
    object: Some(&VIDEO_OBJECT),
};

/// `LuaDiscordFunc` (Discord presence; only reachable on PC).
static DISCORD: NoOpShape = NoOpShape {
    values: &[],
    results: &[],
    object: None,
};

/// `LuaGlobalCamera` (`GLOBALCAMERA`, CLuaScript.cs:424): the camera of the 3D scene, which Android does not draw.
static GLOBALCAMERA: NoOpShape = NoOpShape {
    values: &[],
    results: &[],
    object: None,
};

static GLOBALS: &[(&str, &NoOpShape)] = &[
    ("SCENE3D", &SCENE3D),
    ("PHYSICS", &PHYSICS),
    ("COLLIDERS", &COLLIDERS),
    ("PATHFIND", &PATHFIND),
    ("MODEL", &MODEL),
    ("HEIGHTMAP", &HEIGHTMAP),
    ("NET", &NET),
    ("AVIUTL2", &AVIUTL2),
    ("DISCORD", &DISCORD),
    ("GLOBALCAMERA", &GLOBALCAMERA),
];

/// The globals this module substitutes on Android.
pub fn unsupported_globals() -> &'static [&'static str] {
    &[
        "SCENE3D",
        "PHYSICS",
        "COLLIDERS",
        "PATHFIND",
        "MODEL",
        "HEIGHTMAP",
        "NET",
        "AVIUTL2",
        "DISCORD",
        "GLOBALCAMERA",
    ]
}

fn neutral(lua: &Lua, shape: &'static NoOpShape, value: Neutral) -> Result<Value> {
    Ok(match value {
        Neutral::Nil => Value::Nil,
        Neutral::NegativeOne => Value::Integer(-1),
        Neutral::One => Value::Integer(1),
        Neutral::Zero => Value::Integer(0),
        Neutral::True => Value::Boolean(true),
        Neutral::False => Value::Boolean(false),
        Neutral::EmptyString => Value::String(lua.create_string("")?),
        Neutral::EmptyJsonArray => Value::String(lua.create_string("[]")?),
        Neutral::Object => Value::Table(no_op_table(lua, shape.object_shape())?),
    })
}

fn no_op_table(lua: &Lua, shape: &'static NoOpShape) -> Result<Table> {
    let table = lua.create_table()?;
    let meta = lua.create_table()?;

    // `__index`: known properties read their neutral value; every other name is a callable that
    // returns nil (or its declared result). The callable is cached on the table, so a member is
    // created once per table, not once per access.
    let index = lua.create_function(move |lua, (table, key): (Table, Value)| {
        let Value::String(key) = key else {
            return Ok(Value::Nil);
        };
        let name = key.to_string_lossy();
        if let Some((_, value)) = shape.values.iter().find(|(member, _)| *member == name) {
            return neutral(lua, shape, *value);
        }
        let result = shape
            .results
            .iter()
            .find(|(member, _)| *member == name)
            .map(|(_, value)| *value);
        let method = lua.create_function(move |lua, _args: MultiValue| match result {
            Some(value) => neutral(lua, shape, value),
            None => Ok(Value::Nil),
        })?;
        table.raw_set(key, method.clone())?;
        Ok(Value::Function(method))
    })?;
    meta.set("__index", index)?;

    // Arithmetic and comparisons answer 0 / true: 3D code does `model:GetBounds()` math and
    // `if mat >= 0` on values a missing API returned, and must not stop at "table with number".
    let zero = lua.create_function(|_, _: MultiValue| Ok(Value::Integer(0)))?;
    for operator in [
        "__add", "__sub", "__mul", "__div", "__idiv", "__mod", "__pow", "__unm", "__len",
    ] {
        meta.set(operator, zero.clone())?;
    }
    let true_ = lua.create_function(|_, _: MultiValue| Ok(Value::Boolean(true)))?;
    meta.set("__lt", true_.clone())?;
    meta.set("__le", true_)?;
    meta.set(
        "__concat",
        lua.create_function(|_, _args: (Value, Value)| Ok(String::new()))?,
    )?;
    meta.set(
        "__tostring",
        lua.create_function(|_, _: Value| Ok(String::new()))?,
    )?;

    table.set_metatable(Some(meta))?;
    Ok(table)
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    for &(name, shape) in GLOBALS {
        // never replace a real implementation (another group may provide the global)
        if !matches!(lua.globals().get::<Value>(name)?, Value::Nil) {
            continue;
        }
        lua.globals().set(name, no_op_table(lua, shape)?)?;
    }
    let _ = ctx;
    Ok(())
}
