//! TJA (.tja) parser ported from Kotlin `TjaParser.kt`.
//!
//! Semantics follow OpenTaiko / TJAPlayer3:
//!  - note time = musical position - OFFSET*1000 (OFFSET in seconds, positive = audio lead-in)
//!  - measure divided evenly over its note characters; embedded mid-measure commands
//!    rebase the clock (BPM/SCROLL take effect from that fraction)
//!  - branch segments: three parallel clocks (#N/#E/#M or old round-robin), resynced at #BRANCHEND
//!  - unknown extension commands follow OpenTaiko's ignore behavior; known
//!    OpenTaiko effects without a Rust runtime path are retained as warnings
//!    instead of being silently claimed as compatible.
//!
//! The Kotlin implementation mutates a shared RawNote object that lives in both the
//! segment list and the open-roll map. Rust cannot share mutable ownership the
//! same way, so open rolls are tracked as a registry and closures of an open
//! roll patch the emitted note through its unique `id`.

use std::collections::HashMap;

use crate::lyrics::parse_lyric_file;
use crate::model::*;

mod commands;
mod finish;
mod measures;
mod parse_impl;

#[cfg(test)]
mod skin_metadata_tests;
#[cfg(test)]
mod tests;

pub use parse_impl::{parse, parse_with};

#[derive(Debug)]
pub struct ParseError {
    pub message: String,
    pub line_no: usize,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} (line {})", self.message, self.line_no)
    }
}

impl std::error::Error for ParseError {}

/// Decode BOM-marked Unicode, otherwise strict UTF-8, Shift_JIS, then GBK.
pub fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
        let encoding = if bytes[0] == 0xff {
            encoding_rs::UTF_16LE
        } else {
            encoding_rs::UTF_16BE
        };
        return encoding.decode(&bytes[2..]).0.into_owned();
    }
    if bytes.len() >= 3 && bytes[0] == 0xEF && bytes[1] == 0xBB && bytes[2] == 0xBF {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    // The Kotlin chain never fails hard on damaged files; keep that behavior.
    let (sjis, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    if !sjis.contains('\u{FFFD}') {
        return sjis.into_owned();
    }
    let (gbk, _, _) = encoding_rs::GBK.decode(bytes);
    if !gbk.contains('\u{FFFD}') {
        return gbk.into_owned();
    }
    String::from_utf8_lossy(bytes).into_owned()
}

/// Header references are intentionally exposed for the library's safe resolver.
pub fn lyric_file_references(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for line in kotlin_lines(text) {
        let line = normalize_whitespace(split_before(&line, "//"));
        let separator = match line.find(':') {
            Some(i) => i,
            None => continue,
        };
        if separator == 0 {
            continue;
        }
        let key = line[..separator].trim().to_ascii_uppercase();
        if key != "LYRICS" && key != "LYRICFILE" {
            continue;
        }
        for part in line[separator + 1..].split(',') {
            let name = part.trim().trim_matches(|c| c == '"' || c == '\'');
            if !name.is_empty() {
                out.push(name.to_string());
            }
        }
    }
    out.dedup_by(|a, b| {
        a.replace('\\', "/")
            .eq_ignore_ascii_case(&b.replace('\\', "/"))
    });
    out
}

/// C# `bool.Parse` as used for `#NEXTSONG`'s TitleShow (CTja.cs:2263): surrounding
/// whitespace is ignored and "True"/"False" in any case are accepted.
fn parse_csharp_bool(text: &str) -> Option<bool> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("true") {
        Some(true)
    } else if text.eq_ignore_ascii_case("false") {
        Some(false)
    } else {
        None
    }
}

fn split_before<'a>(s: &'a str, sep: &str) -> &'a str {
    match s.find(sep) {
        Some(i) => &s[..i],
        None => s,
    }
}

fn kotlin_lines(text: &str) -> Vec<String> {
    // Kotlin String.lines(): splits on \n, \r\n and \r; a trailing terminator
    // does not yield a final empty piece; "" yields [""].
    if text.is_empty() {
        return vec!["".to_string()];
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out: Vec<String> = normalized.split('\n').map(str::to_string).collect();
    if normalized.ends_with('\n') {
        out.pop();
    }
    out
}

fn normalize_whitespace(value: &str) -> String {
    value.replace('\u{3000}', " ").trim().to_string()
}

// ---- number scanning (ports of NUMBER_REGEX / DECIMAL_COMMA_REGEX helpers) ----

fn replace_decimal_comma(value: &str) -> String {
    // (?<=\d),(?=\d) → '.'
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    for (i, c) in chars.iter().enumerate() {
        if *c == ','
            && i > 0
            && chars[i - 1].is_ascii_digit()
            && i + 1 < chars.len()
            && chars[i + 1].is_ascii_digit()
        {
            out.push('.');
        } else {
            out.push(*c);
        }
    }
    out
}

/// Scan one NUMBER_REGEX token starting exactly at `from` if possible.
fn number_token_at(chars: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    if j < chars.len() && (chars[j] == '+' || chars[j] == '-') {
        j += 1;
    }
    if j < chars.len() && chars[j].is_ascii_digit() {
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j < chars.len() && chars[j] == '.' {
            j += 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
        }
    } else if j < chars.len()
        && chars[j] == '.'
        && j + 1 < chars.len()
        && chars[j + 1].is_ascii_digit()
    {
        j += 1;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
    } else {
        return None;
    }
    if j < chars.len() && (chars[j] == 'e' || chars[j] == 'E') {
        let mut k = j + 1;
        if k < chars.len() && (chars[k] == '+' || chars[k] == '-') {
            k += 1;
        }
        let exp_start = k;
        while k < chars.len() && chars[k].is_ascii_digit() {
            k += 1;
        }
        if k > exp_start {
            j = k;
        }
    }
    Some(j)
}

fn too_few_arguments() -> String {
    "Too few arguments".to_string()
}

/// The BGA index of `#BGAON` / `#BGAOFF` (CTja.cs:1975-1986): OpenTaiko reads `listvdIndex[0]` and `[1]`, one
/// character each, so the index is two digits (`01` is 1). A single digit has no second character and is too few
/// arguments; a non-digit is a format error (`int.Parse` of one character, CTja.cs:1734-1757).
fn bga_index(text: &str) -> Result<i32, String> {
    let mut chars = text.chars();
    let tens = chars.next().ok_or_else(too_few_arguments)?;
    let ones = chars.next().ok_or_else(too_few_arguments)?;
    let tens = tens
        .to_digit(10)
        .ok_or_else(|| format!("Bad Int32 format: [{tens}]"))?;
    let ones = ones
        .to_digit(10)
        .ok_or_else(|| format!("Bad Int32 format: [{ones}]"))?;
    Ok((10 * tens + ones) as i32)
}

fn first_number(value: &str) -> Option<f64> {
    let replaced = replace_decimal_comma(value);
    let chars: Vec<char> = replaced.chars().collect();
    for i in 0..chars.len() {
        if let Some(end) = number_token_at(&chars, i) {
            let token: String = chars[i..end].iter().collect();
            return token.parse::<f64>().ok().filter(|value| value.is_finite());
        }
    }
    None
}

fn all_numbers(value: &str) -> Vec<f64> {
    let replaced = replace_decimal_comma(value);
    let chars: Vec<char> = replaced.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        match number_token_at(&chars, i) {
            Some(end) if end > i => {
                let token: String = chars[i..end].iter().collect();
                if let Ok(v) = token.parse::<f64>() {
                    out.push(v);
                }
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

fn truncate_to_i32(v: f64) -> i32 {
    // Kotlin Double.toInt(): NaN → 0, out-of-range saturates.
    if v.is_nan() {
        0
    } else {
        v.clamp(i32::MIN as f64, i32::MAX as f64) as i32
    }
}

fn first_int(value: &str) -> Option<i32> {
    let replaced = normalize_whitespace(value);
    let first = replaced.split([',', '\u{FF0C}']).next().unwrap_or("");
    first_number(first).map(truncate_to_i32)
}

/// `#DANTICKCOLOR`: the `#RRGGBB` (or bare `RRGGBB`) colour ColorTranslator.FromHtml
/// accepts for the dan plate tint. Anything else keeps the previous colour.
fn parse_dan_tick_color(value: &str) -> Option<DanTickColor> {
    let text = value.trim();
    let digits = text.strip_prefix('#').unwrap_or(text);
    (digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
        .map(DanTickColor::from)
}

/// Complex #SCROLL values like `2+3i`. Port of COMPLEX_COMPONENT_REGEX split:
/// the token never contains whitespace, so only sign boundaries split —
/// and never after an exponent marker (e/E).
fn complex_number(value: &str) -> (f64, f64) {
    let normalized_ws = normalize_whitespace(value);
    let token = normalized_ws.split_whitespace().next();
    let token = match token {
        Some(t) => replace_decimal_comma(t),
        None => return (f64::NAN, f64::NAN),
    };
    let chars: Vec<char> = token.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for (i, c) in chars.iter().enumerate() {
        if (*c == '+' || *c == '-') && i > 0 {
            let prev = chars[i - 1];
            if prev != 'e' && prev != 'E' {
                parts.push(std::mem::take(&mut current));
            }
        }
        current.push(*c);
    }
    parts.push(current);
    if parts.is_empty() {
        return (f64::NAN, f64::NAN);
    }
    let imaginary_first = parts[0].to_ascii_lowercase().ends_with('i');
    let mut real = 0.0;
    let mut imaginary = 0.0;
    let count = parts.len().min(2);
    for (i, part_text) in parts.iter().take(count).enumerate() {
        let target = if imaginary_first { 1 - i } else { i };
        let mut part = part_text.replace(' ', "");
        if target == 1 && part.to_ascii_lowercase().ends_with('i') {
            part.pop();
            if part.is_empty() || part == "+" || part == "-" {
                part.push('1');
            }
        }
        let number: f64 = match part.parse() {
            Ok(v) => v,
            Err(_) => return (f64::NAN, f64::NAN),
        };
        if target == 0 {
            real = number;
        } else {
            imaginary = number;
        }
    }
    (real, imaginary)
}

fn looks_like_measure(line: &str) -> bool {
    let t = normalize_whitespace(line);
    if t.is_empty() || t.contains(':') {
        return false;
    }
    t.chars()
        .all(|c| c.is_whitespace() || c.is_ascii_alphanumeric() || matches!(c, '#' | ','))
}

fn note_type_for(ch: char) -> Option<NoteType> {
    Some(match ch {
        '1' => NoteType::Don,
        '2' => NoteType::Kat,
        '3' => NoteType::DonBig,
        '4' => NoteType::KatBig,
        '5' => NoteType::Roll,
        '6' => NoteType::RollBig,
        '7' => NoteType::Balloon,
        '9' => NoteType::Kusudama,
        'A' => NoteType::DonHand,
        'B' => NoteType::KatHand,
        'C' => NoteType::Mine,
        'D' => NoteType::FuseRoll,
        'F' => NoteType::Adlib,
        'G' => NoteType::Kadon,
        'H' => NoteType::RollClap,
        'I' => NoteType::RollKat,
        _ => return None, // '0', unknown chars → treated as gap
    })
}

// ---- per-stream clock ----
#[derive(Clone, Debug)]
struct Clock {
    bpm: f64,
    scroll: f32,
    num: i32,
    den: i32,
    measure_start_ms: f64,
    delay_ms: f64,
    measure_start_scroll: f64,
    delay_scroll: f64,
    measure_elapsed_ms: f64,
    measure_elapsed_scroll: f64,
    char_idx: i32,
    char_count: i32,
    bar_visible: bool,
    scroll_y: f32,
    scroll_mode: ScrollMode,
    scroll_direction: i32,
    gogo: bool,
    sudden_show_ms: f64,
    sudden_move_ms: f64,
}

impl Clock {
    fn new(bpm: f64, scroll: f32) -> Clock {
        Clock {
            bpm,
            scroll,
            num: 4,
            den: 4,
            measure_start_ms: 0.0,
            delay_ms: 0.0,
            measure_start_scroll: 0.0,
            delay_scroll: 0.0,
            measure_elapsed_ms: 0.0,
            measure_elapsed_scroll: 0.0,
            char_idx: 0,
            char_count: 1,
            bar_visible: true,
            scroll_y: 0.0,
            scroll_mode: ScrollMode::Normal,
            scroll_direction: 0,
            gogo: false,
            sudden_show_ms: f64::INFINITY,
            sudden_move_ms: f64::INFINITY,
        }
    }

    fn measure_dur(&self) -> f64 {
        4.0 * self.num as f64 / self.den as f64 * 60000.0 / self.bpm
    }

    /// OpenTaiko advances one character with the BPM/measure active at that character.
    fn note_time(&self) -> f64 {
        self.measure_start_ms + self.delay_ms + self.measure_elapsed_ms
    }

    /// OpenTaiko's BM/HB cursor: sixteen units per 4/4 measure.
    fn measure_scroll_dur(&self) -> f64 {
        16.0 * self.num as f64 / self.den as f64
    }

    fn scroll_position(&self) -> f64 {
        self.measure_start_scroll + self.delay_scroll + self.measure_elapsed_scroll
    }
}

#[derive(Clone, Debug)]
struct RawNote {
    kind: NoteType,
    time_ms: f64,
    branch: i32,
    measure: i32,
    balloon_hits: i32,
    end_time_ms: f64,
    scroll: f32,
    scroll_y: f32,
    scroll_mode: ScrollMode,
    scroll_position: f64,
    sudden: bool,
    jp: bool,
    hb: bool,
    bpm: f64,
    sudden_show_ms: f64,
    sudden_move_ms: f64,
    gogo: bool,
    fixed_senote: Option<i32>,
    partner_note: bool,
    scroll_direction: i32,
    roll_end: Option<TjaRollEnd>,
    id: u32,
}

impl RawNote {
    fn new(kind: NoteType, time_ms: f64, branch: i32, measure: i32) -> RawNote {
        RawNote {
            kind,
            time_ms,
            branch,
            measure,
            balloon_hits: 5,
            end_time_ms: -1.0,
            scroll: 1.0,
            scroll_y: 0.0,
            scroll_mode: ScrollMode::Normal,
            scroll_position: 0.0,
            sudden: false,
            jp: false,
            hb: false,
            bpm: 120.0,
            sudden_show_ms: f64::INFINITY,
            sudden_move_ms: f64::INFINITY,
            gogo: false,
            fixed_senote: None,
            partner_note: false,
            scroll_direction: 0,
            roll_end: None,
            id: 0,
        }
    }
}

#[derive(Default)]
struct Seg {
    notes: Vec<RawNote>,
    bars: Vec<TjaBar>,
}

#[derive(Clone, Debug)]
struct Rng {
    start: f64,
    end: f64,
    branch: i32,
    segment_index: i32,
}

struct DanSongBuilder {
    title: String,
    subtitle: String,
    genre: String,
    file_name: String,
    score_init: i32,
    score_diff: i32,
    level: i32,
    level_decimal: Option<f64>,
    difficulty: i32,
    title_show: bool,
    start_time_ms: f64,
    end_time_ms: f64,
    exams: Vec<DanExam>,
}

impl DanSongBuilder {
    fn new() -> DanSongBuilder {
        DanSongBuilder {
            title: String::new(),
            subtitle: String::new(),
            genre: String::new(),
            file_name: String::new(),
            score_init: -1,
            score_diff: -1,
            level: 10,
            level_decimal: None,
            difficulty: 3,
            title_show: false,
            start_time_ms: 0.0,
            end_time_ms: -1.0,
            exams: Vec::new(),
        }
    }
}

type Scope = (i32, i32);

/// Timing commands that, when found between comma-less measure fragments,
/// are treated as embedded mid-measure commands.
const TIMING_COMMANDS: &[&str] = &[
    "DIRECTION",
    "SUDDEN",
    "JPOSSCROLL",
    "NMSCROLL",
    "BMSCROLL",
    "HBSCROLL",
    "NORM",
    "LEVELHOLD",
    "GOGOSTART",
    "GOGOEND",
    "SCROLL",
    "DELAY",
    "BPMCHANGE",
    "MEASURE",
    "BARLINE",
    "BARLINEON",
    "BARLINEOFF",
    "SECTION",
    "SENOTECHANGE",
    "PARTNERNOTE",
    "LYRIC",
];

const UNSUPPORTED_OPENTAIKO_COMMANDS: &[&str] = &[
    "CAMVMOVESTART",
    "CAMVMOVEEND",
    "CAMHMOVESTART",
    "CAMHMOVEEND",
    "CAMZOOMSTART",
    "CAMZOOMEND",
    "CAMROTATIONSTART",
    "CAMROTATIONEND",
    "CAMVSCALESTART",
    "CAMVSCALEEND",
    "CAMHSCALESTART",
    "CAMHSCALEEND",
    "BORDERCOLOR",
    "CAMHOFFSET",
    "CAMVOFFSET",
    "CAMZOOM",
    "CAMROTATION",
    "CAMHSCALE",
    "CAMVSCALE",
    "CAMRESET",
    "ENABLEDORON",
    "DISABLEDORON",
    "ADDOBJECT",
    "REMOVEOBJECT",
    "OBJVMOVESTART",
    "OBJVMOVEEND",
    "OBJHMOVESTART",
    "OBJHMOVEEND",
    "OBJVSCALESTART",
    "OBJVSCALEEND",
    "OBJHSCALESTART",
    "OBJHSCALEEND",
    "OBJROTATIONSTART",
    "OBJROTATIONEND",
    "OBJOPACITYSTART",
    "OBJOPACITYEND",
    "OBJCOLOR",
    "OBJY",
    "OBJX",
    "OBJVSCALE",
    "OBJHSCALE",
    "OBJROTATION",
    "OBJOPACITY",
    "CHANGETEXTURE",
    "RESETTEXTURE",
    "SETCONFIG",
    "OBJANIMSTART",
    "OBJANIMSTARTLOOP",
    "OBJANIMEND",
    "OBJFRAME",
    "GAMETYPE",
    "SPLITLANE",
    "MERGELANE",
];

pub struct ParseOptions<'a> {
    pub source_path: &'a str,
    /// External lyric files named by `LYRICS:`/`LYRICFILE:`, keyed by name.
    pub external_lyric_texts: HashMap<String, String>,
    /// BCP-47 language used to pick localized TITLE/SUBTITLE (e.g. "ja").
    pub locale: &'a str,
}

impl<'a> ParseOptions<'a> {
    pub fn new(source_path: &'a str) -> ParseOptions<'a> {
        ParseOptions {
            source_path,
            external_lyric_texts: HashMap::new(),
            locale: "en",
        }
    }
}

struct Parser {
    metadata: crate::model::SongMetadata,
    use_external_lyrics: bool,
    // file-level headers
    title: String,
    subtitle: String,
    maker: String,
    bpm: f64,
    wave: Option<String>,
    preimage: Option<String>,
    scene_presets: Vec<String>,
    localized_titles: Vec<(String, String)>,
    localized_subtitles: Vec<(String, String)>,
    offset_ms: f64,
    demo_start: Option<f64>,
    genre: Option<String>,
    song_volume: i32,
    se_volume: i32,
    head_scroll: f32,

    course: CourseId,
    level: i32,
    level_decimal: Option<f64>,
    dan_tick: i32,
    dan_tick_color: DanTickColor,
    score_init: i32,
    score_diff: i32,
    score_mode: i32,
    gauge_type: GaugeType,
    boom_rule: BoomRule,
    boom_rule_value: f64,
    gauge_increase_mode: GaugeIncreaseMode,
    balloons_common: Vec<i32>,
    balloons_branch: [Vec<i32>; 3],
    default_score_init: i32,
    default_score_diff: i32,
    default_score_mode: i32,
    default_gauge_type: GaugeType,
    default_boom_rule: BoomRule,
    default_boom_rule_value: f64,
    default_gauge_increase_mode: GaugeIncreaseMode,
    default_balloons_common: Vec<i32>,
    default_balloons_branch: [Vec<i32>; 3],
    default_dan_tick: i32,
    default_dan_tick_color: DanTickColor,
    saw_course_header: bool,
    tower_lives: Option<i32>,
    tower_type: Option<String>,
    side: Side,

    dan_songs: Vec<DanSongBuilder>,
    dan_active: Option<usize>,
    dan_nextsong_seen: bool,
    numeric_six_course: bool,

    courses: Vec<TjaCourse>,
    in_course: bool,
    /// `.KEY:value` headers before the first COURSE (the song's, CTja.cs ParseGlobalHeader), and those
    /// of the course being read (the next COURSE header starts a new set).
    custom_global: std::collections::BTreeMap<String, String>,
    custom_course: std::collections::BTreeMap<String, String>,
    seen_course: bool,

    clocks: [Clock; 3],
    common: Seg,
    branch_segs: Vec<[Option<Seg>; 3]>,
    branch_points: Vec<BranchPoint>,
    level_hold_times: Vec<f64>,
    level_hold_branches: Vec<std::collections::BTreeSet<i32>>,
    seg_end_times: Vec<f64>,
    branch_target: i32,
    /// Measures on the common path (CTja's `nCurrentMeasureCount` advances once per measure, CTja.cs:3181).
    common_measures: u32,
    /// Measures per branch section and path: section index -> [branch 0, branch 1, branch 2] (see `TjaCourse`).
    section_measures: std::collections::BTreeMap<usize, [u32; 3]>,
    round_robin: usize,
    in_branch_block: bool,
    branch_style: u8, // 0 undecided, 1 markers, 2 round-robin
    cond_type: String,
    cond_n: f64,
    cond_e: f64,
    cond_less: bool,
    cond_big_only: bool,
    cond_regular_only: bool,
    balloon_idx: [i32; 4],
    gogo: Vec<Rng>,
    sudden: Vec<Rng>,
    jp: Vec<Rng>,
    hb: Vec<Rng>,
    section_times: Vec<f64>,
    section_events: Vec<TjaSection>,
    gogo_open_by_scope: HashMap<Scope, usize>,
    sudden_open_by_scope: HashMap<Scope, usize>,
    jp_open_by_scope: HashMap<Scope, usize>,
    hb_open_by_scope: HashMap<Scope, usize>,
    initial_scroll_mode: ScrollMode,
    hb_mode: bool,
    fixed_senote: Option<i32>,
    partner_note: bool,
    unsupported_commands: Vec<UnsupportedTjaCommand>,
    rejected_commands: Vec<RejectedTjaCommand>,
    movie: Option<String>,
    movie_offset_ms: f64,
    bga_videos: Vec<(i32, String)>,
    cut_scene_intro: Option<CutSceneDef>,
    cut_scene_outros: Vec<CutSceneDef>,
    video_events: Vec<TjaVideoEvent>,
    lyrics: Vec<TjaLyric>,
    /// Registry of open rolls per emit clock (the registry copy carries
    /// timing metadata; the emitted note is patched through its `id`).
    open_rolls: [Option<RawNote>; 3],
    measure_idx: i32,
    next_note_id: u32,
    jpos_scrolls: Vec<JPosScroll>,
    scroll_points: Vec<TjaScrollPoint>,
    tempo_changes: Vec<TjaTempo>,
    note_buffer: String,
    pending_embedded: Vec<(usize, String, String)>,
}

impl Parser {
    fn new(bpm: f64, use_external_lyrics: bool) -> Parser {
        let mut p = Parser {
            metadata: Default::default(),
            use_external_lyrics,
            title: String::new(),
            subtitle: String::new(),
            maker: String::new(),
            bpm,
            wave: None,
            preimage: None,
            scene_presets: Vec::new(),
            localized_titles: Vec::new(),
            localized_subtitles: Vec::new(),
            offset_ms: 0.0,
            demo_start: None,
            genre: None,
            song_volume: 100,
            se_volume: 100,
            head_scroll: 1.0,
            course: CourseId::parse("3"),
            level: 0,
            level_decimal: None,
            dan_tick: 0,
            dan_tick_color: DanTickColor::WHITE,
            score_init: -1,
            score_diff: -1,
            score_mode: -1,
            gauge_type: GaugeType::Normal,
            boom_rule: BoomRule::Scale,
            boom_rule_value: 4.0,
            gauge_increase_mode: GaugeIncreaseMode::Normal,
            balloons_common: Vec::new(),
            balloons_branch: [Vec::new(), Vec::new(), Vec::new()],
            default_score_init: -1,
            default_score_diff: -1,
            default_score_mode: -1,
            default_gauge_type: GaugeType::Normal,
            default_boom_rule: BoomRule::Scale,
            default_boom_rule_value: 4.0,
            default_gauge_increase_mode: GaugeIncreaseMode::Normal,
            default_balloons_common: Vec::new(),
            default_balloons_branch: [Vec::new(), Vec::new(), Vec::new()],
            default_dan_tick: 0,
            default_dan_tick_color: DanTickColor::WHITE,
            saw_course_header: false,
            tower_lives: None,
            tower_type: None,
            side: Side::Both,
            dan_songs: Vec::new(),
            dan_active: None,
            dan_nextsong_seen: false,
            numeric_six_course: false,
            courses: Vec::new(),
            in_course: false,
            custom_global: Default::default(),
            custom_course: Default::default(),
            seen_course: false,
            clocks: [
                Clock::new(bpm, 1.0),
                Clock::new(bpm, 1.0),
                Clock::new(bpm, 1.0),
            ],
            common: Seg::default(),
            branch_segs: Vec::new(),
            branch_points: Vec::new(),
            level_hold_times: Vec::new(),
            level_hold_branches: Vec::new(),
            seg_end_times: Vec::new(),
            branch_target: -1,
            common_measures: 0,
            section_measures: std::collections::BTreeMap::new(),
            round_robin: 0,
            in_branch_block: false,
            branch_style: 0,
            cond_type: String::new(),
            cond_n: 0.0,
            cond_e: 0.0,
            cond_less: false,
            cond_big_only: false,
            cond_regular_only: false,
            balloon_idx: [0, 0, 0, 0],
            gogo: Vec::new(),
            sudden: Vec::new(),
            jp: Vec::new(),
            hb: Vec::new(),
            section_times: Vec::new(),
            section_events: Vec::new(),
            gogo_open_by_scope: HashMap::new(),
            sudden_open_by_scope: HashMap::new(),
            jp_open_by_scope: HashMap::new(),
            hb_open_by_scope: HashMap::new(),
            initial_scroll_mode: ScrollMode::Normal,
            hb_mode: false,
            fixed_senote: None,
            partner_note: false,
            unsupported_commands: Vec::new(),
            rejected_commands: Vec::new(),
            movie: None,
            movie_offset_ms: 0.0,
            bga_videos: Vec::new(),
            cut_scene_intro: None,
            cut_scene_outros: Vec::new(),
            video_events: Vec::new(),
            lyrics: Vec::new(),
            open_rolls: [None, None, None],
            measure_idx: 0,
            next_note_id: 1,
            jpos_scrolls: Vec::new(),
            scroll_points: Vec::new(),
            tempo_changes: Vec::new(),
            note_buffer: String::new(),
            pending_embedded: Vec::new(),
        };
        p.reset_course_state(bpm);
        p
    }

    fn cur_clock_idx(&self) -> usize {
        if (0..=2).contains(&self.branch_target) {
            self.branch_target as usize
        } else {
            0
        }
    }

    fn cur_time(&self) -> f64 {
        self.clocks[self.cur_clock_idx()].note_time()
    }

    /// (count, indices) of the clocks a command applies to.
    fn clock_idxs(&self) -> (usize, [usize; 3]) {
        if self.branch_target < 0 {
            (3, [0, 1, 2])
        } else {
            (1, [self.branch_target as usize, 0, 0])
        }
    }

    fn event_branch(&self) -> i32 {
        if (0..=2).contains(&self.branch_target) {
            self.branch_target
        } else {
            -1
        }
    }

    fn event_segment(&self) -> i32 {
        if self.event_branch() >= 0 {
            (self.branch_segs.len().wrapping_sub(1)) as i32
        } else {
            -1
        }
    }

    fn event_scope(&self) -> Scope {
        (self.event_branch(), self.event_segment())
    }

    fn seg_for(&mut self, ci: usize) -> &mut Seg {
        if self.branch_target < 0 {
            return &mut self.common;
        }
        match self.branch_segs.last_mut().and_then(|arr| arr[ci].as_mut()) {
            Some(seg) => seg,
            None => &mut self.common,
        }
    }

    /// Patch an emitted note's end time through its unique id (the Rust
    /// replacement for the Kotlin implementation's shared RawNote mutation).
    fn patch_note_end(&mut self, id: u32, end: f64, roll_end: TjaRollEnd) {
        // IDs increase as notes are appended; segments are not time-sorted
        // until finish_course. Avoid rescanning every earlier chip per roll.
        let segments = std::iter::once(&mut self.common).chain(
            self.branch_segs
                .iter_mut()
                .rev()
                .flat_map(|branches| branches.iter_mut().flatten()),
        );
        for segment in segments {
            if let Ok(index) = segment.notes.binary_search_by_key(&id, |note| note.id) {
                let note = &mut segment.notes[index];
                note.end_time_ms = end;
                note.roll_end = Some(roll_end);
                return;
            }
        }
    }

    /// Close the open roll on `clock` at `end` (only if still unclosed).
    /// `remove` mirrors Kotlin's `openRolls.remove(key)` for the '8' terminator.
    fn close_roll(&mut self, clock: usize, end: f64, remove: bool) {
        let cur = self.open_rolls[clock]
            .as_ref()
            .map(|rn| (rn.id, rn.end_time_ms));
        let Some((id, cur_end)) = cur else {
            return;
        };
        if cur_end < 0.0 {
            let (sudden, sudden_move_ms) = self.open_rolls[clock]
                .as_ref()
                .map(|rn| (rn.sudden, rn.sudden_move_ms))
                .unwrap_or((false, f64::INFINITY));
            let clock_state = &self.clocks[clock];
            let roll_end = TjaRollEnd {
                time_ms: end,
                bpm: clock_state.bpm,
                scroll: clock_state.scroll,
                scroll_y: clock_state.scroll_y,
                scroll_mode: clock_state.scroll_mode,
                scroll_position: clock_state.scroll_position(),
                sudden,
                sudden_move_ms,
                scroll_direction: clock_state.scroll_direction,
            };
            self.patch_note_end(id, end, roll_end);
            if let Some(rn) = self.open_rolls[clock].as_mut() {
                rn.end_time_ms = end;
                rn.roll_end = Some(roll_end);
            }
        }
        if remove {
            self.open_rolls[clock] = None;
        }
    }

    fn reset_course_state(&mut self, bpm_val: f64) {
        for clock in self.clocks.iter_mut() {
            *clock = Clock::new(bpm_val, self.head_scroll);
            clock.scroll_mode = self.initial_scroll_mode;
        }
        self.common = Seg::default();
        self.branch_segs.clear();
        self.branch_points.clear();
        self.level_hold_times.clear();
        self.level_hold_branches.clear();
        self.seg_end_times.clear();
        self.branch_target = -1;
        self.round_robin = 0;
        self.in_branch_block = false;
        self.branch_style = 0;
        self.balloon_idx = [0, 0, 0, 0];
        self.gogo.clear();
        self.sudden.clear();
        self.jp.clear();
        self.hb.clear();
        self.section_times.clear();
        self.section_events.clear();
        self.gogo_open_by_scope.clear();
        self.sudden_open_by_scope.clear();
        self.jp_open_by_scope.clear();
        self.hb_open_by_scope.clear();
        self.hb_mode = false;
        self.fixed_senote = None;
        self.partner_note = false;
        self.lyrics.clear();
        self.video_events.clear();
        self.open_rolls = [None, None, None];
        self.measure_idx = 0;
        self.next_note_id = 1;
        self.jpos_scrolls.clear();
        self.scroll_points.clear();
        self.tempo_changes.clear();
        self.note_buffer.clear();
        self.pending_embedded.clear();
    }

    // ---- course-header defaults ----

    fn reset_course_headers(&mut self) {
        self.level = 0;
        self.level_decimal = None;
        self.dan_tick = self.default_dan_tick;
        self.dan_tick_color = self.default_dan_tick_color;
        self.tower_lives = None;
        self.tower_type = None;
        self.side = Side::Both;
        self.score_init = self.default_score_init;
        self.score_diff = self.default_score_diff;
        self.score_mode = self.default_score_mode;
        self.gauge_type = self.default_gauge_type;
        self.boom_rule = self.default_boom_rule;
        self.boom_rule_value = self.default_boom_rule_value;
        self.gauge_increase_mode = self.default_gauge_increase_mode;
        self.balloons_common = self.default_balloons_common.clone();
        self.balloons_branch = self.default_balloons_branch.clone();
    }

    fn select_course(&mut self, raw: &str) {
        self.course = CourseId::parse(raw);
        self.numeric_six_course = raw.trim() == "6";
        self.reset_course_headers();
        self.dan_songs.clear();
        self.dan_active = None;
        self.dan_nextsong_seen = false;
        self.saw_course_header = true;
    }

    fn set_score_init(&mut self, value: i32) {
        self.score_init = value;
        if !self.saw_course_header {
            self.default_score_init = value;
        }
    }

    fn set_score_diff(&mut self, value: i32) {
        self.score_diff = value;
        if !self.saw_course_header {
            self.default_score_diff = value;
        }
    }

    fn set_score_mode(&mut self, value: i32) {
        self.score_mode = value;
        if !self.saw_course_header {
            self.default_score_mode = value;
        }
    }

    fn set_gauge_type(&mut self, value: &str) {
        let parsed = match value.trim().to_ascii_lowercase().as_str() {
            "normal" => GaugeType::Normal,
            "hard" => GaugeType::Hard,
            "extreme" => GaugeType::Extreme,
            _ => return,
        };
        self.gauge_type = parsed;
        if !self.saw_course_header {
            self.default_gauge_type = parsed;
        }
    }

    fn set_boom_rule(&mut self, value: &str) {
        let replaced_value = value.replace('\u{FF0C}', ",");
        let parts: Vec<&str> = replaced_value
            .split([',', ' ', '\t'])
            .filter(|s| !s.is_empty())
            .collect();
        let parsed = match parts.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("scal") => BoomRule::Scale,
            Some("ratio") => BoomRule::Ratio,
            Some("fatal") => BoomRule::Fatal,
            _ => return,
        };
        let fallback = match parsed {
            BoomRule::Scale => 4.0,
            BoomRule::Ratio => 1.0,
            BoomRule::Fatal => 1.0,
        };
        let amount = parts
            .get(1)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(fallback);
        self.boom_rule = parsed;
        self.boom_rule_value = amount;
        if !self.saw_course_header {
            self.default_boom_rule = parsed;
            self.default_boom_rule_value = amount;
        }
    }

    fn set_gauge_increase_mode(&mut self, value: &str) {
        let parsed = match value.trim().to_ascii_lowercase().as_str() {
            "normal" => GaugeIncreaseMode::Normal,
            "floor" => GaugeIncreaseMode::Floor,
            "round" => GaugeIncreaseMode::Round,
            "ceiling" => GaugeIncreaseMode::Ceiling,
            "notfix" => GaugeIncreaseMode::NotFix,
            _ => return,
        };
        self.gauge_increase_mode = parsed;
        if !self.saw_course_header {
            self.default_gauge_increase_mode = parsed;
        }
    }

    fn set_dan_tick(&mut self, value: &str) {
        // CTja.cs "DANTICK": (int)ParseReal, truncating toward zero. The dan
        // plate wraps the index over the skin's frame count, so any integer is kept.
        if let Some(v) = first_number(value).filter(|v| v.is_finite()) {
            self.dan_tick = truncate_to_i32(v);
            if !self.saw_course_header {
                self.default_dan_tick = self.dan_tick;
            }
        }
    }

    fn set_dan_tick_color(&mut self, value: &str) {
        // CTja.cs "DANTICKCOLOR": ColorTranslator.FromHtml, i.e. #RRGGBB.
        if let Some(color) = parse_dan_tick_color(value) {
            self.dan_tick_color = color;
            if !self.saw_course_header {
                self.default_dan_tick_color = color;
            }
        }
    }

    fn set_level(&mut self, value: &str) {
        // CTja.cs "LEVEL": the level keeps its written decimals (the skin shows
        // a "+" when LevelDecimal - Level >= 0.5); the icon is decided per chart.
        let Some(v) = first_number(value).filter(|v| v.is_finite()) else {
            return;
        };
        self.level = truncate_to_i32(v);
        self.level_decimal = Some(v.max(0.0));
        if (0..5).contains(&self.course.index) {
            self.metadata.level_icons[self.course.index as usize] = if value.contains('.') {
                Some(if v.fract() >= 0.5 { 2 } else { 0 })
            } else {
                None
            };
        }
    }

    fn set_balloons(&mut self, value: &[i32]) {
        self.balloons_common = value.to_vec();
        // OpenTaiko parses BALLOON identically to BALLOONNOR (CTja.cs), so
        // chips inside Normal-branch regions consume the same list. The
        // common list stays for charts with no #BRANCHSTART sections.
        self.balloons_branch[0] = value.to_vec();
        if !self.saw_course_header {
            self.default_balloons_common = value.to_vec();
            self.default_balloons_branch[0] = value.to_vec();
        }
    }

    fn set_branch_balloons(&mut self, branch: usize, value: &[i32]) {
        self.balloons_branch[branch] = value.to_vec();
        if !self.saw_course_header {
            self.default_balloons_branch[branch] = value.to_vec();
        }
    }

    fn dan_current(&mut self) -> usize {
        if let Some(idx) = self.dan_active {
            return idx;
        }
        self.dan_songs.push(DanSongBuilder::new());
        let idx = self.dan_songs.len() - 1;
        self.dan_active = Some(idx);
        idx
    }

    fn dan_exam_line(&mut self, key: &str, value: &str) {
        let slot = key
            .strip_prefix("EXAM")
            .map(str::trim)
            .and_then(|s| s.parse::<i32>().ok())
            .filter(|s| (1..=7).contains(s))
            .unwrap_or(1);
        let parts: Vec<String> = value
            .replace('\u{FF0C}', ",")
            .split(',')
            .map(|s| s.trim().to_string())
            .collect();
        let kind = match parts.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("jp") => DanExamType::JudgePerfect,
            Some("jg") => DanExamType::JudgeGood,
            Some("jb") => DanExamType::JudgeBad,
            Some("s") => DanExamType::Score,
            Some("r") => DanExamType::Roll,
            Some("h") => DanExamType::Hit,
            Some("c") => DanExamType::Combo,
            Some("a") => DanExamType::Accuracy,
            Some("ja") => DanExamType::JudgeAlib,
            Some("jm") => DanExamType::JudgeMine,
            Some("pp") => DanExamType::PercentPerfect,
            _ => DanExamType::Gauge,
        };
        // CTja requires both borders; a missing 4th field keeps the default 以上 range.
        let red = match parts.get(1).and_then(|s| s.parse::<i32>().ok()) {
            Some(v) => v,
            None => return,
        };
        let gold = match parts.get(2).and_then(|s| s.parse::<i32>().ok()) {
            Some(v) => v,
            None => return,
        };
        let less = parts
            .get(3)
            .map(|s| s.eq_ignore_ascii_case("l"))
            .unwrap_or(false);
        let idx = self.dan_current();
        self.dan_songs[idx].exams.push(DanExam {
            slot,
            individual: self.dan_nextsong_seen,
            kind,
            red_value: red,
            gold_value: gold,
            less,
        });
    }
}
