//! OpenTaiko's unlock conditions: `CUnlockCondition` and its subclasses (Components/UnlockConditions),
//! `CUnlockConditionFactory`, the best-play records they count (`BestPlayRecords`,
//! `SaveFile.tFactorizeBestPlays`) and `LuaUnlockCondition` (Lua/Classes/LuaUnlockCondition.cs).
//!
//! Every Lua caller reaches a condition through the MyRoom screen, so the evaluation here is the MyRoom one.
//!
//! Differences that remain, and why:
//! - Songs: OpenTaiko reads `Databases/SongUnlockables.db3`, which the Pocket app does not ship. A song
//!   therefore has no condition, as a song missing from that table has none.
//! - Coin price of AND/OR combinations: OpenTaiko keeps `CoinStack` as a field that changes on every call
//!   (AndComb adds up, OrComb keeps the last value). Here each call computes the price from the children.
//! - Genre counts (`GenrePlays` and the rest) feed no condition, so they are not built.
//! - Global triggers and counters are the save's in-memory values (see `api::savefile`).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use mlua::{UserData, UserDataFields, UserDataMethods};
use serde_json::Value as Json;
use tja_library::score_store::ScoreStore;

use crate::api::savefile::SaveData;
use crate::ctx::Ctx;

/// `EClearStatus` (BestPlayRecords.cs): none, assisted clear, clear, full combo, perfect; TOTAL = 5.
const STATUS_NONE: i64 = 0;
const STATUS_CLEAR: i64 = 2;
const STATUS_FC: i64 = 3;
const STATUS_PERFECT: i64 = 4;
const STATUS_TOTAL: i64 = 5;
/// `Difficulty` of the charts a Pocket store holds: Easy, Normal, Hard, Oni, Edit (ura).
const DIFF_EASY: i64 = 0;
const DIFF_ONI: i64 = 3;
const DIFF_EDIT: i64 = 4;
/// `CBestPlayRecord`'s defaults for a chart the library does not list.
const DEFAULT_LEVEL: i32 = 8;
const DEFAULT_GENRE: &str = "none";

// ---------------------------------------------------------------------------------------------
// Raw conditions (CUnlockConditionFactory.UnlockConditionJsonRaw)
// ---------------------------------------------------------------------------------------------

/// The condition kinds of `CUnlockConditionFactory.GenerateUnlockObjectFromJsonRaw`. An unknown id is
/// `CUnlockError`, whose id is "error".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ch,
    Cs,
    Cm,
    Ce,
    Sd,
    Dp,
    Lp,
    Sp,
    Sg,
    Sc,
    Tp,
    Ap,
    Aw,
    Ig,
    Gt,
    Gc,
    AndComb,
    OrComb,
    Error,
}

impl Kind {
    pub fn from_id(id: &str) -> Kind {
        match id {
            "ch" => Kind::Ch,
            "cs" => Kind::Cs,
            "cm" => Kind::Cm,
            "ce" => Kind::Ce,
            "sd" => Kind::Sd,
            "dp" => Kind::Dp,
            "lp" => Kind::Lp,
            "sp" => Kind::Sp,
            "sg" => Kind::Sg,
            "sc" => Kind::Sc,
            "tp" => Kind::Tp,
            "ap" => Kind::Ap,
            "aw" => Kind::Aw,
            "ig" => Kind::Ig,
            "gt" => Kind::Gt,
            "gc" => Kind::Gc,
            "andcomb" => Kind::AndComb,
            "orcomb" => Kind::OrComb,
            _ => Kind::Error,
        }
    }

    /// `ConditionId`.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Ch => "ch",
            Kind::Cs => "cs",
            Kind::Cm => "cm",
            Kind::Ce => "ce",
            Kind::Sd => "sd",
            Kind::Dp => "dp",
            Kind::Lp => "lp",
            Kind::Sp => "sp",
            Kind::Sg => "sg",
            Kind::Sc => "sc",
            Kind::Tp => "tp",
            Kind::Ap => "ap",
            Kind::Aw => "aw",
            Kind::Ig => "ig",
            Kind::Gt => "gt",
            Kind::Gc => "gc",
            Kind::AndComb => "andcomb",
            Kind::OrComb => "orcomb",
            Kind::Error => "error",
        }
    }

    /// `RequiredArgCount`.
    pub fn required_args(self) -> usize {
        match self {
            Kind::Ch
            | Kind::Cs
            | Kind::Cm
            | Kind::Ce
            | Kind::Tp
            | Kind::Ap
            | Kind::Aw
            | Kind::Gt
            | Kind::Gc => 1,
            Kind::Sd | Kind::Sp | Kind::Sg | Kind::Sc => 2,
            Kind::Dp | Kind::Lp => 3,
            Kind::Ig | Kind::AndComb | Kind::OrComb | Kind::Error => 0,
        }
    }
}

/// `UnlockConditionJsonRaw`: the `unlock` object of Nameplates.json, or the Unlock.json of a character.
#[derive(Clone, Debug, PartialEq)]
pub struct UnlockRaw {
    pub condition: String,
    pub values: Vec<i64>,
    /// `Type`: the comparison ("me" by default; "l", "le", "e", "m", "d").
    pub requirement: String,
    pub references: Vec<String>,
    /// `custom_unlock_text`, a CLocalizationData object.
    pub custom_text: Option<Json>,
    pub hidden_index: i64,
    pub rarity: Option<String>,
}

impl UnlockRaw {
    /// Reads the raw condition from a JSON object, with the C# constructor defaults for a missing field
    /// (values [0], type "me", references [""]).
    pub fn from_json(value: &Json) -> Option<UnlockRaw> {
        let object = value.as_object()?;
        let condition = object
            .get("condition")
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned();
        let values = match object.get("values").and_then(Json::as_array) {
            Some(items) => items
                .iter()
                .filter_map(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
                .collect(),
            None => vec![0],
        };
        let requirement = object
            .get("type")
            .and_then(Json::as_str)
            .unwrap_or("me")
            .to_owned();
        let references = match object.get("references").and_then(Json::as_array) {
            Some(items) => items
                .iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect(),
            None => vec![String::new()],
        };
        let custom_text = object.get("custom_unlock_text").cloned();
        let hidden_index = object
            .get("hidden_index")
            .and_then(Json::as_i64)
            .unwrap_or(0)
            .clamp(0, 3);
        let rarity = object
            .get("rarity")
            .and_then(Json::as_str)
            .filter(|rarity| !rarity.trim().is_empty())
            .map(str::to_owned);
        Some(UnlockRaw {
            condition,
            values,
            requirement,
            references,
            custom_text,
            hidden_index,
            rarity,
        })
    }

    pub fn kind(&self) -> Kind {
        Kind::from_id(&self.condition)
    }

    fn value(&self, index: usize) -> Option<i64> {
        self.values.get(index).copied()
    }

    fn reference(&self, index: usize) -> &str {
        self.references.get(index).map_or("", String::as_str)
    }

    /// The combined conditions' children: each reference is a JSON text (`ChildrenCondition`).
    fn children(&self) -> Vec<UnlockRaw> {
        self.references
            .iter()
            .filter_map(|text| {
                serde_json::from_str::<Json>(text)
                    .ok()
                    .and_then(|value| UnlockRaw::from_json(&value))
            })
            .collect()
    }

    /// The custom text's strings (`CustomText.Strings`), when it has any.
    fn custom_strings(&self) -> Option<&serde_json::Map<String, Json>> {
        let object = self.custom_text.as_ref()?.as_object()?;
        let strings = object
            .get("strings")
            .and_then(Json::as_object)
            .unwrap_or(object);
        (!strings.is_empty()).then_some(strings)
    }

    /// `CustomText.GetString(fallback)`: the language's text, then "default", then the fallback.
    fn custom_or(&self, lang: &str, fallback: String) -> String {
        let Some(strings) = self.custom_strings() else {
            return fallback;
        };
        strings
            .get(lang)
            .or_else(|| strings.get("default"))
            .and_then(Json::as_str)
            .map_or(fallback, str::to_owned)
    }
}

// ---------------------------------------------------------------------------------------------
// Best-play records (BestPlayRecords.tGenerateBestPlayStats, SaveFile.tFactorizeBestPlays)
// ---------------------------------------------------------------------------------------------

/// One chart of the library, as the conditions see it: a course of a chart file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartFact {
    /// The store key of the chart file (`score_store::chart_key`).
    pub key: String,
    /// The course index (Easy 0 .. Edit 4).
    pub course: usize,
    pub unique_id: String,
    pub title: String,
    pub genre: String,
    pub charter: String,
    pub level: i32,
}

/// `CBestPlayRecord` for one chart and course: the best of its play records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChartBest {
    /// `ClearStatus` as stored: -1 none .. 3 perfect.
    pub clear: i64,
    /// `ScoreRank`: -1 none, else the highest rank threshold reached.
    pub rank: i64,
    /// `HighScore`.
    pub score: i64,
    /// `PlayCount`, summed over the records of the chart and course (`LuaBestScoreInfo.PlayCount`).
    pub play_count: i64,
    pub genre: String,
    pub charter: String,
    pub level: i32,
}

/// `CSongSelectTableEntry` for one song: its best figures by difficulty (C# indexes 0..6), as the song
/// select's `LuaBestScoreInfo` reads them. Ranks and clear statuses carry C#'s "+1" (0 = none).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongSelectEntry {
    pub clear_statuses: [i64; 7],
    pub score_ranks: [i64; 7],
    pub high_score: [i64; 7],
    pub played: [bool; 7],
}

/// `Plays`, `Clears`, `FCs`, `Perfects` counted by one key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub plays: i64,
    pub clears: i64,
    pub fcs: i64,
    pub perfects: i64,
}

impl Counts {
    /// `InitOrAddDict` for each of the four counters a rounded clear status reaches.
    fn add(&mut self, status: i64) {
        self.plays += 1;
        if status >= STATUS_CLEAR {
            self.clears += 1;
        }
        if status >= STATUS_FC {
            self.fcs += 1;
        }
        if status == STATUS_PERFECT {
            self.perfects += 1;
        }
    }

    /// The counter a condition asks for (`GetNeededStatus`-style branches of the C# conditions).
    fn pick(&self, status: i64) -> i64 {
        if status == STATUS_NONE {
            self.plays
        } else if status <= STATUS_CLEAR {
            self.clears
        } else if status == STATUS_FC {
            self.fcs
        } else {
            self.perfects
        }
    }
}

/// `CBestPlayStats` (the fields the conditions read).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BestPlayStats {
    /// `DistinctPlays`, `DistinctClears`, `DistinctFCs`, `DistinctPerfects`.
    pub distinct: Counts,
    /// `ClearStatuses[difficulty][status]` with the rounded status (0 none .. 4 perfect).
    pub clear_statuses: [[i64; 5]; 5],
    /// `LevelPlays` .. `LevelPerfects`, by chart level.
    pub levels: BTreeMap<i32, Counts>,
    /// `SongGenre*`, over the best of each song.
    pub song_genres: BTreeMap<String, Counts>,
    /// `Charter*`, over the charts' charters (a comma separates several).
    pub charters: BTreeMap<String, Counts>,
}

impl BestPlayStats {
    /// `BestPlayRecords.tGenerateBestPlayStats` for the distinct charts and the distinct songs.
    fn from_charts(charts: &HashMap<(String, usize), ChartBest>) -> BestPlayStats {
        let mut stats = BestPlayStats::default();
        for ((_, difficulty), chart) in charts {
            if *difficulty as i64 > DIFF_EDIT {
                continue;
            }
            let status = (chart.clear + 1).clamp(STATUS_NONE, STATUS_PERFECT);
            stats.clear_statuses[*difficulty][status as usize] += 1;
            for charter in chart.charter.split(',') {
                stats
                    .charters
                    .entry(charter.to_owned())
                    .or_default()
                    .add(status);
            }
            stats.levels.entry(chart.level).or_default().add(status);
            stats.distinct.add(status);
        }
        // The songs: the best clear of a song's charts, with the genre of that chart.
        let mut songs: HashMap<&str, (i64, &str)> = HashMap::new();
        for ((unique_id, _), chart) in charts {
            let entry = songs
                .entry(unique_id.as_str())
                .or_insert((chart.clear, chart.genre.as_str()));
            if chart.clear > entry.0 {
                *entry = (chart.clear, chart.genre.as_str());
            }
        }
        for (clear, genre) in songs.values() {
            let status = (clear + 1).clamp(STATUS_NONE, STATUS_PERFECT);
            stats
                .song_genres
                .entry((*genre).to_owned())
                .or_default()
                .add(status);
        }
        stats
    }
}

/// A save's best-play data: the distinct charts, the statistics, the song-select table, and the song titles
/// for `sp` rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BestPlays {
    /// `bestPlaysDistinctCharts`: the best record per (chart unique id, difficulty).
    pub charts: HashMap<(String, usize), ChartBest>,
    pub stats: BestPlayStats,
    /// `songSelectTableEntries`: per chart unique id.
    pub song_select: HashMap<String, SongSelectEntry>,
    /// `CSongDict.tGetNodeFromID(id).ldTitle` for the library's songs.
    pub titles: HashMap<String, String>,
}

impl BestPlays {
    /// Builds the records from the score store and the library's charts. A stored course with no chart
    /// in the library keeps the C# defaults (genre "none", level 8, charter "none").
    pub fn build(store: &ScoreStore, facts: &[ChartFact]) -> BestPlays {
        let by_chart: HashMap<(&str, usize), &ChartFact> = facts
            .iter()
            .map(|fact| ((fact.key.as_str(), fact.course), fact))
            .collect();
        let mut titles = HashMap::new();
        for fact in facts {
            titles
                .entry(fact.unique_id.clone())
                .or_insert_with(|| fact.title.clone());
        }
        let mut charts: HashMap<(String, usize), ChartBest> = HashMap::new();
        for (key, courses) in &store.songs {
            for (course, best) in courses.iter().enumerate() {
                let Some(best) = best else { continue };
                let (unique_id, record) = match by_chart.get(&(key.as_str(), course)) {
                    Some(fact) => (
                        fact.unique_id.clone(),
                        ChartBest {
                            clear: best.clear as i64,
                            rank: best.rank as i64,
                            score: best.score,
                            play_count: i64::from(best.play_count),
                            genre: fact.genre.clone(),
                            charter: fact.charter.clone(),
                            level: fact.level,
                        },
                    ),
                    None => (
                        key.clone(),
                        ChartBest {
                            clear: best.clear as i64,
                            rank: best.rank as i64,
                            score: best.score,
                            play_count: i64::from(best.play_count),
                            genre: DEFAULT_GENRE.to_owned(),
                            charter: DEFAULT_GENRE.to_owned(),
                            level: DEFAULT_LEVEL,
                        },
                    ),
                };
                // One record per chart and difficulty: the best of them (SaveFile.tFactorizeBestPlays).
                match charts.get_mut(&(unique_id.clone(), course)) {
                    Some(previous) => {
                        previous.clear = previous.clear.max(record.clear);
                        previous.rank = previous.rank.max(record.rank);
                        previous.score = previous.score.max(record.score);
                        previous.play_count += record.play_count;
                    }
                    None => {
                        charts.insert((unique_id, course), record);
                    }
                }
            }
        }
        let stats = BestPlayStats::from_charts(&charts);
        // SaveFile.tFactorizeBestPlays: the song-select table, one entry per chart unique id.
        let mut song_select: HashMap<String, SongSelectEntry> = HashMap::new();
        for ((unique_id, difficulty), chart) in &charts {
            let entry = song_select.entry(unique_id.clone()).or_default();
            entry.clear_statuses[*difficulty] =
                entry.clear_statuses[*difficulty].max(chart.clear + 1);
            entry.score_ranks[*difficulty] = entry.score_ranks[*difficulty].max(chart.rank + 1);
            entry.high_score[*difficulty] = entry.high_score[*difficulty].max(chart.score);
            entry.played[*difficulty] = true;
        }
        BestPlays {
            charts,
            stats,
            song_select,
            titles,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Evaluation (CUnlockCondition.tConditionMet / tConditionMessage, MyRoom screen)
// ---------------------------------------------------------------------------------------------

/// What a condition reads: the player's save (`SaveFileInstances[player]`, the counts of `tConditionMet`),
/// the first slot's save (the messages read `SaveFileInstances[0]`), the language and the translator.
pub struct Cx<'a> {
    pub player: &'a SaveData,
    pub primary: &'a SaveData,
    pub lang: &'a str,
    pub text: &'a dyn Fn(&str, &[String]) -> String,
    /// The Internal screen (DBSongUnlockables' unlock sweep): coin conditions are never met by it, as
    /// `CUnlockCh.tConditionMet` returns false there (coins are paid for, not earned by a play).
    pub internal: bool,
}

impl Cx<'_> {
    fn t(&self, key: &str, args: &[String]) -> String {
        (self.text)(key, args)
    }

    fn t0(&self, key: &str) -> String {
        self.t(key, &[])
    }

    /// `UNLOCK_CONDITION_ERROR` (or `..._ERROR2`): the id and the required argument count.
    fn arg_error(&self, kind: Kind, key: &str) -> String {
        self.t(
            key,
            &[kind.id().to_owned(), kind.required_args().to_string()],
        )
    }

    /// `GetRequiredClearStatus(status)` (not exact): the "at least" phrase of a clear status.
    fn required_status(&self, status: i64) -> String {
        let key = match status {
            STATUS_PERFECT => "UNLOCK_CONDITION_REQUIRE_PERFECT_MORE",
            STATUS_FC => "UNLOCK_CONDITION_REQUIRE_FC_MORE",
            STATUS_CLEAR => "UNLOCK_CONDITION_REQUIRE_CLEAR_MORE",
            1 => "UNLOCK_CONDITION_REQUIRE_ASSIST_MORE",
            _ => "UNLOCK_CONDITION_REQUIRE_PLAY_MORE",
        };
        self.t0(key)
    }

    /// `CLangManager.GetDifficulty(diff)`.
    fn difficulty(&self, difficulty: i64) -> String {
        let key = match difficulty {
            -1 => "DIFF_ANY",
            0 => "DIFF_EASY",
            1 => "DIFF_NORMAL",
            2 => "DIFF_HARD",
            3 => "DIFF_EX",
            4 => "DIFF_EXTRA",
            5 => "DIFF_TOWER",
            6 => "DIFF_DAN",
            _ => "DIFF_UNKNOWN",
        };
        self.t0(key)
    }
}

/// `tConditionMet`: whether the condition is fulfilled, the message it gives (`null` is `None`), and the
/// coin price the condition asks (`CoinStack`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Eval {
    pub met: bool,
    pub blocked: Option<String>,
    pub coin: i64,
}

/// `CUnlockCondition.tValueRequirementMet` with the comparison named by the raw condition's type.
fn requirement(kind: &str, value: f64, target: f64) -> bool {
    match kind {
        "l" => value < target,
        "le" => value <= target,
        "e" => value == target,
        "m" => value > target,
        "d" => value != target,
        _ => value >= target,
    }
}

fn valid_status(status: i64) -> bool {
    (STATUS_NONE..STATUS_TOTAL).contains(&status)
}

/// `CUnlockSD.tGetCountChartsPassingCondition`: the distinct counts, with OpenTaiko's index for each status.
fn sd_count(stats: &BestPlayStats, status: i64) -> i64 {
    if !valid_status(status) {
        return 0;
    }
    let d = stats.distinct;
    [d.plays, d.clears, d.clears, d.fcs, d.perfects][status as usize]
}

/// `CUnlockDP.tGetCountChartsPassingCondition`: charts of a difficulty at or above a status; Oni counts Ura.
fn dp_count(stats: &BestPlayStats, difficulty: i64, status: i64) -> i64 {
    if !valid_status(status) || !(DIFF_EASY..=DIFF_EDIT).contains(&difficulty) {
        return 0;
    }
    let table = stats.clear_statuses[difficulty as usize];
    let ura = stats.clear_statuses[DIFF_EDIT as usize];
    let mut count = 0;
    for i in status as usize..STATUS_TOTAL as usize {
        count += table[i];
        if difficulty == DIFF_ONI {
            count += ura[i];
        }
    }
    count
}

/// `CUnlockLP.tGetCountChartsPassingCondition`: charts of a level at a status.
fn lp_count(stats: &BestPlayStats, level: i64, status: i64) -> i64 {
    if !valid_status(status) {
        return 0;
    }
    i32::try_from(level)
        .ok()
        .and_then(|level| stats.levels.get(&level))
        .map_or(0, |counts| counts.pick(status))
}

/// `chart's ClearStatus + 1 >= status` for a (song, difficulty) of the distinct charts.
fn chart_reaches(best: &BestPlays, song: &str, difficulty: i64, status: i64) -> bool {
    best.charts
        .get(&(song.to_owned(), difficulty as usize))
        .is_some_and(|chart| chart.clear + 1 >= status)
}

/// `CUnlockSP.tGetCountChartsPassingCondition`: the songs whose chart reaches the status. A negative
/// difficulty means any difficulty.
fn sp_count(best: &BestPlays, songs: &[String], values: &[i64]) -> i64 {
    let mut count = 0;
    for (i, song) in songs.iter().enumerate() {
        let (difficulty, status) = (values[2 * i], values[2 * i + 1]);
        if (DIFF_EASY..=DIFF_EDIT).contains(&difficulty) {
            if chart_reaches(best, song, difficulty, status) {
                count += 1;
            }
        } else if difficulty < DIFF_EASY
            && (DIFF_EASY..=DIFF_EDIT).any(|d| chart_reaches(best, song, d, status))
        {
            count += 1;
        }
    }
    count
}

/// `CUnlockSG` / `CUnlockSC`: the groups (genre or charter) with at least the asked count at the status.
fn group_count(groups: &BTreeMap<String, Counts>, names: &[String], values: &[i64]) -> i64 {
    let mut count = 0;
    for (i, name) in names.iter().enumerate() {
        let (needed, status) = (values[2 * i], values[2 * i + 1]);
        let satisfied = groups.get(name).map_or(0, |counts| counts.pick(status));
        if satisfied >= needed {
            count += 1;
        }
    }
    count
}

/// `valid` of SP / SG / SC: an even number of values, one reference per pair.
fn paired(raw: &UnlockRaw) -> bool {
    raw.values.len().is_multiple_of(2) && raw.references.len() == raw.values.len() / 2
}

/// `tConditionMet(player, MyRoom)` with its coin price.
pub fn evaluate(raw: &UnlockRaw, cx: &Cx) -> Eval {
    let kind = raw.kind();
    let player = cx.player;
    let error = |key: &str, coin: i64| Eval {
        met: false,
        blocked: Some(cx.arg_error(kind, key)),
        coin,
    };
    match kind {
        Kind::Ch | Kind::Cs | Kind::Cm => {
            let price = raw.value(0).unwrap_or(0);
            if cx.internal {
                return Eval {
                    met: false,
                    blocked: Some(String::new()),
                    coin: price,
                };
            }
            if raw.values.len() != 1 {
                return error("UNLOCK_CONDITION_ERROR", price);
            }
            // `Type` is forced to "me" for coin conditions.
            let met = player.medals >= price;
            let key = if met {
                "UNLOCK_COIN_BOUGHT"
            } else {
                "UNLOCK_COIN_MORE"
            };
            Eval {
                met,
                blocked: Some(cx.t0(key)),
                coin: price,
            }
        }
        Kind::Ce | Kind::Tp | Kind::Ap | Kind::Aw => {
            if raw.values.len() != 1 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let owned = match kind {
                Kind::Ce => player.total_earned_medals,
                Kind::Tp => i64::from(player.total_playcount),
                Kind::Ap => i64::from(player.ai_playcount),
                _ => i64::from(player.ai_wins),
            };
            let met = requirement(&raw.requirement, owned as f64, raw.values[0] as f64);
            Eval {
                met,
                blocked: None,
                coin: 0,
            }
        }
        Kind::Sd => {
            if raw.values.len() != 2 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let count = sd_count(&player.best_plays.stats, raw.values[1]);
            Eval {
                met: requirement(&raw.requirement, count as f64, raw.values[0] as f64),
                blocked: None,
                coin: 0,
            }
        }
        Kind::Dp => {
            if raw.values.len() != 3 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let count = dp_count(&player.best_plays.stats, raw.values[0], raw.values[1]);
            Eval {
                met: requirement(&raw.requirement, count as f64, raw.values[2] as f64),
                blocked: None,
                coin: 0,
            }
        }
        Kind::Lp => {
            if raw.values.len() != 3 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let count = lp_count(&player.best_plays.stats, raw.values[0], raw.values[1]);
            Eval {
                met: requirement(&raw.requirement, count as f64, raw.values[2] as f64),
                blocked: None,
                coin: 0,
            }
        }
        Kind::Sp | Kind::Sg | Kind::Sc => {
            if !paired(raw) {
                return error("UNLOCK_CONDITION_ERROR2", 0);
            }
            let count = match kind {
                Kind::Sp => sp_count(&player.best_plays, &raw.references, &raw.values),
                Kind::Sg => group_count(
                    &player.best_plays.stats.song_genres,
                    &raw.references,
                    &raw.values,
                ),
                _ => group_count(
                    &player.best_plays.stats.charters,
                    &raw.references,
                    &raw.values,
                ),
            };
            let met = requirement(&raw.requirement, count as f64, raw.references.len() as f64);
            Eval {
                met,
                blocked: None,
                coin: 0,
            }
        }
        Kind::Gt => {
            if raw.values.len() != 1 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let triggered = player.triggers.contains(raw.reference(0));
            Eval {
                met: raw.values[0] == i64::from(triggered),
                blocked: None,
                coin: 0,
            }
        }
        Kind::Gc => {
            if raw.values.len() != 1 {
                return error("UNLOCK_CONDITION_ERROR", 0);
            }
            let counter = player
                .counters
                .get(raw.reference(0))
                .copied()
                .unwrap_or(0.0);
            Eval {
                met: requirement(&raw.requirement, counter, raw.values[0] as f64),
                blocked: None,
                coin: 0,
            }
        }
        Kind::Ig | Kind::Error => Eval {
            met: false,
            blocked: Some(String::new()),
            coin: 0,
        },
        Kind::AndComb => {
            let mut coin = 0;
            for child in raw.children() {
                let eval = evaluate(&child, cx);
                coin += eval.coin;
                if !eval.met {
                    return Eval {
                        met: false,
                        blocked: eval.blocked,
                        coin,
                    };
                }
            }
            if player.medals < coin {
                return Eval {
                    met: false,
                    blocked: Some(cx.t0("UNLOCK_COIN_MORE")),
                    coin,
                };
            }
            let blocked = (coin > 0).then(|| cx.t0("UNLOCK_COIN_BOUGHT"));
            Eval {
                met: true,
                blocked,
                coin,
            }
        }
        Kind::OrComb => {
            // The cheapest fulfilled child is the price; a free fulfilled child makes it free.
            let mut coin = 0;
            let mut cheapest: Option<i64> = None;
            for child in raw.children() {
                let eval = evaluate(&child, cx);
                if !eval.met {
                    continue;
                }
                if eval.coin == 0 {
                    return Eval {
                        met: true,
                        blocked: eval.blocked,
                        coin: 0,
                    };
                }
                let price = cheapest.map_or(eval.coin, |price| price.min(eval.coin));
                cheapest = Some(price);
                coin = price;
            }
            if coin > 0 {
                if player.medals < coin {
                    return Eval {
                        met: false,
                        blocked: Some(cx.t0("UNLOCK_COIN_MORE")),
                        coin,
                    };
                }
                return Eval {
                    met: true,
                    blocked: Some(cx.t0("UNLOCK_COIN_BOUGHT")),
                    coin,
                };
            }
            Eval {
                met: false,
                blocked: None,
                coin,
            }
        }
    }
}

/// `tConditionMessage(MyRoom)`: the text the condition shows, read from the first slot's save.
pub fn message(raw: &UnlockRaw, cx: &Cx) -> String {
    let kind = raw.kind();
    let v = &raw.values;
    let primary = cx.primary;
    let best = &primary.best_plays;
    let short = |min: usize| v.len() < min;
    match kind {
        Kind::Ch | Kind::Cs | Kind::Cm => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            cx.t("UNLOCK_CONDITION_COST", &[v[0].to_string()])
        }
        Kind::Ce => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            cx.t(
                "UNLOCK_CONDITION_EARN",
                &[v[0].to_string(), primary.total_earned_medals.to_string()],
            )
        }
        Kind::Tp => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            cx.t(
                "UNLOCK_CONDITION_PLAY",
                &[v[0].to_string(), primary.total_playcount.to_string()],
            )
        }
        Kind::Ap => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            cx.t(
                "UNLOCK_CONDITION_AIPLAY",
                &[v[0].to_string(), primary.ai_playcount.to_string()],
            )
        }
        Kind::Aw => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            cx.t(
                "UNLOCK_CONDITION_AIWIN",
                &[v[0].to_string(), primary.ai_wins.to_string()],
            )
        }
        Kind::Sd => {
            if short(2) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            if !valid_status(v[1]) {
                return cx.t0("UNLOCK_CONDITION_INVALID");
            }
            let count = sd_count(&best.stats, v[1]);
            cx.t(
                "UNLOCK_CONDITION_PLAYDISTINCT",
                &[
                    cx.required_status(v[1]),
                    v[0].to_string(),
                    count.to_string(),
                ],
            )
        }
        Kind::Dp => {
            if short(3) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            if !valid_status(v[1]) || !(DIFF_EASY..=DIFF_EDIT).contains(&v[0]) {
                return cx.t0("UNLOCK_CONDITION_INVALID");
            }
            let count = dp_count(&best.stats, v[0], v[1]);
            let difficulty = if v[0] == DIFF_ONI {
                cx.t0("DIFF_EXEXTRA")
            } else {
                cx.difficulty(v[0])
            };
            cx.t(
                "UNLOCK_CONDITION_PLAYDIFF",
                &[
                    cx.required_status(v[1]),
                    v[2].to_string(),
                    difficulty,
                    count.to_string(),
                ],
            )
        }
        Kind::Lp => {
            if short(3) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            if !valid_status(v[1]) {
                return cx.t0("UNLOCK_CONDITION_INVALID");
            }
            let count = lp_count(&best.stats, v[0], v[1]);
            cx.t(
                "UNLOCK_CONDITION_PLAYLEVEL",
                &[
                    cx.required_status(v[1]),
                    v[2].to_string(),
                    v[0].to_string(),
                    count.to_string(),
                ],
            )
        }
        Kind::Sp => {
            if !paired(raw) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR2");
            }
            let mut rows = Vec::new();
            for (i, song) in raw.references.iter().enumerate() {
                let (difficulty, status) = (v[2 * i], v[2 * i + 1]);
                let title = best
                    .titles
                    .get(song)
                    .cloned()
                    .unwrap_or_else(|| "[Not found]".to_owned());
                rows.push(cx.t(
                    "UNLOCK_CONDITION_CHALLENGE_PLAYDIFF",
                    &[cx.required_status(status), title, cx.difficulty(difficulty)],
                ));
            }
            let count = sp_count(best, &raw.references, v);
            challenge_rows(cx, count, raw.references.len(), rows)
        }
        Kind::Sg | Kind::Sc => {
            if !paired(raw) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR2");
            }
            let (groups, key) = if kind == Kind::Sg {
                (
                    &best.stats.song_genres,
                    "UNLOCK_CONDITION_CHALLENGE_PLAYGENRE",
                )
            } else {
                (
                    &best.stats.charters,
                    "UNLOCK_CONDITION_CHALLENGE_PLAYCHARTER",
                )
            };
            let mut rows = Vec::new();
            for (i, name) in raw.references.iter().enumerate() {
                let (needed, status) = (v[2 * i], v[2 * i + 1]);
                let satisfied = groups.get(name).map_or(0, |counts| counts.pick(status));
                rows.push(cx.t(
                    key,
                    &[
                        cx.required_status(status),
                        needed.to_string(),
                        name.clone(),
                        satisfied.to_string(),
                    ],
                ));
            }
            let count = group_count(groups, &raw.references, v);
            challenge_rows(cx, count, raw.references.len(), rows)
        }
        Kind::Gt => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            let current = if primary.triggers.contains(raw.reference(0)) {
                "ON"
            } else {
                "OFF"
            };
            let state = cx.t0(&format!("UNLOCK_CONDITION_TRIGGER_{}", v[0]));
            cx.t(
                "UNLOCK_CONDITION_GLOBAL_TRIGGER",
                &[state, raw.reference(0).to_owned(), current.to_owned()],
            )
        }
        Kind::Gc => {
            if short(1) {
                return cx.arg_error(kind, "UNLOCK_CONDITION_ERROR");
            }
            let current = primary
                .counters
                .get(raw.reference(0))
                .copied()
                .unwrap_or(0.0);
            let kind_text = cx.t0(&format!("UNLOCK_CONDITION_TYPE_{}", raw.requirement));
            cx.t(
                "UNLOCK_CONDITION_GLOBAL_COUNTER",
                &[
                    kind_text,
                    raw.reference(0).to_owned(),
                    v[0].to_string(),
                    number_text(current),
                ],
            )
        }
        Kind::Ig => cx.t0("UNLOCK_CONDITION_INVALID"),
        Kind::Error => "Unlock condition fetching failed".to_owned(),
        Kind::AndComb => raw
            .children()
            .iter()
            .map(|child| format!("- {}", message(child, cx).replace('\n', "\n  ")))
            .collect::<Vec<_>>()
            .join("\n"),
        Kind::OrComb => raw
            .children()
            .iter()
            .map(|child| message(child, cx))
            .collect::<Vec<_>>()
            .join("\nOR "),
    }
}

/// The header line of a challenge list, then its rows (`UNLOCK_CONDITION_CHALLENGE`).
fn challenge_rows(cx: &Cx, count: i64, total: usize, rows: Vec<String>) -> String {
    let mut lines = vec![cx.t(
        "UNLOCK_CONDITION_CHALLENGE",
        &[count.to_string(), total.to_string()],
    )];
    lines.extend(rows);
    lines.join("\n")
}

/// A double as C# prints it in a message: whole numbers without a fraction.
fn number_text(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

// ---------------------------------------------------------------------------------------------
// Save records (SaveFile.Data fields this module fills)
// ---------------------------------------------------------------------------------------------

/// The save's play counts from the score store: the total plays are the sum of every chart's play count.
pub fn total_playcount(store: &ScoreStore) -> i32 {
    store
        .songs
        .values()
        .flatten()
        .flatten()
        .map(|best| i64::from(best.play_count))
        .sum::<i64>()
        .clamp(0, i64::from(i32::MAX)) as i32
}

// ---------------------------------------------------------------------------------------------
// LuaUnlockCondition
// ---------------------------------------------------------------------------------------------

/// The condition an Unlock item carries, with the world its evaluation reads.
#[derive(Clone)]
pub struct Unlock {
    ctx: Ctx,
    raw: Arc<UnlockRaw>,
}

/// `LuaUnlockCondition`: an item's unlock condition (`SongNode.UnlockCondition`, a nameplate's or a
/// character's `UnlockCondition`). `None` is an item without a condition.
#[derive(Clone)]
pub struct UnlockConditionHandle(Option<Unlock>);

crate::single_thread!(UnlockConditionHandle);
unsafe impl Sync for UnlockConditionHandle {}

impl UnlockConditionHandle {
    /// The handle of an item's raw condition (None for no condition).
    pub fn new(ctx: &Ctx, raw: Option<Arc<UnlockRaw>>) -> UnlockConditionHandle {
        UnlockConditionHandle(raw.map(|raw| Unlock {
            ctx: ctx.clone(),
            raw,
        }))
    }

    /// An item without a condition.
    pub fn none() -> UnlockConditionHandle {
        UnlockConditionHandle(None)
    }

    /// `GetConditionMessage()`: the custom text when the item gives one, else the condition's message.
    pub fn condition_message(&self) -> String {
        let Some(unlock) = &self.0 else {
            return String::new();
        };
        with_context(unlock, 0, |cx| {
            let message = message(&unlock.raw, cx);
            if unlock.raw.custom_strings().is_some() {
                unlock.raw.custom_or(cx.lang, message)
            } else {
                message
            }
        })
    }
}

/// Runs `run` with the condition's context: the first slot's and `player`'s saves, and the translator.
fn with_context<R>(unlock: &Unlock, player: usize, run: impl FnOnce(&Cx) -> R) -> R {
    let world = unlock.ctx.world().clone();
    let lang = world.env().lang.clone();
    let text_ctx = unlock.ctx.clone();
    let text =
        move |key: &str, args: &[String]| crate::api::lang::lang_format(&text_ctx, key, args);
    crate::api::savefile::with_pair(&world, 0, player, |primary, owned| {
        run(&Cx {
            player: owned,
            primary,
            lang: &lang,
            text: &text,
            internal: false,
        })
    })
}

/// One song's unlock row (`SongUnlockable`, DBSongUnlockables.cs): the hidden index, the rarity and the
/// condition, from the song unlock database or the song folder's Unlock.json.
#[derive(Clone, Debug)]
pub struct SongUnlockRow {
    pub hidden_index: i64,
    pub rarity: String,
    pub raw: Arc<UnlockRaw>,
}

/// `DBSongUnlockables.data`: the rows by the song's unique id, read once per World.
#[derive(Default)]
pub struct SongUnlocks {
    rows: std::cell::OnceCell<HashMap<String, Arc<SongUnlockRow>>>,
}

impl SongUnlocks {
    pub fn get(&self, world: &crate::world::World, key: &str) -> Option<Arc<SongUnlockRow>> {
        self.rows
            .get_or_init(|| load_song_rows(world))
            .get(key)
            .cloned()
    }
}

/// `DBSongUnlockables` (`Databases/SongUnlockables.db3` beside the skin's System folder) and then, for a
/// song the database does not list, its folder's Unlock.json (`tTryRegisterLocalUnlock`).
fn load_song_rows(world: &crate::world::World) -> HashMap<String, Arc<SongUnlockRow>> {
    let mut rows = HashMap::new();
    let env = world.env();
    let Some(root) = env.global_dir.as_deref().and_then(Path::parent) else {
        return rows;
    };
    let db = root.join("Databases").join("SongUnlockables.db3");
    if let Ok(conn) =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
    {
        if let Ok(mut statement) = conn.prepare(
            "SELECT SongUniqueId, HiddenIndex, Rarity, UnlockCondition, UnlockType, UnlockValues, UnlockReferences, CustomUnlockText FROM songs",
        ) {
            let mapped = statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(4)?,
                    row.get::<_, Option<String>>(5)?,
                    row.get::<_, Option<String>>(6)?,
                    row.get::<_, Option<String>>(7)?,
                ))
            });
            if let Ok(mapped) = mapped {
                for (key, hidden, rarity, condition, kind, values, references, custom) in mapped.flatten() {
                    let json_of = |text: Option<String>| text.and_then(|text| serde_json::from_str::<Json>(&text).ok());
                    let object = serde_json::json!({
                        "condition": condition,
                        "type": kind,
                        "values": json_of(values),
                        "references": json_of(references),
                        "custom_unlock_text": json_of(custom),
                        "hidden_index": hidden,
                    });
                    let Some(raw) = UnlockRaw::from_json(&object) else { continue };
                    let rarity = if rarity.trim().is_empty() { "Common".to_owned() } else { rarity };
                    rows.insert(key, Arc::new(SongUnlockRow { hidden_index: raw.hidden_index, rarity, raw: Arc::new(raw) }));
                }
            }
        }
    }
    for (key, folder) in world
        .state::<crate::api::songs::SongLibrary>()
        .song_folders()
        .iter()
    {
        if rows.contains_key(key) {
            continue;
        }
        let Some(value) = crate::api::character::read_content_json(&folder.join("Unlock.json"))
        else {
            continue;
        };
        let Some(raw) = UnlockRaw::from_json(&value) else {
            continue;
        };
        let rarity = raw.rarity.clone().unwrap_or_else(|| "Common".to_owned());
        rows.insert(
            key.clone(),
            Arc::new(SongUnlockRow {
                hidden_index: raw.hidden_index,
                rarity,
                raw: Arc::new(raw),
            }),
        );
    }
    rows
}

/// The song's condition as the unlock sweep checks it for `slot` (the Internal screen): fulfilled means
/// the song unlocks.
pub fn fulfilled_internal(world: &crate::world::World, slot: usize, raw: &UnlockRaw) -> bool {
    let lang = world.env().lang.clone();
    let text = |key: &str, _args: &[String]| key.to_owned();
    crate::api::savefile::with_pair(world, 0, slot, |primary, player| {
        evaluate(
            raw,
            &Cx {
                player,
                primary,
                lang: &lang,
                text: &text,
                internal: true,
            },
        )
        .met
    })
}

fn player_slot(player: i64) -> mlua::Result<usize> {
    usize::try_from(player)
        .ok()
        .filter(|slot| *slot < crate::api::savefile::MAX_PLAYERS)
        .ok_or_else(|| mlua::Error::runtime(format!("player {player} is not a player slot")))
}

impl UserData for UnlockConditionHandle {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("HasCondition", |_, this| Ok(this.0.is_some()));
        // CUnlockCondition.HasCustomMessage: the item's custom text has strings.
        fields.add_field_method_get("HasCustomMessage", |_, this| {
            Ok(this
                .0
                .as_ref()
                .is_some_and(|unlock| unlock.raw.custom_strings().is_some()))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("GetConditionMessage", |_, this, ()| {
            Ok(this.condition_message())
        });
        methods.add_method("GetConditionType", |_, this, ()| {
            Ok(this
                .0
                .as_ref()
                .map_or(String::new(), |unlock| unlock.raw.kind().id().to_owned()))
        });
        methods.add_method("GetCoinPrice", |_, this, ()| {
            let Some(unlock) = &this.0 else {
                return Ok(0i64);
            };
            Ok(with_context(unlock, 0, |cx| evaluate(&unlock.raw, cx).coin))
        });
        methods.add_method("IsUnlockable", |_, this, player: i64| {
            let Some(unlock) = &this.0 else {
                return Ok(true);
            };
            let slot = player_slot(player)?;
            Ok(with_context(unlock, slot, |cx| {
                evaluate(&unlock.raw, cx).met
            }))
        });
        methods.add_method("GetBlockedMessage", |_, this, player: i64| {
            let Some(unlock) = &this.0 else {
                return Ok(String::new());
            };
            let slot = player_slot(player)?;
            Ok(with_context(unlock, slot, |cx| {
                evaluate(&unlock.raw, cx).blocked.unwrap_or_default()
            }))
        });
        methods.add_method("GetHiddenIndex", |_, this, ()| {
            Ok(this.0.as_ref().map_or(0, |unlock| unlock.raw.hidden_index))
        });
        methods.add_method("GetRarity", |_, this, ()| {
            Ok(this
                .0
                .as_ref()
                .and_then(|unlock| unlock.raw.rarity.clone())
                .unwrap_or_default())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_key(key: &str, args: &[String]) -> String {
        if args.is_empty() {
            key.to_owned()
        } else {
            format!("{key}|{}", args.join(","))
        }
    }

    fn raw(condition: &str, values: &[i64], references: &[&str]) -> UnlockRaw {
        UnlockRaw {
            condition: condition.to_owned(),
            values: values.to_vec(),
            requirement: "me".to_owned(),
            references: references.iter().map(|r| (*r).to_owned()).collect(),
            custom_text: None,
            hidden_index: 0,
            rarity: None,
        }
    }

    fn eval_with(save: &SaveData, raw: &UnlockRaw) -> Eval {
        let text: &dyn Fn(&str, &[String]) -> String = &text_key;
        evaluate(
            raw,
            &Cx {
                player: save,
                primary: save,
                lang: "en",
                text,
                internal: false,
            },
        )
    }

    fn message_with(save: &SaveData, raw: &UnlockRaw) -> String {
        let text: &dyn Fn(&str, &[String]) -> String = &text_key;
        message(
            raw,
            &Cx {
                player: save,
                primary: save,
                lang: "en",
                text,
                internal: false,
            },
        )
    }

    /// A save with two charts of "Song A" (Oni clear, Edit full combo) and one of "Song B" (Oni perfect).
    fn sample_save() -> SaveData {
        let mut store = ScoreStore::default();
        let best = |clear: i32, rank: i32| tja_library::score_store::CourseBest {
            score: 900_000,
            rank,
            clear,
            play_count: 2,
            last_played_ms: 0,
            rank_ceiling: None,
        };
        store.songs.insert(
            "/a.tja".into(),
            [
                None,
                None,
                None,
                Some(best(STORED_CLEAR, 4)),
                Some(best(STORED_FC, 5)),
            ],
        );
        store.songs.insert(
            "/b.tja".into(),
            [None, None, None, Some(best(STORED_PERFECT, 6)), None],
        );
        store.medals = 40;
        store.total_earned = 90;
        store.ai_playcount = 3;
        store.ai_wins = 1;
        let facts = vec![
            ChartFact {
                key: "/a.tja".into(),
                course: 3,
                unique_id: "a".into(),
                title: "Song A".into(),
                genre: "Pop".into(),
                charter: "Alice,Bob".into(),
                level: 8,
            },
            ChartFact {
                key: "/a.tja".into(),
                course: 4,
                unique_id: "a".into(),
                title: "Song A".into(),
                genre: "Pop".into(),
                charter: "Alice,Bob".into(),
                level: 9,
            },
            ChartFact {
                key: "/b.tja".into(),
                course: 3,
                unique_id: "b".into(),
                title: "Song B".into(),
                genre: "Rock".into(),
                charter: "Carol".into(),
                level: 8,
            },
        ];
        let mut save = SaveData {
            medals: store.medals,
            total_earned_medals: store.total_earned,
            ai_playcount: store.ai_playcount,
            ai_wins: store.ai_wins,
            total_playcount: total_playcount(&store),
            ..Default::default()
        };
        save.best_plays = BestPlays::build(&store, &facts);
        save.triggers.insert("opened".into());
        save.counters.insert("hits".into(), 2.5);
        save
    }

    // Clear statuses as stored (-1 none, 0 assisted, 1 clear, 2 full combo, 3 perfect) are one less than
    // the EClearStatus values the conditions name (1 assisted, 2 clear, 3 FC, 4 perfect).
    const STORED_CLEAR: i32 = 1;
    const STORED_FC: i32 = 2;
    const STORED_PERFECT: i32 = 3;
    const ST_CLEAR: i64 = 2;
    const ST_FC: i64 = 3;
    const ST_PERFECT: i64 = 4;

    #[test]
    fn coin_conditions_compare_the_wallet_and_show_the_price() {
        let save = sample_save();
        let ok = eval_with(&save, &raw("ch", &[30], &[]));
        assert_eq!(
            (ok.met, ok.coin, ok.blocked.as_deref()),
            (true, 30, Some("UNLOCK_COIN_BOUGHT"))
        );
        let short = eval_with(&save, &raw("cs", &[50], &[]));
        assert_eq!(
            (short.met, short.blocked.as_deref()),
            (false, Some("UNLOCK_COIN_MORE"))
        );
        assert_eq!(
            message_with(&save, &raw("cm", &[50], &[])),
            "UNLOCK_CONDITION_COST|50"
        );
        // a wrong argument count is the error, with the id and the required count
        let bad = eval_with(&save, &raw("ch", &[], &[]));
        assert_eq!(
            (bad.met, bad.blocked.as_deref()),
            (false, Some("UNLOCK_CONDITION_ERROR|ch,1"))
        );
    }

    #[test]
    fn counters_and_triggers_read_the_save() {
        let save = sample_save();
        assert!(eval_with(&save, &raw("tp", &[2], &[])).met);
        assert!(!eval_with(&save, &raw("tp", &[99], &[])).met);
        assert!(eval_with(&save, &raw("ce", &[90], &[])).met);
        assert!(eval_with(&save, &raw("ap", &[3], &[])).met);
        assert!(!eval_with(&save, &raw("aw", &[2], &[])).met);
        let trigger = UnlockRaw {
            requirement: "me".into(),
            ..raw("gt", &[1], &["opened"])
        };
        assert!(eval_with(&save, &trigger).met);
        let counter = raw("gc", &[2], &["hits"]);
        assert!(eval_with(&save, &counter).met);
        assert!(!eval_with(&save, &raw("gc", &[3], &["hits"])).met);
        assert!(!eval_with(&save, &raw("ig", &[], &[])).met);
        assert_eq!(
            message_with(&save, &raw("ig", &[], &[])),
            "UNLOCK_CONDITION_INVALID"
        );
    }

    #[test]
    fn distinct_and_difficulty_counts_follow_the_stats() {
        let save = sample_save();
        // Song A: Oni clear and Edit full combo; Song B: Oni perfect. Three distinct charts.
        assert_eq!(save.best_plays.stats.distinct.plays, 3);
        // sd: distinct charts at clear or above: all three
        assert!(eval_with(&save, &raw("sd", &[3, ST_CLEAR], &[])).met);
        assert!(!eval_with(&save, &raw("sd", &[4, ST_CLEAR], &[])).met);
        // dp on Oni at clear: Oni A (clear), Oni B (perfect) and Ura A (FC) = 3; at perfect only B
        assert!(eval_with(&save, &raw("dp", &[3, ST_CLEAR, 3], &[])).met);
        assert!(!eval_with(&save, &raw("dp", &[3, ST_PERFECT, 3], &[])).met);
        // lp on level 8 at perfect: Song B's Oni only
        assert!(eval_with(&save, &raw("lp", &[8, ST_PERFECT, 1], &[])).met);
        // sp: A's Edit reaches FC and B's Oni reaches perfect; both references must be met
        assert!(eval_with(&save, &raw("sp", &[4, ST_FC, 3, ST_PERFECT], &["a", "b"])).met);
        assert!(!eval_with(&save, &raw("sp", &[4, ST_PERFECT], &["a"])).met);
        // sg counts songs: Pop has one song (clear), Rock one
        assert!(eval_with(&save, &raw("sg", &[1, ST_CLEAR], &["Pop"])).met);
        assert!(!eval_with(&save, &raw("sg", &[2, ST_CLEAR], &["Pop"])).met);
        assert!(eval_with(&save, &raw("sg", &[1, ST_CLEAR], &["Rock"])).met);
        // sc: Bob's charts reach FC once (A's Edit)
        assert!(eval_with(&save, &raw("sc", &[1, ST_FC], &["Bob"])).met);
    }

    #[test]
    fn sp_messages_list_the_titles_with_the_challenge_header() {
        let save = sample_save();
        let message = message_with(&save, &raw("sp", &[4, ST_FC], &["a"]));
        assert_eq!(
            message,
            "UNLOCK_CONDITION_CHALLENGE|1,1\nUNLOCK_CONDITION_CHALLENGE_PLAYDIFF|UNLOCK_CONDITION_REQUIRE_FC_MORE,Song A,DIFF_EXTRA"
        );
        let missing = message_with(&save, &raw("sp", &[4, ST_FC], &["zz"]));
        assert!(missing.contains("[Not found]"));
    }

    #[test]
    fn combinations_pay_the_coin_price_of_their_fulfilled_parts() {
        let save = sample_save();
        let child = |json: &str| json.to_owned();
        let and = UnlockRaw {
            requirement: "me".into(),
            ..raw(
                "andcomb",
                &[],
                &[
                    child(r#"{"condition":"ch","values":[10]}"#).as_str(),
                    child(r#"{"condition":"tp","values":[2]}"#).as_str(),
                ],
            )
        };
        let eval = eval_with(&save, &and);
        assert_eq!(
            (eval.met, eval.coin, eval.blocked.as_deref()),
            (true, 10, Some("UNLOCK_COIN_BOUGHT"))
        );

        let or = raw(
            "orcomb",
            &[],
            &[
                r#"{"condition":"ch","values":[60]}"#,
                r#"{"condition":"ch","values":[20]}"#,
                r#"{"condition":"tp","values":[99]}"#,
            ],
        );
        let eval = eval_with(&save, &or);
        assert_eq!((eval.met, eval.coin), (true, 20));
        // a free fulfilled part makes the whole free
        let free = raw(
            "orcomb",
            &[],
            &[
                r#"{"condition":"tp","values":[2]}"#,
                r#"{"condition":"ch","values":[20]}"#,
            ],
        );
        assert_eq!(eval_with(&save, &free).coin, 0);
        // the save has six plays in all (three charts of two each)
        assert_eq!(
            message_with(
                &save,
                &raw(
                    "orcomb",
                    &[],
                    &[
                        r#"{"condition":"ig"}"#,
                        r#"{"condition":"tp","values":[1]}"#
                    ]
                )
            ),
            "UNLOCK_CONDITION_INVALID\nOR UNLOCK_CONDITION_PLAY|1,6"
        );
    }

    #[test]
    fn unknown_conditions_are_the_error_condition() {
        let save = sample_save();
        let unknown = raw("zz", &[1], &[]);
        assert_eq!(Kind::from_id(&unknown.condition), Kind::Error);
        assert_eq!(Kind::Error.id(), "error");
        let eval = eval_with(&save, &unknown);
        assert_eq!((eval.met, eval.blocked.as_deref()), (false, Some("")));
        assert_eq!(
            message_with(&save, &unknown),
            "Unlock condition fetching failed"
        );
    }

    #[test]
    fn best_plays_take_the_best_record_and_the_library_metadata() {
        let save = sample_save();
        let song_a = save
            .best_plays
            .charts
            .get(&("a".to_owned(), 4))
            .expect("Song A Edit");
        assert_eq!(
            (song_a.clear, song_a.level, song_a.charter.as_str()),
            (i64::from(STORED_FC), 9, "Alice,Bob")
        );
        assert_eq!(
            save.best_plays.titles.get("b").map(String::as_str),
            Some("Song B")
        );
        // a stored course with no library chart keeps the C# defaults
        let mut store = ScoreStore::default();
        store.songs.insert(
            "/gone.tja".into(),
            [
                None,
                None,
                None,
                None,
                Some(tja_library::score_store::CourseBest {
                    score: 1,
                    rank: -1,
                    clear: -1,
                    play_count: 1,
                    last_played_ms: 0,
                    rank_ceiling: None,
                }),
            ],
        );
        let built = BestPlays::build(&store, &[]);
        let chart = built
            .charts
            .get(&("/gone.tja".to_owned(), 4))
            .expect("default record");
        assert_eq!((chart.genre.as_str(), chart.level), ("none", 8));
    }

    #[test]
    fn requirement_comparisons_match_the_csharp_types() {
        assert!(requirement("l", 1.0, 2.0));
        assert!(requirement("le", 2.0, 2.0));
        assert!(requirement("e", 2.0, 2.0));
        assert!(requirement("m", 3.0, 2.0));
        assert!(requirement("d", 3.0, 2.0));
        assert!(requirement("unknown", 2.0, 2.0));
    }

    #[test]
    fn raw_defaults_match_the_csharp_constructor() {
        let parsed = UnlockRaw::from_json(&serde_json::json!({"condition": "dp"})).expect("object");
        assert_eq!(
            (parsed.values, parsed.requirement, parsed.references),
            (vec![0], "me".to_owned(), vec![String::new()])
        );
        assert_eq!(
            UnlockRaw::from_json(&serde_json::json!({"hidden_index": 9})).map(|r| r.hidden_index),
            Some(3)
        );
    }

    #[test]
    fn store_totals_sum_every_chart_play() {
        let mut store = ScoreStore::default();
        store.songs.insert(
            "/a.tja".into(),
            [
                None,
                None,
                None,
                None,
                Some(tja_library::score_store::CourseBest {
                    score: 1,
                    rank: -1,
                    clear: -1,
                    play_count: 4,
                    last_played_ms: 0,
                    rank_ceiling: None,
                }),
            ],
        );
        store.songs.insert(
            "/b.tja".into(),
            [
                None,
                None,
                None,
                None,
                Some(tja_library::score_store::CourseBest {
                    score: 1,
                    rank: -1,
                    clear: -1,
                    play_count: 3,
                    last_played_ms: 0,
                    rank_ceiling: None,
                }),
            ],
        );
        assert_eq!(total_playcount(&store), 7);
    }
}
