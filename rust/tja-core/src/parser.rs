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
//! The Kotlin oracle mutates a shared RawNote object that lives in both the
//! segment list and the open-roll map. Rust cannot share mutable ownership the
//! same way, so open rolls are tracked as a registry and closures of an open
//! roll patch the emitted note through its unique `id`.

use std::collections::HashMap;

use crate::lyrics::parse_lyric_file;
use crate::model::*;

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
    if bytes.starts_with(&[0xff,0xfe]) || bytes.starts_with(&[0xfe,0xff]) {
        let encoding=if bytes[0]==0xff {encoding_rs::UTF_16LE} else {encoding_rs::UTF_16BE};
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
    "BGAON",
    "BGAOFF",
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
    saw_course_header: bool,
    tower_lives: Option<i32>,
    tower_type: Option<String>,
    side: Side,

    dan_songs: Vec<DanSongBuilder>,
    dan_active: Option<usize>,

    courses: Vec<TjaCourse>,
    in_course: bool,

    clocks: [Clock; 3],
    common: Seg,
    branch_segs: Vec<[Option<Seg>; 3]>,
    branch_points: Vec<BranchPoint>,
    level_hold_times: Vec<f64>,
    level_hold_branches: Vec<std::collections::BTreeSet<i32>>,
    seg_end_times: Vec<f64>,
    branch_target: i32,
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
            saw_course_header: false,
            tower_lives: None,
            tower_type: None,
            side: Side::Both,
            dan_songs: Vec::new(),
            dan_active: None,
            courses: Vec::new(),
            in_course: false,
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
    /// replacement for the Kotlin oracle's shared RawNote mutation).
    fn patch_note_end(&mut self, id: u32, end: f64, roll_end: TjaRollEnd) {
        // IDs increase as notes are appended; segments are not time-sorted
        // until finish_course. Avoid rescanning every earlier chip per roll.
        let segments = std::iter::once(&mut self.common).chain(
            self.branch_segs.iter_mut().rev().flat_map(|branches| branches.iter_mut().flatten()),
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
        self.reset_course_headers();
        self.dan_songs.clear();
        self.dan_active = None;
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
            kind,
            red_value: red,
            gold_value: gold,
            less,
        });
    }

    fn apply_command(&mut self, cmd: &str, arg: &str, _mid_measure: bool) {
        let cmd = cmd.to_ascii_uppercase();
        let (count, idxs) = self.clock_idxs();
        match cmd.as_str() {
            "BPMCHANGE" | "BPM" => {
                if let Some(v) = first_number(arg).filter(|v| v.is_finite() && *v > 0.0) {
                    self.tempo_changes.push(TjaTempo {
                        time_ms: self.cur_time(), bpm: v,
                        branch: self.event_branch(), segment_index: self.event_segment(),
                    });
                    for &i in &idxs[..count] {
                        self.clocks[i].bpm = v;
                    }
                }
            }
            "MEASURE" => {
                let normalized = normalize_whitespace(arg);
                let mut parts = normalized.split('/');
                let n = parts.next().map(str::trim).and_then(first_number);
                let d = parts.next().map(str::trim).and_then(first_number);
                if let (Some(n), Some(d)) = (n, d) {
                    let (n, d) = (truncate_to_i32(n), truncate_to_i32(d));
                    if n > 0 && d > 0 {
                        for &i in &idxs[..count] {
                            self.clocks[i].num = n;
                            self.clocks[i].den = d;
                        }
                    }
                }
            }
            "SCROLL" => {
                let (x, y) = complex_number(arg);
                if x.is_finite() && y.is_finite() {
                    for &i in &idxs[..count] {
                        self.clocks[i].scroll = x as f32;
                        self.clocks[i].scroll_y = y as f32;
                    }
                }
            }
            "DIRECTION" => {
                if let Some(value) = first_number(arg) {
                    // CTja stores scroll direction in the per-branch scroll state.
                    // A direction command inside #E must not leak into #N/#M.
                    for &i in &idxs[..count] {
                        self.clocks[i].scroll_direction = truncate_to_i32(value);
                    }
                }
            }
            "DELAY" => {
                if let Some(v) = first_number(arg).filter(|v| v.is_finite()) {
                    for &i in &idxs[..count] {
                        let c = &mut self.clocks[i];
                        c.delay_ms += v * 1000.0;
                        c.delay_scroll += v * 1000.0 * c.bpm / 15000.0;
                    }
                }
            }
            "GOGOSTART" => {
                for &i in &idxs[..count] {
                    self.clocks[i].gogo = true;
                }
                let scope = self.event_scope();
                let start = self.cur_time();
                self.gogo_open_by_scope.insert(scope, self.gogo.len());
                self.gogo.push(Rng {
                    start,
                    end: -1.0,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            }
            "GOGOEND" => {
                for &i in &idxs[..count] {
                    self.clocks[i].gogo = false;
                }
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.gogo_open_by_scope.remove(&scope) {
                    if let Some(r) = self.gogo.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "BARLINE" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = true;
                }
                let ci = self.cur_clock_idx();
                let c = self.clocks[ci].clone();
                let bar = TjaBar {
                    time_ms: c.note_time(),
                    visible: true,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                    scroll_position: c.scroll_position(),
                    scroll_mode: c.scroll_mode,
                    scroll: c.scroll,
                    bpm: c.bpm,
                };
                self.seg_for(ci).bars.push(bar);
            }
            "BARLINEON" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = true;
                }
            }
            "BARLINEOFF" => {
                for &i in &idxs[..count] {
                    self.clocks[i].bar_visible = false;
                }
            }
            "SUDDEN" => {
                let values = all_numbers(arg);
                if values.len() >= 2 {
                    let show_ms = values[0] * 1000.0;
                    let move_ms = values[1] * 1000.0;
                    // CTja treats sub-millisecond/zero offsets as disabled.
                    let show = if show_ms.is_finite() && show_ms.abs() >= 1.0 {
                        show_ms
                    } else {
                        f64::INFINITY
                    };
                    let move_val = if move_ms.is_finite() && move_ms.abs() >= 1.0 {
                        move_ms.trunc()
                    } else {
                        f64::INFINITY
                    };
                    for &i in &idxs[..count] {
                        self.clocks[i].sudden_show_ms = show;
                        self.clocks[i].sudden_move_ms = move_val;
                    }
                    let scope = self.event_scope();
                    let t = self.cur_time();
                    if let Some(idx) = self.sudden_open_by_scope.remove(&scope) {
                        if let Some(r) = self.sudden.get_mut(idx) {
                            r.end = t;
                        }
                    }
                    if show.is_finite() || move_val.is_finite() {
                        self.sudden_open_by_scope.insert(scope, self.sudden.len());
                        self.sudden.push(Rng {
                            start: t,
                            end: -1.0,
                            branch: self.event_branch(),
                            segment_index: self.event_segment(),
                        });
                    }
                }
            }
            "JPOSSCROLL" => {
                let normalized = normalize_whitespace(arg);
                let parts: Vec<&str> = normalized.split_whitespace().collect();
                let duration = parts.first().and_then(|s| first_number(s));
                let (dx, dy) = complex_number(parts.get(1).copied().unwrap_or(""));
                let direction = parts
                    .get(2)
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(0);
                if let Some(duration) = duration.filter(|_| dx.is_finite() && dy.is_finite()) {
                    let sign = if direction == 0 { -1.0 } else { 1.0 };
                    let time = self.cur_time();
                    let scope_branch = self.event_branch();
                    let scope_segment = self.event_segment();
                    if let Some(previous_index) = self
                        .jpos_scrolls
                        .iter()
                        .rposition(|j| j.branch == scope_branch && j.segment_index == scope_segment)
                    {
                        let previous = self.jpos_scrolls[previous_index].clone();
                        let elapsed = (time - previous.time_ms).max(0.0);
                        if previous.move_duration_ms > 0.0 && elapsed < previous.move_duration_ms {
                            let ratio = elapsed / previous.move_duration_ms;
                            self.jpos_scrolls[previous_index] = JPosScroll {
                                time_ms: previous.time_ms,
                                move_duration_ms: elapsed,
                                delta_x: previous.delta_x * ratio as f32,
                                delta_y: previous.delta_y * ratio as f32,
                                direction: previous.direction,
                                branch: previous.branch,
                                segment_index: previous.segment_index,
                            };
                        }
                    }
                    self.jpos_scrolls.push(JPosScroll {
                        time_ms: time,
                        move_duration_ms: duration.max(0.0) * 1000.0,
                        delta_x: (dx * sign) as f32,
                        delta_y: (dy * sign) as f32,
                        direction,
                        branch: scope_branch,
                        segment_index: scope_segment,
                    });
                }
            }
            "NMSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Normal;
                }
                self.hb_mode = false;
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "BMSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Bm;
                }
                self.hb_mode = false;
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
            }
            "HBSCROLL" => {
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Hb;
                }
                self.hb_mode = true;
                let scope = self.event_scope();
                if !self.hb_open_by_scope.contains_key(&scope) {
                    let start = self.cur_time();
                    self.hb_open_by_scope.insert(scope, self.hb.len());
                    self.hb.push(Rng {
                        start,
                        end: -1.0,
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                }
            }
            "NORM" => {
                let scope = self.event_scope();
                let t = self.cur_time();
                if let Some(idx) = self.hb_open_by_scope.remove(&scope) {
                    if let Some(r) = self.hb.get_mut(idx) {
                        r.end = t;
                    }
                }
                self.hb_mode = false;
                for &i in &idxs[..count] {
                    self.clocks[i].scroll_mode = ScrollMode::Normal;
                }
            }
            "SENOTECHANGE" => {
                if let Some(v) = first_number(arg).map(truncate_to_i32).filter(|v| *v >= 1) {
                    self.fixed_senote = Some(v - 1);
                }
            }
            "PARTNERNOTE" => self.partner_note = true,
            "LYRIC" => {
                if !self.use_external_lyrics {
                    self.lyrics.push(TjaLyric {
                        time_ms: self.cur_time(),
                        text: arg.to_string(),
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                }
            }
            "LEVELHOLD" => {
                if (0..=2).contains(&self.branch_target) && !self.level_hold_branches.is_empty() {
                    self.level_hold_branches
                        .last_mut()
                        .unwrap()
                        .insert(self.branch_target);
                } else {
                    self.level_hold_times.push(self.cur_time());
                }
            }
            "NEXTSONG" => {
                // CTja.cs #NEXTSONG: the dan-i medley boundary; fields describe the
                // song that FOLLOWS the boundary. A NEXTSONG before any content
                // names the first song instead of closing it.
                if self.course.is_dan() {
                    let parts: Vec<String> = arg
                        .replace('\u{FF0C}', ",")
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .collect();
                    // Kotlin `danActive === danSongs.firstOrNull()`: also true
                    // when BOTH are null (no medley state yet), which makes an
                    // opening #NEXTSONG a complete no-op — no curtain shift.
                    let at_start = self.measure_idx == 0
                        && self.note_buffer.is_empty()
                        && self.cur_time() == 0.0
                        && (self.dan_active == Some(0)
                            || (self.dan_active.is_none() && self.dan_songs.is_empty()));
                    if at_start {
                        if let Some(first) = self.dan_songs.first_mut() {
                            first.title = parts.first().cloned().unwrap_or_default();
                            first.subtitle = parts.get(1).cloned().unwrap_or_default();
                            first.genre = parts.get(2).cloned().unwrap_or_default();
                            first.file_name = parts.get(3).cloned().unwrap_or_default();
                            if let Some(v) = parts.get(4).and_then(|s| s.parse::<i32>().ok()) {
                                first.score_init = v;
                            }
                            if let Some(v) = parts.get(5).and_then(|s| s.parse::<i32>().ok()) {
                                first.score_diff = v;
                            }
                            if let Some(v) = parts.get(6).and_then(|s| s.parse::<i32>().ok()) {
                                first.level = v;
                            }
                            if let Some(v) = parts.get(7).and_then(|s| s.parse::<i32>().ok()) {
                                first.difficulty = v.clamp(0, 4);
                            }
                            if let Some(v) = parts.get(8).and_then(|s| s.parse::<bool>().ok()) {
                                first.title_show = v;
                            }
                        }
                    } else {
                        let previous = self.dan_current();
                        if self.dan_songs[previous].end_time_ms < 0.0 {
                            self.dan_songs[previous].end_time_ms = self.cur_time();
                        }
                        // Curtain: CTja's msDanNextSongDelay shifts every later note
                        // (global boundary, unlike branch-scoped #DELAY).
                        for c in self.clocks.iter_mut() {
                            c.delay_ms += 6200.0;
                            c.delay_scroll += 6200.0 * c.bpm / 15000.0;
                        }
                        let mut next = DanSongBuilder::new();
                        next.title = parts.first().cloned().unwrap_or_default();
                        next.subtitle = parts.get(1).cloned().unwrap_or_default();
                        next.genre = parts.get(2).cloned().unwrap_or_default();
                        next.file_name = parts.get(3).cloned().unwrap_or_default();
                        next.score_init = parts
                            .get(4)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(-1);
                        next.score_diff = parts
                            .get(5)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(-1);
                        next.level = parts
                            .get(6)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(10);
                        next.difficulty = parts
                            .get(7)
                            .and_then(|s| s.parse::<i32>().ok())
                            .unwrap_or(3)
                            .clamp(0, 4);
                        next.title_show = parts
                            .get(8)
                            .and_then(|s| s.parse::<bool>().ok())
                            .unwrap_or(false);
                        next.start_time_ms = self.cur_time();
                        self.dan_songs.push(next);
                        self.dan_active = Some(self.dan_songs.len() - 1);
                    }
                }
            }
            _ => {}
        }
    }

    fn in_ranges(list: &[Rng], t: f64, branch: i32, segment: i32) -> bool {
        list.iter().any(|r| {
            (r.branch < 0 || (r.branch == branch && r.segment_index == segment))
                && t >= r.start
                && (r.end < 0.0 || t < r.end)
        })
    }

    fn balloon_list_for(&self, branch: i32) -> &[i32] {
        match branch {
            0 => &self.balloons_branch[0],
            1 => &self.balloons_branch[1],
            2 => &self.balloons_branch[2],
            _ => &self.balloons_common,
        }
    }

    // ---- buffered note feeding: a measure ends ONLY at ',' and may span lines ----

    fn flush_measure(&mut self) {
        let buffer = std::mem::take(&mut self.note_buffer);
        let chars: String = buffer.replace(',', "");
        let embedded = std::mem::take(&mut self.pending_embedded);
        let chars_vec: Vec<char> = chars.chars().collect();
        let char_count = chars_vec.len();

        let (clock_count, clock_idx_arr) = self.clock_idxs();
        for &ci in &clock_idx_arr[..clock_count] {
            let c = &mut self.clocks[ci];
            c.char_idx = 0;
            c.char_count = (char_count as i32).max(1);
            c.measure_elapsed_ms = 0.0;
            c.measure_elapsed_scroll = 0.0;
        }

        // content is emitted ONCE (common seg or the targeted branch seg);
        // all common clocks advance in sync so branch clocks stay aligned
        let emit_clock = if self.branch_target < 0 {
            0
        } else {
            self.branch_target as usize
        };
        {
            let c = self.clocks[emit_clock].clone();
            let bar = TjaBar {
                time_ms: c.measure_start_ms + c.delay_ms,
                visible: c.bar_visible,
                branch: self.branch_target,
                segment_index: self.event_segment(),
                scroll_position: c.scroll_position(),
                scroll_mode: c.scroll_mode,
                scroll: c.scroll,
                bpm: c.bpm,
            };
            self.seg_for(emit_clock).bars.push(bar);
        }

        let mut emb_idx = 0usize;
        for (idx, ch) in chars_vec.iter().take(char_count).enumerate() {
            // run embedded commands up to and including this cursor position
            loop {
                if emb_idx >= embedded.len() || (embedded[emb_idx].0 as i32) > idx as i32 {
                    break;
                }
                let (pos, cm, ar) = embedded[emb_idx].clone();
                emb_idx += 1;
                if cm.eq_ignore_ascii_case("SECTION") {
                    let time = self.cur_time();
                    self.section_times.push(time);
                    self.section_events.push(TjaSection {
                        time_ms: time,
                        branch: self.event_branch(),
                        segment_index: self.event_segment(),
                    });
                } else {
                    let mid = pos > 0 && pos < char_count;
                    self.apply_command(&cm, &ar, mid);
                }
            }
            let ch = *ch;
            let c = self.clocks[emit_clock].clone();
            self.scroll_points.push(TjaScrollPoint {
                time_ms: c.note_time(),
                scroll_position: c.scroll_position(),
                bpm: c.bpm,
                branch: self.branch_target,
            });
            if ch == '8' {
                self.close_roll(emit_clock, c.note_time(), true);
            } else if let Some(kind) = note_type_for(ch) {
                let repeated_roll_head = kind.is_roll()
                    && self.open_rolls[emit_clock]
                        .as_ref()
                        .is_some_and(|open| open.end_time_ms < 0.0);
                if !repeated_roll_head {
                    // TaikoJiro/OpenTaiko compatibility: any non-roll chip
                    // implicitly terminates an unended roll at this cursor.
                    if !kind.is_roll() {
                        self.close_roll(emit_clock, c.note_time(), false);
                    }
                    let mut rn =
                        RawNote::new(kind, c.note_time(), self.branch_target, self.measure_idx);
                    rn.scroll = c.scroll;
                    rn.scroll_y = c.scroll_y;
                    rn.scroll_mode = c.scroll_mode;
                    rn.scroll_position = c.scroll_position();
                    rn.bpm = c.bpm;
                    rn.sudden = c.sudden_show_ms.is_finite()
                        || c.sudden_move_ms.is_finite()
                        || Self::in_ranges(
                            &self.sudden,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.jp = self.jp_open_by_scope.contains_key(&self.event_scope())
                        || Self::in_ranges(
                            &self.jp,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.hb = c.scroll_mode == ScrollMode::Hb
                        || Self::in_ranges(
                            &self.hb,
                            rn.time_ms,
                            self.branch_target,
                            self.branch_segs.len().wrapping_sub(1) as i32,
                        );
                    rn.sudden_show_ms = c.sudden_show_ms;
                    rn.sudden_move_ms = c.sudden_move_ms;
                    rn.gogo = c.gogo;
                    rn.fixed_senote = self.fixed_senote;
                    rn.partner_note =
                        self.partner_note || kind == NoteType::DonHand || kind == NoteType::KatHand;
                    rn.scroll_direction = c.scroll_direction;
                    rn.id = self.next_note_id;
                    self.next_note_id += 1;
                    if kind.is_balloon() {
                        self.close_roll(emit_clock, c.note_time(), false);
                        let list = self.balloon_list_for(self.branch_target);
                        let bi_idx = (self.branch_target + 1) as usize;
                        let bi =
                            (self.balloon_idx[bi_idx] as usize).min(list.len().saturating_sub(1));
                        rn.balloon_hits = if list.is_empty() { 5 } else { list[bi] };
                        self.balloon_idx[bi_idx] += 1;
                        self.open_rolls[emit_clock] = Some(rn.clone());
                    } else if kind.is_roll() {
                        self.close_roll(emit_clock, c.note_time(), false);
                        self.open_rolls[emit_clock] = Some(rn.clone());
                    }
                    self.seg_for(emit_clock).notes.push(rn);
                }
            } else if ch != '0' {
                // OpenTaiko keeps unknown symbols as timed blanks, but still
                // closes an active roll at that subdivision.
                self.close_roll(emit_clock, c.note_time(), false);
            }
            // OpenTaiko's SENote/partner commands are one-shot note-symbol commands.
            self.fixed_senote = None;
            self.partner_note = false;
            // Advance exactly as CTja.cs does: the next character uses the
            // timing and measure ratio active after this character.
            for &ci in &clock_idx_arr[..clock_count] {
                let advance = &mut self.clocks[ci];
                advance.measure_elapsed_ms += 15000.0 / advance.bpm
                    * (advance.num as f64 / advance.den as f64)
                    * (16.0 / advance.char_count as f64);
                advance.measure_elapsed_scroll +=
                    (advance.num as f64 / advance.den as f64) * (16.0 / advance.char_count as f64);
                advance.char_idx += 1;
            }
        }
        // embedded commands at position len-1 or later-but-≤len-1 that have not run
        while emb_idx < embedded.len() && (embedded[emb_idx].0 as i32) < char_count as i32 {
            let (pos, cm, ar) = embedded[emb_idx].clone();
            emb_idx += 1;
            if cm.eq_ignore_ascii_case("SECTION") {
                let time = self.cur_time();
                self.section_times.push(time);
                self.section_events.push(TjaSection {
                    time_ms: time,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            } else {
                let mid = pos > 0 && pos < char_count;
                self.apply_command(&cm, &ar, mid);
            }
        }
        for &ci in &clock_idx_arr[..clock_count] {
            let c = &mut self.clocks[ci];
            if char_count == 0 {
                c.measure_elapsed_ms = c.measure_dur();
                c.measure_elapsed_scroll = c.measure_scroll_dur();
                let point = TjaScrollPoint {
                    time_ms: c.measure_start_ms + c.delay_ms,
                    scroll_position: c.scroll_position(),
                    bpm: c.bpm,
                    branch: self.branch_target,
                };
                self.scroll_points.push(point);
            }
            c.measure_start_ms += c.measure_elapsed_ms;
            c.measure_start_scroll += c.measure_elapsed_scroll;
            c.char_idx = 0;
            c.char_count = 1;
            c.measure_elapsed_ms = 0.0;
            c.measure_elapsed_scroll = 0.0;
        }
        // A command immediately before the comma belongs to the next cursor.
        while emb_idx < embedded.len() && (embedded[emb_idx].0 as i32) <= char_count as i32 {
            let (pos, cm, ar) = embedded[emb_idx].clone();
            emb_idx += 1;
            if cm.eq_ignore_ascii_case("SECTION") {
                let time = self.cur_time();
                self.section_times.push(time);
                self.section_events.push(TjaSection {
                    time_ms: time,
                    branch: self.event_branch(),
                    segment_index: self.event_segment(),
                });
            } else {
                let mid = pos > 0 && pos < char_count;
                self.apply_command(&cm, &ar, mid);
            }
        }
        self.measure_idx += 1;
        self.pending_embedded = Vec::new();
        if self.in_branch_block && self.branch_style == 2 {
            self.round_robin = (self.round_robin + 1) % 3;
            self.branch_target = -1;
        }
    }

    fn feed_note_text(&mut self, text: &str) {
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0usize;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '#' {
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '#' && chars[j] != ',' {
                    j += 1;
                }
                let body = normalize_whitespace(&chars[i + 1..j].iter().collect::<String>());
                let sp = body.find(char::is_whitespace);
                let cmd = match sp {
                    Some(s) => body[..s].to_ascii_uppercase(),
                    None => body.to_ascii_uppercase(),
                };
                let arg = match sp {
                    Some(s) => body[s..].trim().to_string(),
                    None => String::new(),
                };
                if self.note_buffer.is_empty() {
                    self.apply_command(&cmd, &arg, false);
                } else {
                    self.pending_embedded
                        .push((self.note_buffer.chars().count(), cmd, arg));
                }
                i = j;
            } else {
                if !ch.is_whitespace() {
                    self.note_buffer.extend(ch.to_uppercase());
                }
                if ch == ',' {
                    self.flush_measure();
                }
                i += 1;
            }
        }
    }

    fn start_branch(&mut self, arg: &str) {
        // CTja resets one-shot note-symbol commands when a branch section starts.
        // An unended common roll cannot cross a branch boundary. Close it at
        // the split cursor before branch-local clocks start accumulating.
        let branch_start_time = self.cur_time();
        let has_open_roll = self.open_rolls.iter().flatten().any(|n| n.end_time_ms < 0.0);
        for clock in 0..3 {
            self.close_roll(clock, branch_start_time, false);
        }
        // Kotlin max(): close_roll only applies when end < 0, matching the
        // `if (note.endTimeMs < 0) note.endTimeMs = maxOf(...)` guard.
        self.open_rolls = [None, None, None];
        self.fixed_senote = None;
        self.partner_note = false;
        let normalized_arg = normalize_whitespace(arg);
        // Kotlin split(Regex("[,\\s]+")): separator runs collapse to one split,
        // and a leading separator yields a leading empty token.
        let parts: Vec<&str> = split_on_separator_runs(&normalized_arg);
        let raw_token = parts.first().copied().unwrap_or("");
        let normalized = raw_token.to_ascii_lowercase();
        let less_prefix = normalized.starts_with('l');
        let condition_token = normalized
            .strip_prefix('l')
            .unwrap_or(&normalized)
            .split('-')
            .next()
            .unwrap_or("")
            .to_string();
        let regular_only_token = normalized
            .split_once('-')
            .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(&condition_token));
        let parsed_normal = parts
            .get(1)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let parsed_expert = parts
            .get(2)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let valid_condition = matches!(
            condition_token.as_str(),
            "p" | "pp" | "jb" | "r" | "rb" | "s" | "d" | "jp" | "jg"
        ) && parsed_normal.is_some()
            && parsed_expert.is_some();
        self.cond_type = if valid_condition {
            condition_token.clone()
        } else {
            String::new()
        };
        self.cond_less = valid_condition
            && (less_prefix
                || parts
                    .get(3)
                    .map(|s| s.eq_ignore_ascii_case("l"))
                    .unwrap_or(false));
        self.cond_n = parsed_normal.unwrap_or(0.0);
        self.cond_e = parsed_expert.unwrap_or(0.0);
        self.cond_regular_only = valid_condition && regular_only_token;
        self.cond_big_only = valid_condition
            && condition_token != "s"
            && !self.cond_regular_only
            && (condition_token == "d"
                || raw_token
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_uppercase())
                    .unwrap_or(false));
        self.in_branch_block = true;
        self.round_robin = 0;
        self.branch_style = 0;
        // CTja.GetBranchJudgeChipTime: decide at the last real bar line;
        // roll conditions include the end of the last roll in that measure.
        // Hidden bar lines still count. Do this before adding the new segment.
        let segments = std::iter::once(&self.common)
            .chain(self.branch_segs.iter().flat_map(|branches| branches.iter().flatten()));
        let last_bar = segments.clone().flat_map(|seg| &seg.bars)
            .map(|bar| bar.time_ms).reduce(f64::max)
            .unwrap_or(-4.0 * 60_000.0 / self.bpm);
        let mut judge_time_ms = last_bar;
        if matches!(self.cond_type.as_str(), "r" | "rb") {
            let last_end = segments.flat_map(|seg| &seg.notes)
                .filter(|note| note.end_time_ms >= 0.0)
                .map(|note| note.end_time_ms).reduce(f64::max).unwrap_or(last_bar);
            judge_time_ms = if has_open_roll { branch_start_time }
                else { last_end.max(last_bar).min(branch_start_time).max(last_bar) };
        }
        self.branch_segs.push([None, None, None]);
        self.level_hold_branches.push(Default::default());
        self.branch_points.push(BranchPoint {
            time_ms: self.cur_time(),
            judge_time_ms,
            cond_type: self.cond_type.clone(),
            threshold_normal: self.cond_n,
            threshold_expert: self.cond_e,
            less_than: self.cond_less,
            segment_index: (self.branch_segs.len() - 1) as i32,
            big_only: self.cond_big_only,
            regular_only: self.cond_regular_only,
            level_hold_branches: Vec::new(),
        });
    }

    fn end_branch(&mut self) {
        // Do not carry a pending SENote/partner marker into the common chart.
        self.fixed_senote = None;
        self.partner_note = false;
        let end_idx = if (0..=2).contains(&self.branch_target) {
            self.branch_target as usize
        } else {
            // Kotlin maxByOrNull: first index reaching the maximum note time.
            let mut best = 0usize;
            let mut best_time = f64::NEG_INFINITY;
            for i in 0..3 {
                let t = self.clocks[i].note_time();
                if t > best_time {
                    best_time = t;
                    best = i;
                }
            }
            best
        };
        // #BRANCHEND is a hard cursor boundary. A roll started in one
        // branch must not remain open while post-branch common notes advance.
        let branch_end_time = self.clocks[end_idx].note_time();
        for clock in 0..3 {
            self.close_roll(clock, branch_end_time, false);
        }
        self.open_rolls = [None, None, None];
        self.in_branch_block = false;
        self.branch_target = -1;
        if !self.branch_segs.is_empty() {
            let end_clock = self.clocks[end_idx].clone();
            for i in 0..3 {
                self.clocks[i] = end_clock.clone();
            }
            self.seg_end_times.push(end_clock.note_time());
        }
    }

    fn finish_course(&mut self, external_lyrics: &[TjaLyric]) {
        if !self.in_course {
            return;
        }
        if self.in_branch_block && !self.branch_segs.is_empty() {
            self.end_branch();
        }
        let t = self.cur_time();
        // close any rolls still open at the course end
        let mut closures: Vec<(u32, f64, TjaRollEnd)> = Vec::new();
        for (clock_index, roll) in self.open_rolls.iter().enumerate() {
            if let Some(rn) = roll {
                if rn.end_time_ms < 0.0 {
                    let end = rn.time_ms.max(self.clocks[clock_index].note_time());
                    let clock = &self.clocks[clock_index];
                    closures.push((
                        rn.id,
                        end,
                        TjaRollEnd {
                            time_ms: end,
                            bpm: clock.bpm,
                            scroll: clock.scroll,
                            scroll_y: clock.scroll_y,
                            scroll_mode: clock.scroll_mode,
                            scroll_position: clock.scroll_position(),
                            sudden: rn.sudden,
                            sudden_move_ms: rn.sudden_move_ms,
                            scroll_direction: clock.scroll_direction,
                        },
                    ));
                }
            }
        }
        for (id, end, roll_end) in closures {
            self.patch_note_end(id, end, roll_end);
        }
        let close_ranges = |ranges: &mut Vec<Rng>, open: &HashMap<Scope, usize>, t: f64| {
            for idx in open.values() {
                if let Some(r) = ranges.get_mut(*idx) {
                    r.end = t;
                }
            }
        };
        close_ranges(&mut self.gogo, &self.gogo_open_by_scope, t);
        close_ranges(&mut self.sudden, &self.sudden_open_by_scope, t);
        close_ranges(&mut self.jp, &self.jp_open_by_scope, t);
        close_ranges(&mut self.hb, &self.hb_open_by_scope, t);
        self.gogo_open_by_scope.clear();
        self.sudden_open_by_scope.clear();
        self.jp_open_by_scope.clear();
        self.hb_open_by_scope.clear();

        // OFFSET: audio lead-in; positive OFFSET = notes earlier relative to audio start
        let shift = -self.offset_ms;
        let convert_all = |notes: &[RawNote]| -> Vec<TjaNote> {
            notes.iter().map(|rn| convert_note(rn, shift)).collect()
        };
        let mut common_notes = convert_all(&self.common.notes);
        common_notes.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let branch_segments: Vec<[Vec<TjaNote>; 3]> = self
            .branch_segs
            .iter()
            .map(|arr| {
                let mut out: [Vec<TjaNote>; 3] = Default::default();
                for b in 0..3 {
                    let mut notes: Vec<RawNote> = match &arr[b] {
                        Some(seg) => seg.notes.clone(),
                        None => Vec::new(),
                    };
                    notes.sort_by(|a, b| {
                        a.time_ms
                            .partial_cmp(&b.time_ms)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    out[b] = notes.iter().map(|rn| convert_note(rn, shift)).collect();
                }
                out
            })
            .collect();
        let branch_notes: [Vec<TjaNote>; 3] = if self.branch_segs.is_empty() {
            Default::default()
        } else {
            let mut out: [Vec<TjaNote>; 3] = Default::default();
            for seg in &branch_segments {
                for b in 0..3 {
                    out[b].extend(seg[b].iter().cloned());
                }
            }
            out
        };
        let mut bars_out: Vec<TjaBar> = self.common.bars.clone();
        for arr in &self.branch_segs {
            for seg in arr.iter().flatten() {
                bars_out.extend(seg.bars.iter().cloned());
            }
        }
        bars_out.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let bars_shifted: Vec<TjaBar> = bars_out
            .into_iter()
            .map(|mut b| {
                b.time_ms += shift;
                b
            })
            .collect();

        let has_branch = !self.branch_segs.is_empty();

        // Dan-i medley: close the trailing segment; times shift with OFFSET like notes.
        if self.course.is_dan() {
            let last = self.dan_current();
            if self.dan_songs[last].end_time_ms < 0.0 {
                self.dan_songs[last].end_time_ms = t;
            }
        }
        let dan_songs_out: Vec<DanSong> = if self.course.is_dan() {
            self.dan_songs
                .iter()
                .map(|b| DanSong {
                    title: if b.title.is_empty() {
                        self.title.clone()
                    } else {
                        b.title.clone()
                    },
                    subtitle: b.subtitle.clone(),
                    genre: b.genre.clone(),
                    file_name: b.file_name.clone(),
                    score_init: b.score_init,
                    score_diff: b.score_diff,
                    level: b.level,
                    difficulty: b.difficulty,
                    title_show: b.title_show,
                    exams: b.exams.clone(),
                    start_time_ms: b.start_time_ms + shift,
                    end_time_ms: b.end_time_ms + shift,
                })
                .collect()
        } else {
            Vec::new()
        };

        let points: Vec<BranchPoint> = self
            .branch_points
            .iter()
            .enumerate()
            .map(|(index, bp)| BranchPoint {
                time_ms: bp.time_ms + shift,
                judge_time_ms: bp.judge_time_ms + shift,
                level_hold_branches: self
                    .level_hold_branches
                    .get(index)
                    .map(|s| s.iter().copied().collect())
                    .unwrap_or_default(),
                ..bp.clone()
            })
            .collect();

        let range_out = |ranges: &[Rng]| -> Vec<TjaRange> {
            ranges
                .iter()
                .map(|r| TjaRange {
                    start: r.start + shift,
                    end: (if r.end < 0.0 { t } else { r.end }) + shift,
                    branch: r.branch,
                    segment_index: r.segment_index,
                })
                .collect()
        };

        let mut lyrics_out: Vec<TjaLyric> = if self.use_external_lyrics {
            external_lyrics.to_vec()
        } else {
            self.lyrics.clone()
        };
        for l in lyrics_out.iter_mut() {
            l.time_ms += shift;
        }
        lyrics_out.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut section_events: Vec<TjaSection> = self.section_events.clone();
        for s in section_events.iter_mut() {
            s.time_ms += shift;
        }
        section_events.sort_by(|a, b| {
            a.time_ms
                .partial_cmp(&b.time_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut jpos = self.jpos_scrolls.clone();
        for j in jpos.iter_mut() {
            j.time_ms += shift;
        }
        jpos.sort_by(|left, right| left.time_ms.total_cmp(&right.time_ms));
        let mut scroll_points = self.scroll_points.clone();
        for sp in scroll_points.iter_mut() {
            sp.time_ms += shift;
        }

        let mut course = TjaCourse {
            course: self.course.clone(),
            level: self.level,
            notes: common_notes,
            branch_segments,
            branch_notes,
            bars: bars_shifted,
            branch_points: points,
            score_init: if self.score_init >= 0 {
                self.score_init
            } else {
                300
            },
            score_diff: if self.score_diff >= 0 {
                self.score_diff
            } else {
                120
            },
            score_mode: if self.score_mode >= 0 {
                self.score_mode
            } else {
                1
            },
            has_branch,
            segment_end_times: self.seg_end_times.iter().map(|t| t + shift).collect(),
            gogo_ranges: range_out(&self.gogo),
            jp_ranges: range_out(&self.jp),
            hb_ranges: range_out(&self.hb),
            section_times: self.section_times.iter().map(|t| t + shift).collect(),
            section_events,
            lyrics: lyrics_out,
            level_hold_times: self.level_hold_times.iter().map(|t| t + shift).collect(),
            jpos_scrolls: jpos,
            scroll_points,
            tempo_changes: self.tempo_changes.iter().map(|event| TjaTempo {
                time_ms: event.time_ms+shift, ..*event
            }).collect(),
            bpm: if self.bpm > 0.0 { self.bpm } else { 120.0 },
            gauge_type: self.gauge_type,
            boom_rule: self.boom_rule,
            boom_rule_value: self.boom_rule_value,
            chart_end_time_ms: t + shift,
            gauge_increase_mode: self.gauge_increase_mode,
            dan_songs: dan_songs_out,
            tower_lives: if self.course.is_tower() {
                self.tower_lives
            } else {
                None
            },
            tower_type: if self.course.is_tower() {
                self.tower_type.clone()
            } else {
                None
            },
            side: self.side,
            ..Default::default()
        };
        course.init_derived();
        self.courses.push(course);
        self.in_course = false;
    }
}

fn convert_note(rn: &RawNote, shift: f64) -> TjaNote {
    TjaNote {
        time_ms: rn.time_ms + shift,
        kind: rn.kind,
        balloon_hits: rn.balloon_hits,
        end_time_ms: (if rn.end_time_ms < 0.0 {
            rn.time_ms
        } else {
            rn.end_time_ms
        }) + shift,
        measure_index: rn.measure,
        branch: rn.branch,
        scroll: rn.scroll,
        sudden: rn.sudden,
        jp: rn.jp,
        hb: rn.hb,
        bpm: rn.bpm,
        scroll_y: rn.scroll_y,
        scroll_mode: rn.scroll_mode,
        scroll_position: rn.scroll_position,
        sudden_show_ms: rn.sudden_show_ms,
        sudden_move_ms: rn.sudden_move_ms,
        gogo: rn.gogo,
        fixed_senote: rn.fixed_senote,
        partner_note: rn.partner_note,
        scroll_direction: rn.scroll_direction,
        roll_end: rn.roll_end.map(|mut state| {
            state.time_ms += shift;
            state
        }),
        id: rn.id,
    }
}

/// Split on runs of [, \s] like Kotlin `split(Regex("[,\\s]+"))`: separator
/// runs collapse, and a leading separator yields a leading empty token.
fn split_on_separator_runs(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == ',' || c.is_whitespace() {
            out.push(&s[start..i]);
            while i < bytes.len() {
                let c2 = bytes[i] as char;
                if c2 == ',' || c2.is_whitespace() {
                    i += 1;
                } else {
                    break;
                }
            }
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&s[start..]);
    out
}

/// Parse a TJA and, when supplied, the external lyric files named by
/// `LYRICS:`/`LYRICFILE:`. File I/O stays outside the core parser so the
/// same semantics work for local files and SAF documents.
pub fn parse(
    text: &str,
    source_path: &str,
    external_lyric_texts: &HashMap<String, String>,
    locale: &str,
) -> Result<TjaSong, ParseError> {
    parse_with(
        text,
        ParseOptions {
            source_path,
            external_lyric_texts: external_lyric_texts.clone(),
            locale,
        },
    )
}

pub fn parse_with(text: &str, opts: ParseOptions<'_>) -> Result<TjaSong, ParseError> {
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let lines = kotlin_lines(stripped);

    // external lyrics: resolve references and parse the matched documents
    let mut external_lyrics: Vec<TjaLyric> = Vec::new();
    for reference in lyric_file_references(stripped) {
        let normalized = reference
            .replace('\\', "/")
            .trim_start_matches('/')
            .to_ascii_lowercase();
        let reference_basename = normalized.rsplit('/').next().unwrap_or("").to_string();
        let matched = opts
            .external_lyric_texts
            .iter()
            .find(|(name, _)| {
                let name_norm = name
                    .replace('\\', "/")
                    .trim_start_matches('/')
                    .to_ascii_lowercase();
                name_norm == normalized
                    || name_norm.rsplit('/').next().unwrap_or("") == reference_basename
            })
            .map(|(_, content)| content.clone());
        if let Some(content) = matched {
            if let Some(mut events) = parse_lyric_file(&reference, &content) {
                external_lyrics.append(&mut events);
            }
        }
    }
    external_lyrics.sort_by(|a, b| {
        a.time_ms
            .partial_cmp(&b.time_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let use_external_lyrics = !external_lyrics.is_empty();

    let mut p = Parser::new(120.0, use_external_lyrics);

    for (line_no, raw_line) in lines.iter().enumerate() {
        let line = normalize_whitespace(split_before(raw_line, "//"));
        if line.is_empty() {
            continue;
        }

        if let Some(cmd_body) = line.strip_prefix('#') {
            let body = normalize_whitespace(cmd_body);
            let sp = body.find(char::is_whitespace);
            let cmd = match sp {
                Some(s) => body[..s].to_ascii_uppercase(),
                None => body.to_ascii_uppercase(),
            };
            let arg = match sp {
                Some(s) => body[s..].trim().to_string(),
                None => String::new(),
            };
            if p.in_course && !p.note_buffer.is_empty() && TIMING_COMMANDS.contains(&cmd.as_str()) {
                // command between comma-less measure fragments: applies mid-measure
                p.feed_note_text(&line);
                continue;
            }
            match cmd.as_str() {
                ".FORCEGAUGE" => p.set_gauge_type(&arg),
                ".BOOMRULE" => p.set_boom_rule(&arg),
                "START" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.finish_course(&external_lyrics);
                    }
                    p.reset_course_state(if p.bpm > 0.0 { p.bpm } else { 120.0 });
                    p.in_course = true;
                }
                "END" => {
                    if !p.note_buffer.is_empty() {
                        p.flush_measure();
                    }
                    p.finish_course(&external_lyrics);
                }
                "SECTION" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        let time = p.cur_time();
                        p.section_times.push(time);
                        p.section_events.push(TjaSection {
                            time_ms: time,
                            branch: p.event_branch(),
                            segment_index: p.event_segment(),
                        });
                    }
                }
                "COURSE" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.finish_course(&external_lyrics);
                    }
                    p.select_course(&arg);
                }
                "LEVEL" => {
                    if let Some(v) = first_number(&arg).map(truncate_to_i32) {
                        p.level = v;
                        if (0..5).contains(&p.course.index) {
                            p.metadata.level_icons[p.course.index as usize] = if arg.contains('.') {
                                first_number(&arg).map(|n|if n.fract()>=0.5 {2} else {0})
                            } else {None};
                        }
                    }
                }
                "SCOREMODE" => {
                    if let Some(v) = first_number(&arg).map(truncate_to_i32) {
                        p.set_score_mode(v);
                    }
                }
                "SCOREINIT" => {
                    if let Some(v) = first_int(&arg) {
                        p.set_score_init(v);
                    }
                }
                "SCOREDIFF" => {
                    if let Some(v) = first_int(&arg) {
                        p.set_score_diff(v);
                    }
                }
                "GAUGEINCR" | "GAUGEINCREASE" => p.set_gauge_increase_mode(&arg),
                "BALLOON" => p.set_balloons(&parse_int_list(&arg)),
                "BALLOONNOR" => p.set_branch_balloons(0, &parse_int_list(&arg)),
                "BALLOONEXP" => p.set_branch_balloons(1, &parse_int_list(&arg)),
                "BALLOONMAS" => p.set_branch_balloons(2, &parse_int_list(&arg)),
                "BRANCHSTART" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.start_branch(&arg);
                    }
                }
                "BRANCHEND" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.end_branch();
                    }
                }
                "N" | "E" | "M" => {
                    if p.in_branch_block && !p.branch_segs.is_empty() {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.fixed_senote = None;
                        p.partner_note = false;
                        let target = match cmd.as_str() {
                            "N" => 0,
                            "E" => 1,
                            _ => 2,
                        };
                        p.branch_target = target;
                        p.branch_style = 1;
                        let last = p.branch_segs.len() - 1;
                        if p.branch_segs[last][target as usize].is_none() {
                            p.branch_segs[last][target as usize] = Some(Seg::default());
                        }
                    }
                }
                "NMSCROLL" | "BMSCROLL" | "HBSCROLL" => {
                    if p.in_course {
                        p.apply_command(&cmd, &arg, false);
                    } else {
                        p.initial_scroll_mode = match cmd.as_str() {
                            "BMSCROLL" => ScrollMode::Bm,
                            "HBSCROLL" => ScrollMode::Hb,
                            _ => ScrollMode::Normal,
                        };
                    }
                }
                "NEXTSONG" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.apply_command(&cmd, &arg, false);
                    }
                }
                other => {
                    if TIMING_COMMANDS.contains(&other) && p.in_course {
                        p.apply_command(other, &arg, false);
                    } else if UNSUPPORTED_OPENTAIKO_COMMANDS.contains(&other) {
                        p.unsupported_commands.push(UnsupportedTjaCommand {
                            command: format!("#{other}"),
                            line_no: line_no + 1,
                        });
                    }
                    // OpenTaiko also ignores commands outside its known command set.
                }
            }
            continue;
        }

        let colon = line.find(':');
        if colon.is_some_and(|c| c > 0) && !looks_like_measure(&line) {
            let colon = colon.unwrap();
            let key = line[..colon].trim().to_ascii_uppercase();
            let value = line[colon + 1..].trim().to_string();
            if key.starts_with("TITLE") && key.len() > "TITLE".len() {
                set_localized(&mut p.localized_titles, &key["TITLE".len()..], value);
                continue;
            }
            if key.starts_with("SUBTITLE") && key.len() > "SUBTITLE".len() {
                set_localized(&mut p.localized_subtitles, &key["SUBTITLE".len()..], value);
                continue;
            }
            match key.as_str() {
                "EXPLICIT" => p.metadata.explicit = value.starts_with('1'),
                "BGMOVIE" => p.metadata.movie = !value.is_empty(),
                "SCENEPRESET" => p.scene_presets = value.split(',').map(str::trim).filter(|s|!s.is_empty()).map(str::to_owned).collect(),
                "TITLE" => p.title = value,
                "SUBTITLE" => {
                    let mut stripped_value = value.as_str();
                    if let Some(rest) = stripped_value.strip_prefix("--") {
                        stripped_value = rest;
                    }
                    if let Some(rest) = stripped_value.strip_prefix("++") {
                        stripped_value = rest;
                    }
                    p.subtitle = stripped_value.to_string();
                }
                "MAKER" => p.maker = value,
                "BPM" => p.bpm = first_number(&value).filter(|value| *value > 0.0).unwrap_or(120.0),
                "WAVE" => {
                    if p.wave.is_none() {
                        p.wave = Some(value);
                    }
                }
                "PREIMAGE" => p.preimage = Some(value),
                "OFFSET" => p.offset_ms = first_number(&value).unwrap_or(0.0) * 1000.0,
                "DEMOSTART" => p.demo_start = Some(first_number(&value).unwrap_or(0.0) * 1000.0),
                "GENRE" => p.genre = Some(value),
                "SONGVOL" => {
                    if let Some(v) = first_number(&value).filter(|v| v.is_finite()) {
                        p.song_volume = truncate_to_i32(v).clamp(0, 100);
                    }
                }
                "SEVOL" => {
                    if let Some(v) = first_number(&value).filter(|v| v.is_finite()) {
                        p.se_volume = truncate_to_i32(v).clamp(0, 100);
                    }
                }
                "HEADSCROLL" => {
                    if let Some(v) = first_number(&value)
                        .map(|v| v as f32)
                        .filter(|v| v.is_finite())
                    {
                        p.head_scroll = v;
                        if p.in_course {
                            for clock in p.clocks.iter_mut() {
                                clock.scroll = v;
                                clock.scroll_y = 0.0;
                            }
                        }
                    }
                }
                "COURSE" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        p.finish_course(&external_lyrics);
                    }
                    p.select_course(&value);
                }
                "LEVEL" => {
                    if let Some(v) = first_number(&value).map(truncate_to_i32) {
                        p.level = v;
                        if (0..5).contains(&p.course.index) {
                            p.metadata.level_icons[p.course.index as usize] = if value.contains('.') {
                                first_number(&value).map(|n|if n.fract()>=0.5 {2} else {0})
                            } else {None};
                        }
                    }
                }
                "SCOREMODE" => {
                    if let Some(v) = first_number(&value).map(truncate_to_i32) {
                        p.set_score_mode(v);
                    }
                }
                "SCOREINIT" => {
                    if let Some(v) = first_int(&value) {
                        p.set_score_init(v);
                    }
                }
                "SCOREDIFF" => {
                    if let Some(v) = first_int(&value) {
                        p.set_score_diff(v);
                    }
                }
                "GAUGEINCR" | "GAUGEINCREASE" => p.set_gauge_increase_mode(&value),
                ".FORCEGAUGE" => p.set_gauge_type(&value),
                ".BOOMRULE" => p.set_boom_rule(&value),
                "BALLOON" => p.set_balloons(&parse_int_list(&value)),
                "BALLOONNOR" => p.set_branch_balloons(0, &parse_int_list(&value)),
                "BALLOONEXP" => p.set_branch_balloons(1, &parse_int_list(&value)),
                "BALLOONMAS" => p.set_branch_balloons(2, &parse_int_list(&value)),
                "LIFE" => {
                    if let Some(v) = first_number(&value).filter(|v| v.is_finite()) {
                        p.tower_lives = Some(truncate_to_i32(v));
                    }
                }
                "TOWERTYPE" => p.tower_type = if value.is_empty() { None } else { Some(value) },
                "SIDE" => {
                    if let Some(s) = parse_side(&value) {
                        p.side = s;
                    }
                }
                other => {
                    if (other == "EXAM" || other.starts_with("EXAM"))
                        && p.in_course
                        && p.course.is_dan()
                    {
                        p.dan_exam_line(other, &value);
                    }
                }
            }
            continue;
        }

        if !p.in_course {
            continue;
        }

        let is_measure = line.contains(',') || looks_like_measure(&line);
        if !is_measure {
            continue;
        }

        if p.in_branch_block && !p.branch_segs.is_empty() {
            if p.branch_style == 0 {
                p.branch_style = 2;
            }
            if p.branch_style == 2 {
                let rr = p.round_robin;
                p.branch_target = rr as i32;
                let last = p.branch_segs.len() - 1;
                if p.branch_segs[last][rr].is_none() {
                    p.branch_segs[last][rr] = Some(Seg::default());
                }
                p.feed_note_text(&line); // round-robin advance happens at flush
            } else {
                p.feed_note_text(&line);
            }
        } else {
            p.feed_note_text(&line);
        }
    }
    if p.in_course && !p.note_buffer.is_empty() {
        p.flush_measure();
    }
    p.finish_course(&external_lyrics);

    if p.courses.is_empty() {
        return Err(ParseError {
            message: "no playable course found".to_string(),
            line_no: 0,
        });
    }

    let localized = |list: &[(String, String)]| -> Option<String> {
        list.iter()
            .find(|(lang, _)| lang == opts.locale)
            .map(|(_, value)| value.clone())
    };
    let file_name = opts
        .source_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(opts.source_path);
    let title = localized(&p.localized_titles).unwrap_or_else(|| {
        if p.title.is_empty() {
            file_name.to_string()
        } else {
            p.title.clone()
        }
    });
    let subtitle = localized(&p.localized_subtitles).unwrap_or_else(|| p.subtitle.clone());

    for course in &p.courses {
        if (0..5).contains(&course.course.index) {
            p.metadata.branches[course.course.index as usize]=!course.branch_points.is_empty();
        }
    }
    Ok(TjaSong {
            metadata: p.metadata,
        title,
        subtitle,
        maker: p.maker,
        bpm: p.bpm,
        wave: p.wave,
        preimage: p.preimage,
        offset_ms: p.offset_ms,
        demo_start_ms: p.demo_start,
        genre: p.genre,
        courses: p.courses,
        source_path: opts.source_path.to_string(),
        song_volume: p.song_volume,
        se_volume: p.se_volume,
        head_scroll: p.head_scroll,
        scene_presets: p.scene_presets,
        localized_titles: p.localized_titles,
        localized_subtitles: p.localized_subtitles,
        unsupported_commands: p.unsupported_commands,
    })
}

fn set_localized(list: &mut Vec<(String, String)>, lang: &str, value: String) {
    let lang = lang.to_ascii_lowercase();
    if let Some(entry) = list.iter_mut().find(|(l, _)| *l == lang) {
        entry.1 = value;
    } else {
        list.push((lang, value));
    }
}

fn parse_int_list(arg: &str) -> Vec<i32> {
    arg.split(',')
        .map(str::trim)
        .filter_map(|s| s.parse::<i32>().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NoteType;

    fn parse_min(text: &str) -> TjaSong {
        parse_with(text, ParseOptions::new("test.tja")).expect("parse")
    }

    #[test]
    fn overflowing_timing_headers_do_not_poison_note_times() {
        let song = parse_min("BPM:1e999\nOFFSET:1e999\nDEMOSTART:1e999\nCOURSE:Oni\n#START\n1111,\n#END\n");
        assert_eq!(song.bpm, 120.0);
        assert_eq!(song.offset_ms, 0.0);
        assert_eq!(song.demo_start_ms, Some(0.0));
        assert!(song.courses[0].notes.iter().all(|note| note.time_ms.is_finite()));
    }

    #[test]
    fn many_balloons_preserve_counts_and_end_times_across_branches() {
        let counts = (1..=1000).map(|n| n.to_string()).collect::<Vec<_>>().join(",");
        let measures = "7800,\n".repeat(1000);
        let text = format!("BPM:120\nCOURSE:Oni\nBALLOON:{counts}\nBALLOONEXP:{counts}\nBALLOONMAS:{counts}\n#START\n{measures}#BRANCHSTART p,50,80\n#N\n{measures}#E\n{measures}#M\n{measures}#BRANCHEND\n#END\n");
        let started = std::time::Instant::now();
        let song = parse_min(&text);
        eprintln!("4000-balloon parse: {:?}", started.elapsed());
        let course = &song.courses[0];
        let balloons: Vec<_> = course.notes.iter().chain(course.branch_notes.iter().flatten())
            .filter(|n| n.kind.is_balloon()).collect();
        assert_eq!(balloons.len(), 4000);
        for note in balloons {
            assert!((1..=1000).contains(&note.balloon_hits));
            assert!((note.end_time_ms - note.time_ms - 500.0).abs() < 0.001);
            assert_eq!(note.roll_end.as_ref().unwrap().time_ms, note.end_time_ms);
        }
    }

    #[test]
    fn offset_shifts_note_times() {
        // measure 1 empty (2000ms @120bpm), '2' sits one char (500ms) into
        // measure 2; OFFSET:-2 s shifts notes +2000 ms like the Kotlin oracle.
        let song = parse_min(
            "TITLE:Offset\nBPM:120\nWAVE:\nOFFSET:-2\nCOURSE:Oni\nLEVEL:3\n#START\n,\n0202,\n#END\n",
        );
        let course = song.courses.first().unwrap();
        let first = course
            .notes
            .iter()
            .min_by(|a, b| a.time_ms.partial_cmp(&b.time_ms).unwrap())
            .unwrap();
        assert_eq!(first.time_ms, 4500.0);
    }

    #[test]
    fn dan_nextsong_preserves_per_segment_difficulty_and_title_visibility() {
        let song = parse_min(
            "COURSE:Dan\nBPM:120\n#START\nEXAM1:g,70,80\n\
             #NEXTSONG First,Artist,,first.ogg,350,80,9,2,true\n1111,\n\
             #NEXTSONG Second,Artist,,second.ogg,350,80,10,4,false\n2222,\n#END\n",
        );
        let dan_songs = &song.courses.first().unwrap().dan_songs;
        assert_eq!(dan_songs.len(), 2);
        assert_eq!(
            (dan_songs[0].difficulty, dan_songs[0].title_show),
            (2, true)
        );
        assert_eq!(
            (dan_songs[1].difficulty, dan_songs[1].title_show),
            (4, false)
        );
    }

    #[test]
    fn complex_scroll_preserved_on_notes() {
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#SCROLL 2+3i\n1122,\n#END\n");
        let course = song.courses.first().unwrap();
        assert_eq!(course.notes[0].scroll, 2.0);
        assert_eq!(course.notes[0].scroll_y, 3.0);
    }

    #[test]
    fn gogo_and_barline_ranges() {
        let song = parse_min(
            "BPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n11,#GOGOEND\n#BARLINEOFF\n22,\n#END\n",
        );
        let course = song.courses.first().unwrap();
        assert_eq!(course.gogo_ranges.len(), 1);
        assert!(course.notes.iter().filter(|n| n.gogo).count() >= 2);
        let last_bar = course.bars.last().unwrap();
        assert!(!last_bar.visible);
    }

    #[test]
    fn branch_markers_split_and_resync() {
        // #DELAY inside #N lengthens only the N clock; BRANCHEND resyncs all
        // clocks to the longest branch (Kotlin maxByOrNull semantics).
        let song = parse_min(
            "BPM:120\nCOURSE:Oni\n#START\n\
             #BRANCHSTART r,3,6\n\
             #N\n#DELAY 0.5\n10101,\n\
             #E\n101010101011,\n\
             #BRANCHEND\n\
             2002,\n\
             #END\n",
        );
        let course = song.courses.first().unwrap();
        assert!(course.has_branch);
        assert_eq!(course.branch_points.len(), 1);
        assert_eq!(course.branch_points[0].cond_type, "r");
        // Both measures fill their full duration (2000ms); the N delay shifts
        // only the N clock. BRANCHEND arrives while #E is targeted, so the
        // clocks resync to E's cursor (Kotlin `if (branchTarget in 0..2)
        // branchTarget else maxByOrNull`), ignoring the delayed N clock.
        let common_note = course
            .notes
            .iter()
            .min_by(|a, b| a.time_ms.partial_cmp(&b.time_ms).unwrap())
            .unwrap();
        assert!(
            (common_note.time_ms - 2000.0).abs() < 1e-6,
            "common note at {}",
            common_note.time_ms
        );
        assert_eq!(course.segment_end_times.len(), 1);
        assert!((course.segment_end_times[0] - 2000.0).abs() < 1e-6);
    }

    #[test]
    fn balloon_counts_from_common_list() {
        let song = parse_min("BPM:120\nCOURSE:Oni\nBALLOON:6,7\n#START\n7,8,7,8,7,8,7,8,\n#END\n");
        let course = song.courses.first().unwrap();
        let balloons: Vec<i32> = course
            .notes
            .iter()
            .filter(|n| n.kind.is_balloon())
            .map(|n| n.balloon_hits)
            .collect();
        // OpenTaiko requires one explicit end chip before the next balloon.
        // Once the list is exhausted OpenTaiko leaves the quota at its zero
        // field default; clamping to the last entry keeps such charts
        // playable instead of producing never-poppable balloons.
        assert_eq!(balloons, vec![6, 7, 7, 7]);
    }

    #[test]
    fn plain_balloon_list_feeds_the_normal_branch_region() {
        let song = parse_min(
            "BPM:120\nCOURSE:Oni\nBALLOON:6,7\n#START\n#BRANCHSTART p,0,0\n#N\n7,8,\n#E\n7,8,\n#M\n7,8,\n#BRANCHEND\n#END\n",
        );
        let course = song.courses.first().unwrap();
        let quota = |branch: usize| {
            course.branch_notes[branch]
                .iter()
                .find(|n| n.kind.is_balloon())
                .map(|n| n.balloon_hits)
        };
        // OpenTaiko parses BALLOON as BALLOONNOR (CTja.cs): Normal-branch
        // chips consume the plain list; branches without their own list keep
        // the empty-list default of 5.
        assert_eq!(quota(0), Some(6));
        assert_eq!(quota(1), Some(5));
        assert_eq!(quota(2), Some(5));
    }

    #[test]
    fn special_open_taiko_note_symbols_remain_distinct_for_rendering() {
        let song = parse_min("BPM:120\nCOURSE:Oni\nBALLOON:3\n#START\nC,\nF,\nG,\n9,\n#END\n");
        assert_eq!(
            song.courses[0]
                .notes
                .iter()
                .map(|note| note.kind)
                .collect::<Vec<_>>(),
            vec![
                NoteType::Mine,
                NoteType::Adlib,
                NoteType::Kadon,
                NoteType::Kusudama,
            ]
        );
    }

    #[test]
    fn note_symbol_map_matches_pinned_open_taiko() {
        let known = [
            ('1', NoteType::Don),
            ('2', NoteType::Kat),
            ('3', NoteType::DonBig),
            ('4', NoteType::KatBig),
            ('5', NoteType::Roll),
            ('6', NoteType::RollBig),
            ('7', NoteType::Balloon),
            ('9', NoteType::Kusudama),
            ('A', NoteType::DonHand),
            ('B', NoteType::KatHand),
            ('C', NoteType::Mine),
            ('D', NoteType::FuseRoll),
            ('F', NoteType::Adlib),
            ('G', NoteType::Kadon),
            ('H', NoteType::RollClap),
            ('I', NoteType::RollKat),
        ];
        for (symbol, kind) in known {
            assert_eq!(note_type_for(symbol), Some(kind), "symbol {symbol}");
        }
        for symbol in [
            '0', '8', 'E', 'J', 'K', 'L', 'M', 'N', 'O', 'P', 'Q', 'R', 'S', 'T', 'U', 'V', 'W',
            'X', 'Y', 'Z',
        ] {
            assert_eq!(note_type_for(symbol), None, "symbol {symbol}");
        }
    }

    #[test]
    fn unknown_opentaiko_symbols_are_timed_blanks_and_terminate_rolls() {
        // Against the pinned OpenTaiko NotesManager map, only F is ADLIB;
        // K/W/L are unknown symbols but still consume subdivisions and close a roll.
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n5,\nLKW\n1,\n#END\n");
        let notes = &song.courses[0].notes;
        assert_eq!(
            notes.iter().map(|note| note.kind).collect::<Vec<_>>(),
            vec![NoteType::Roll, NoteType::Don]
        );
        assert!((notes[0].end_time_ms - 2_000.0).abs() < 1e-6);
        assert!((notes[1].time_ms - 3_500.0).abs() < 1e-6);
    }

    #[test]
    fn empty_zero_symbol_does_not_terminate_a_roll() {
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n50,\n1,\n#END\n");
        let notes = &song.courses[0].notes;
        assert_eq!(
            notes.iter().map(|note| note.kind).collect::<Vec<_>>(),
            vec![NoteType::Roll, NoteType::Don]
        );
        assert!((notes[0].end_time_ms - 2_000.0).abs() < 1e-6);
        assert_eq!(notes[1].time_ms, notes[0].end_time_ms);
    }

    #[test]
    fn senote_applies_to_next_symbol_only() {
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#SENOTECHANGE 3\n1122,\n#END\n");
        let course = song.courses.first().unwrap();
        assert_eq!(course.notes[0].fixed_senote, Some(2));
        assert_eq!(course.notes[1].fixed_senote, None);
    }

    #[test]
    fn roll_ends_at_terminator_and_next_note() {
        // "555811": repeated roll heads remain blank until the explicit 8.
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n555811,\n#END\n");
        let course = song.courses.first().unwrap();
        let rolls: Vec<&TjaNote> = course
            .notes
            .iter()
            .filter(|n| n.kind == NoteType::Roll)
            .collect();
        assert_eq!(rolls.len(), 1);
        let step = 2000.0 / 6.0;
        assert_eq!(rolls[0].time_ms, 0.0);
        assert!((rolls[0].end_time_ms - step * 3.0).abs() < 1e-6);
        let end = rolls[0].roll_end.expect("closed roll keeps end state");
        assert_eq!(end.time_ms, rolls[0].end_time_ms);
        assert_eq!(end.bpm, 120.0);
        assert_eq!(end.scroll, 1.0);
        assert_eq!(
            course
                .notes
                .iter()
                .filter(|note| note.kind == NoteType::Don)
                .map(|note| note.time_ms)
                .collect::<Vec<_>>(),
            vec![step * 4.0, step * 5.0]
        );
    }

    #[test]
    fn roll_end_keeps_scroll_state_at_terminator() {
        let song =
            parse_min("BPM:120\nCOURSE:Oni\n#START\n5,\n#BPMCHANGE 240\n#SCROLL 2\n8,\n#END\n");
        let roll = song.courses[0]
            .notes
            .iter()
            .find(|note| note.kind == NoteType::Roll)
            .unwrap();
        let end = roll.roll_end.unwrap();
        assert_eq!(end.time_ms, roll.end_time_ms);
        assert_eq!(end.bpm, 240.0);
        assert_eq!(end.scroll, 2.0);
    }

    #[test]
    fn roll_end_inherits_head_sudden_offset() {
        let song =
            parse_min("BPM:120\nCOURSE:Oni\n#START\n#SUDDEN 1,0.2\n5,\n#SUDDEN 0,0\n8,\n#END\n");
        let roll = song.courses[0]
            .notes
            .iter()
            .find(|note| note.kind == NoteType::Roll)
            .unwrap();
        let end = roll.roll_end.unwrap();
        assert_eq!(roll.sudden_move_ms, 200.0);
        assert_eq!(end.sudden, roll.sudden);
        assert_eq!(end.sudden_move_ms, roll.sudden_move_ms);
    }

    #[test]
    fn header_side_and_tower() {
        let song = parse_min("COURSE:Tower\nLIFE:5\nTOWERTYPE:Big\nSIDE:ex\n#START\n11,\n#END\n");
        let course = song.courses.first().unwrap();
        assert_eq!(course.tower_lives, Some(5));
        assert_eq!(course.tower_type.as_deref(), Some("Big"));
        assert_eq!(course.side, Side::Ex);
    }

    #[test]
    fn decode_shift_jis_and_bom() {
        // 日 = 0x93 0xFA in Shift_JIS
        assert_eq!(decode(&[0x93, 0xFA]), "日");
        assert_eq!(decode(&[0xEF, 0xBB, 0xBF, 0x41]), "A");
        assert_eq!(decode("普通".as_bytes()), "普通");
    }

    #[test]
    fn decode_utf16_bom_preserves_japanese_headers() {
        let text="TITLE:日本語の曲名\nWAVE:音源.ogg\nCOURSE:Oni\n#START\n1000,\n#END\n";
        for little in [true,false] {
            let mut bytes=if little {vec![0xff,0xfe]} else {vec![0xfe,0xff]};
            for unit in text.encode_utf16() {bytes.extend(if little {unit.to_le_bytes()} else {unit.to_be_bytes()});}
            let decoded=decode(&bytes);
            assert_eq!(decoded,text);
            let song=parse_with(&decoded,ParseOptions::new("unicode.tja")).unwrap();
            assert_eq!(song.title,"日本語の曲名");
            assert_eq!(song.wave.as_deref(),Some("音源.ogg"));
        }
    }

    #[test]
    fn unknown_command_ignored_and_empty_course_fails() {
        let err = parse_with(
            "BPM:120\nCOURSE:Oni\n#UNKNOWNCMD 1\n",
            ParseOptions::new("x.tja"),
        );
        assert!(err.is_err());
        let song = parse_min("BPM:120\nCOURSE:Oni\n#START\n#WHAT\n11,\n#END\n");
        assert_eq!(song.courses.len(), 1);
        assert!(song.unsupported_commands.is_empty());
    }

    #[test]
    fn recognized_but_unimplemented_opentaiko_effects_are_reported_with_line_numbers() {
        let song = parse_min(
            "BPM:120\nCOURSE:Oni\n#START\n#BGAON 0\n#CAMVMOVESTART 1,2,100\n1111,\n#END\n",
        );
        assert_eq!(song.courses[0].notes.len(), 4);
        assert_eq!(
            song.unsupported_commands,
            vec![
                crate::model::UnsupportedTjaCommand {
                    command: "#BGAON".into(),
                    line_no: 4,
                },
                crate::model::UnsupportedTjaCommand {
                    command: "#CAMVMOVESTART".into(),
                    line_no: 5,
                },
            ]
        );
    }

    #[test]
    fn lyric_file_references_collect_headers() {
        let refs = lyric_file_references("LYRICS:a.lrc, b.lrc\nTITLE:x\nLYRICFILE:\"c.vtt\"");
        assert_eq!(refs, vec!["a.lrc", "b.lrc", "c.vtt"]);
    }
}

#[cfg(test)]
mod skin_metadata_tests {
    #[test]
    fn normal_skin_metadata_keeps_per_course_branch_and_level_icons() {
        let song=crate::parse_with("SCENEPRESET:Dashy,Clouds\nEXPLICIT:1\nBGMOVIE:movie.mp4\nBPM:120\nCOURSE:Oni\nLEVEL:10.7\n#START\n1000,\n#BRANCHSTART p,50,80\n#N\n1000,\n#E\n1100,\n#M\n1111,\n#BRANCHEND\n#END\nCOURSE:Easy\nLEVEL:3.2\n#START\n1000,\n#END",crate::ParseOptions::new("metadata.tja")).unwrap();
        assert_eq!(song.scene_presets,["Dashy","Clouds"]);
        assert!(song.metadata.explicit && song.metadata.movie);
        assert_eq!(song.metadata.branches,[false,false,false,true,false]);
        assert_eq!(song.metadata.level_icons,[Some(0),None,None,Some(2),None]);
    }
}
