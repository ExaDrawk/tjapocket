//! `DANBUILDER` (LuaDanBuildFunc.cs): a dan assembled from the songs a script adds, mounted for the play.
//!
//! The course itself is made by `tja_core::dan_builder`; this module holds what the script set and reads the charts
//! (`Mount`, cs:113-131). A read-only module cannot mount (cs:114).

use std::cell::RefCell;

use mlua::{Lua, Result, Value};
use tja_core::dan_builder::{build_dan, DanBuilderMeta, DanBuilderSong};
use tja_core::{DanExam, DanExamType, DanTickColor, ParseOptions};

use crate::api::songs::{node_arg, node_value, SongMountState, SongNode};
use crate::ctx::Ctx;

/// `CExamInfo.cMaxExam`: the exam slots 1..=7.
const EXAM_SLOTS: usize = 7;

/// The plate and the global exams (`SetTitle` … `SetGlobalExam`). The defaults are the C# ones (cs:28-33, 100-105).
struct Metadata {
    title: String,
    subtitle: String,
    tick: i32,
    tick_color: DanTickColor,
    global_exams: [Option<DanExam>; EXAM_SLOTS],
}

impl Default for Metadata {
    fn default() -> Self {
        Self {
            title: "Dynamic Dan".into(),
            subtitle: String::new(),
            tick: 2,
            tick_color: DanTickColor::WHITE,
            global_exams: Default::default(),
        }
    }
}

/// One `AddSong`: the song node, its difficulty (0-based) and the exams the script set for it.
struct AddedSong {
    node: std::rc::Rc<SongNode>,
    difficulty: i64,
    exams: [Option<DanExam>; EXAM_SLOTS],
}

/// The state of the script's DANBUILDER (`LuaDanBuildFunc`'s fields), one per world.
#[derive(Default)]
pub struct DanBuilderState {
    meta: RefCell<Metadata>,
    songs: RefCell<Vec<AddedSong>>,
}

/// `ExamTypeFromString` (LuaDanBuildFunc.cs:787-799). Unknown names are the gauge exam.
fn exam_kind(name: &str) -> DanExamType {
    match name.to_ascii_lowercase().as_str() {
        "judgeperfect" | "jp" => DanExamType::JudgePerfect,
        "judgegood" | "jg" => DanExamType::JudgeGood,
        "judgebad" | "jb" => DanExamType::JudgeBad,
        "score" | "s" => DanExamType::Score,
        "roll" | "r" => DanExamType::Roll,
        "hit" | "h" => DanExamType::Hit,
        "combo" | "c" => DanExamType::Combo,
        "accuracy" | "a" => DanExamType::Accuracy,
        "judgeadlib" | "ja" => DanExamType::JudgeAlib,
        "judgemine" | "jm" => DanExamType::JudgeMine,
        _ => DanExamType::Gauge,
    }
}

/// `MakeDanC` (LuaDanBuildFunc.cs:780-785): the exam of a slot, its two borders and the side they count.
fn exam(slot: i64, kind: &str, red: i64, gold: i64, less: bool) -> DanExam {
    DanExam {
        slot: slot as i32,
        individual: false,
        kind: exam_kind(kind),
        red_value: red as i32,
        gold_value: gold as i32,
        less,
    }
}

fn rgb(r: i64, g: i64, b: i64) -> DanTickColor {
    let channel = |value: i64| value.clamp(0, 255) as u32;
    DanTickColor::from((channel(r) << 16) | (channel(g) << 8) | channel(b))
}

/// `Mount` (cs:113-131): builds the dan from the added songs and mounts it. Returns false when the module is read-only,
/// no song is added or none of them can be read (`DANBUILDER.Mount`'s failure path, cs:127-130).
fn mount(ctx: &Ctx) -> Result<bool> {
    if !ctx.writable() {
        ctx.block_write("DANBUILDER.Mount");
        return Ok(false);
    }
    let world = ctx.world();
    let state = world.state::<DanBuilderState>();
    let songs = state.songs.borrow();
    if songs.is_empty() {
        return Ok(false);
    }
    let mut parts = Vec::new();
    for added in songs.iter() {
        // a node without a chart of its difficulty, or whose file is gone, adds nothing (cs:198-204)
        let Some(chart) = added.node.dan_chart(added.difficulty) else {
            continue;
        };
        let Ok(bytes) = std::fs::read(&chart.path) else {
            continue;
        };
        let difficulty = added.difficulty as i32;
        let song = match tja_core::parse_with(
            &tja_core::decode(&bytes),
            ParseOptions::new(&chart.path.to_string_lossy()),
        ) {
            Ok(song) => song,
            Err(error) => {
                ctx.pop_error(format!("[DanBuilder] Mount failed: {error}"));
                return Ok(false);
            }
        };
        let Some((level, level_decimal, score_init, score_diff)) = song
            .courses
            .iter()
            .find(|course| course.course.index == difficulty)
            .map(|course| {
                (
                    course.level,
                    course.level_decimal.unwrap_or(f64::from(course.level)),
                    course.score_init,
                    course.score_diff,
                )
            })
        else {
            continue;
        };
        let file_name = chart
            .wave
            .as_deref()
            .map(|wave| wave.to_string_lossy().into_owned())
            .unwrap_or_default();
        parts.push(DanBuilderSong {
            song,
            difficulty,
            title: chart.title,
            subtitle: chart.subtitle,
            genre: chart.genre,
            file_name,
            level,
            level_decimal,
            score_init,
            score_diff,
            exams: added.exams.iter().flatten().cloned().collect(),
        });
    }
    if parts.is_empty() {
        return Ok(false);
    }
    let meta = state.meta.borrow();
    let settings = DanBuilderMeta {
        title: meta.title.clone(),
        subtitle: meta.subtitle.clone(),
        tick: meta.tick,
        tick_color: meta.tick_color,
        global_exams: meta.global_exams.iter().flatten().cloned().collect(),
    };
    match build_dan(&parts, &settings) {
        Ok(song) => {
            world.state::<SongMountState>().mount_dan_builder(song);
            Ok(true)
        }
        Err(error) => {
            ctx.pop_error(format!("[DanBuilder] Mount failed: {error}"));
            Ok(false)
        }
    }
}

fn set_method(table: &mlua::Table, name: &str, function: impl mlua::IntoLua) -> Result<()> {
    table.set(name, function)
}

/// `DANBUILDER` (LuaDanBuildFunc.cs:40-131): the table of the script's dan builder, called with `:`.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    set_method(
        &table,
        "Clear",
        lua.create_function(move |_, _this: Value| {
            let state = c.world().state::<DanBuilderState>();
            *state.meta.borrow_mut() = Metadata::default();
            state.songs.borrow_mut().clear();
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetTitle",
        lua.create_function(move |_, (_this, title): (Value, String)| {
            c.world().state::<DanBuilderState>().meta.borrow_mut().title = title;
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetSubtitle",
        lua.create_function(move |_, (_this, subtitle): (Value, String)| {
            c.world()
                .state::<DanBuilderState>()
                .meta
                .borrow_mut()
                .subtitle = subtitle;
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetDanTick",
        lua.create_function(move |_, (_this, tick): (Value, i64)| {
            c.world().state::<DanBuilderState>().meta.borrow_mut().tick = tick as i32;
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetDanTickColor",
        lua.create_function(move |_, (_this, r, g, b): (Value, i64, i64, i64)| {
            c.world()
                .state::<DanBuilderState>()
                .meta
                .borrow_mut()
                .tick_color = rgb(r, g, b);
            Ok(())
        })?,
    )?;
    // the genre plate's title and colour are accepted; the Pocket play has no genre plate for a built dan yet
    set_method(
        &table,
        "SetGenreTitle",
        lua.create_function(|_, (_this, _title): (Value, Option<String>)| Ok(()))?,
    )?;
    set_method(
        &table,
        "SetGenreColor",
        lua.create_function(|_, (_this, _r, _g, _b): (Value, i64, i64, i64)| Ok(()))?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetGlobalExam",
        lua.create_function(
            move |_, (_this, slot, kind, red, gold, less): (Value, i64, String, i64, i64, bool)| {
                // slot is 1-based (1-7); a slot out of range is ignored (cs:77-79)
                if (1..=EXAM_SLOTS as i64).contains(&slot) {
                    c.world()
                        .state::<DanBuilderState>()
                        .meta
                        .borrow_mut()
                        .global_exams[slot as usize - 1] = Some(exam(slot, &kind, red, gold, less));
                }
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SetPerSongExam",
        lua.create_function(
            move |_,
                  (_this, song, slot, kind, red, gold, less): (
                Value,
                i64,
                i64,
                String,
                i64,
                i64,
                bool,
            )| {
                // the song index is 0-based like the song list; the slot 1-based (cs:87-93)
                let state = c.world().state::<DanBuilderState>();
                let mut songs = state.songs.borrow_mut();
                if (1..=EXAM_SLOTS as i64).contains(&slot) && song >= 0 {
                    if let Some(added) = songs.get_mut(song as usize) {
                        added.exams[slot as usize - 1] = Some(exam(slot, &kind, red, gold, less));
                    }
                }
                Ok(())
            },
        )?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "AddSong",
        lua.create_function(move |_, (_this, node, difficulty): (Value, Value, i64)| {
            let node = node_arg(&node)?;
            c.world()
                .state::<DanBuilderState>()
                .songs
                .borrow_mut()
                .push(AddedSong {
                    node,
                    difficulty,
                    exams: Default::default(),
                });
            Ok(())
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "SongCount",
        lua.create_function(move |_, _this: Value| {
            Ok(c.world().state::<DanBuilderState>().songs.borrow().len() as i64)
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetSong",
        lua.create_function(move |lua, (_this, index): (Value, i64)| {
            let node = usize::try_from(index).ok().and_then(|index| {
                c.world()
                    .state::<DanBuilderState>()
                    .songs
                    .borrow()
                    .get(index)
                    .map(|added| added.node.clone())
            });
            node_value(lua, node)
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "GetSongDiff",
        lua.create_function(move |_, (_this, index): (Value, i64)| {
            let difficulty = usize::try_from(index).ok().and_then(|index| {
                c.world()
                    .state::<DanBuilderState>()
                    .songs
                    .borrow()
                    .get(index)
                    .map(|added| added.difficulty)
            });
            Ok(difficulty.unwrap_or(-1))
        })?,
    )?;
    let c = ctx.clone();
    set_method(
        &table,
        "Mount",
        lua.create_function(move |_, _this: Value| mount(&c))?,
    )?;

    lua.globals().set("DANBUILDER", table)
}
