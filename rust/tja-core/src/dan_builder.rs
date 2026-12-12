//! DANBUILDER (OpenTaiko `LuaDanBuildFunc.cs`): one Dan course assembled from songs' charts.
//!
//! The songs are joined on the medley clock that the parser uses for `#NEXTSONG` (parser.rs, the
//! boundary shift of 6,200 ms `msDanNextSongDelay` + 2,500 ms `MusicPreTimeMs`). A song's content starts
//! `CURTAIN_MS` after its gate, and the next gate is the song's own end. The scroll position (16th-note
//! units) carries across the same way as C#'s `bmscrollAccum` (cs:252-291, 598-620).

use std::collections::BTreeMap;

use crate::model::{
    CourseId, DanExam, DanSong, DanTickColor, GaugeIncreaseMode, GaugeType, JPosScroll, TjaCourse,
    TjaLyric, TjaNote, TjaRange, TjaScrollPoint, TjaSection, TjaSong, TjaTempo,
};

/// `CTja.msDanNextSongDelay` (CTja.cs:2516-2520).
pub const DAN_NEXT_SONG_DELAY_MS: f64 = 6_200.0;
/// The `MusicPreTimeMs` default (CConfigIni.cs:1055) added at every boundary.
pub const DAN_MUSIC_PRE_TIME_MS: f64 = 2_500.0;
/// The gate-to-content distance: one boundary's shift.
const CURTAIN_MS: f64 = DAN_NEXT_SONG_DELAY_MS + DAN_MUSIC_PRE_TIME_MS;
/// The level of a built Dan (`CSongListNode.nLevel` of the Dan difficulty, LuaDanBuildFunc.cs:771).
pub const DAN_LEVEL: i32 = 10;
/// The `songGenre` a built Dan's list node carries (LuaDanBuildFunc.cs:745).
pub const DAN_GENRE: &str = "Dan";

/// One `DANBUILDER:AddSong` after the chart file was read.
#[derive(Clone, Debug)]
pub struct DanBuilderSong {
    /// The chart file, parsed. Its course of `difficulty` supplies the song's notes.
    pub song: TjaSong,
    /// 0-based difficulty (0 Easy … 4 Edit); the course index of the chart.
    pub difficulty: i32,
    pub title: String,
    pub subtitle: String,
    pub genre: String,
    /// The BGM file (`DanSong.file_name`, absolute).
    pub file_name: String,
    pub level: i32,
    pub level_decimal: f64,
    pub score_init: i32,
    pub score_diff: i32,
    /// `SetPerSongExam` exams of this song (slots 1..=7).
    pub exams: Vec<DanExam>,
}

/// The dan's own settings: the plate, the tick and the global exams (`SetTitle` … `SetGlobalExam`).
#[derive(Clone, Debug)]
pub struct DanBuilderMeta {
    pub title: String,
    pub subtitle: String,
    pub tick: i32,
    pub tick_color: DanTickColor,
    pub global_exams: Vec<DanExam>,
}

/// `TjaCourse` for a song's chart course: the normal path of the course (common notes plus the normal
/// branch), since the Dan builder never plays branches (`bHasBranchDan = false`, cs:559).
fn part_course(part: &DanBuilderSong) -> Result<&TjaCourse, String> {
    part.song
        .courses
        .iter()
        .find(|course| course.course.index == part.difficulty)
        .ok_or_else(|| {
            format!(
                "the chart of {} has no course {}",
                part.file_name, part.difficulty
            )
        })
}

/// Common and normal-branch elements: branch -1 (common) or 0 (the normal path).
fn on_normal_path(branch: i32) -> bool {
    branch <= 0
}

fn normal_notes(course: &TjaCourse) -> Vec<TjaNote> {
    course
        .notes
        .iter()
        .chain(course.branch_notes[0].iter())
        .cloned()
        .collect()
}

/// The end of a song on its own clock: its last note, bar or the chart's `#END` cursor (`srcLastTimeDb`, cs:591-593).
fn source_end(course: &TjaCourse) -> f64 {
    let notes = normal_notes(course)
        .iter()
        .map(|note| note.end_time_ms.max(note.time_ms))
        .fold(0.0, f64::max);
    let bars = course
        .bars
        .iter()
        .filter(|bar| on_normal_path(bar.branch))
        .map(|bar| bar.time_ms)
        .fold(0.0, f64::max);
    course.chart_end_time_ms.max(notes).max(bars)
}

/// The scroll position (16th-note units) and the BPM at `time` on the normal path's clock: the last sample at or
/// before it, advanced at that sample's BPM. Without samples, the course's BPM runs from time 0.
fn clock_at(course: &TjaCourse, time: f64) -> (f64, f64) {
    let last = course
        .scroll_points
        .iter()
        .filter(|point| on_normal_path(point.branch) && point.time_ms <= time)
        .fold(None::<&TjaScrollPoint>, |best, point| match best {
            Some(best) if best.time_ms > point.time_ms => Some(best),
            _ => Some(point),
        });
    match last {
        Some(point) => (
            point.scroll_position + (time - point.time_ms) * point.bpm / 15000.0,
            point.bpm,
        ),
        None => (time * course.bpm / 15000.0, course.bpm),
    }
}

/// The part's exams with `individual` set (the parser sets it after the first `#NEXTSONG`).
fn song_exams(exams: &[DanExam]) -> Vec<DanExam> {
    exams
        .iter()
        .map(|exam| DanExam {
            individual: true,
            ..*exam
        })
        .collect()
}

/// Joins the parts into one Dan song, as `LuaDanBuildFunc.BuildDanCtja` does: the parts in order, each one's clock
/// moved to its place on the medley, the boundary entries of the parser's `#NEXTSONG`, the gimmicks closed at each
/// gate, and one `DanSong` per part. The global exams go on the first `DanSong` (not individual), the per-song exams
/// on their own (individual), as the parser stores them.
pub fn build_dan(parts: &[DanBuilderSong], meta: &DanBuilderMeta) -> Result<TjaSong, String> {
    if parts.is_empty() {
        return Err("the dan has no song".into());
    }
    let courses: Vec<&TjaCourse> = parts.iter().map(part_course).collect::<Result<_, _>>()?;
    let first_bpm = courses[0].bpm;
    let last = parts.len() - 1;

    let mut notes = Vec::new();
    let mut bars = Vec::new();
    let mut tempo = Vec::new();
    let mut scroll = Vec::new();
    let mut gogo_ranges = Vec::new();
    let mut jp_ranges = Vec::new();
    let mut hb_ranges = Vec::new();
    let mut section_times = Vec::new();
    let mut section_events = Vec::new();
    let mut lyrics = Vec::new();
    let mut level_hold_times = Vec::new();
    let mut jpos_scrolls = Vec::new();
    let mut dan_songs = Vec::new();
    let mut common_measures = 0u32;
    let mut chart_end = 0.0;

    // nextsongTime (the gate of the current song) and accum (its content start, cs:181-182)
    let mut gate = 0.0_f64;
    let mut content = gate + CURTAIN_MS;
    // bmscrollAccum: the scroll position at the content start (cs:272-273)
    let mut scroll_base = content * first_bpm / 15000.0;

    for (index, (part, course)) in parts.iter().zip(&courses).enumerate() {
        if index > 0 {
            // the boundary's BPM entry and its clock sample at gate+1, with this song's initial BPM (cs:276-290)
            tempo.push(TjaTempo {
                time_ms: gate + 1.0,
                bpm: course.bpm,
                branch: -1,
                segment_index: -1,
            });
            scroll.push(TjaScrollPoint {
                time_ms: gate + 1.0,
                scroll_position: scroll_base,
                bpm: course.bpm,
                branch: -1,
            });
            scroll_base += (content - (gate + 1.0)) * course.bpm / 15000.0;
        }
        let end = source_end(course);
        let (scroll_at_end, bpm_at_end) = clock_at(course, end);
        let next_gate = content + end;
        // the gimmicks reset at the next gate (cs:627-680); the last song has no next gate
        let reset_at = next_gate + 1.0;
        let offset = content;
        let base = scroll_base;

        for mut note in normal_notes(course) {
            let before = note.time_ms;
            note.time_ms += offset;
            // a plain note's end is 0 (or its time) in the parser's convention; keep that shape
            if note.end_time_ms > 0.0 || note.end_time_ms == before {
                note.end_time_ms += offset;
            }
            if let Some(roll_end) = note.roll_end.as_mut() {
                roll_end.time_ms += offset;
                roll_end.scroll_position += base;
            }
            note.scroll_position += base;
            // notes of this song stay hidden until its gate (cs:513-525): the show offset reaches back to the gate
            note.sudden_show_ms = note.sudden_show_ms.min(note.time_ms - gate);
            note.branch = -1;
            notes.push(note);
        }
        for mut bar in course
            .bars
            .iter()
            .filter(|bar| on_normal_path(bar.branch))
            .cloned()
        {
            bar.time_ms += offset;
            bar.scroll_position += base;
            bar.branch = -1;
            bar.segment_index = -1;
            bars.push(bar);
        }
        for mut change in course
            .tempo_changes
            .iter()
            .filter(|change| on_normal_path(change.branch))
            .cloned()
        {
            change.time_ms += offset;
            change.branch = -1;
            change.segment_index = -1;
            tempo.push(change);
        }
        for mut point in course
            .scroll_points
            .iter()
            .filter(|point| on_normal_path(point.branch))
            .copied()
        {
            point.time_ms += offset;
            point.scroll_position += base;
            point.branch = -1;
            scroll.push(point);
        }
        let close = |range: &TjaRange| {
            let start = range.start + offset;
            let mut stop = if range.end < 0.0 {
                -1.0
            } else {
                range.end + offset
            };
            if index < last && (stop < 0.0 || stop > reset_at) {
                stop = reset_at;
            }
            TjaRange {
                start,
                end: stop,
                branch: -1,
                segment_index: -1,
            }
        };
        gogo_ranges.extend(
            course
                .gogo_ranges
                .iter()
                .filter(|r| on_normal_path(r.branch))
                .map(close),
        );
        jp_ranges.extend(
            course
                .jp_ranges
                .iter()
                .filter(|r| on_normal_path(r.branch))
                .map(close),
        );
        hb_ranges.extend(
            course
                .hb_ranges
                .iter()
                .filter(|r| on_normal_path(r.branch))
                .map(close),
        );
        section_times.extend(course.section_times.iter().map(|time| time + offset));
        section_events.extend(
            course
                .section_events
                .iter()
                .filter(|s| on_normal_path(s.branch))
                .map(|s| TjaSection {
                    time_ms: s.time_ms + offset,
                    branch: -1,
                    segment_index: -1,
                }),
        );
        lyrics.extend(
            course
                .lyrics
                .iter()
                .filter(|l| on_normal_path(l.branch))
                .map(|l| TjaLyric {
                    time_ms: l.time_ms + offset,
                    text: l.text.clone(),
                    branch: -1,
                    segment_index: -1,
                }),
        );
        level_hold_times.extend(course.level_hold_times.iter().map(|time| time + offset));
        jpos_scrolls.extend(
            course
                .jpos_scrolls
                .iter()
                .filter(|j| on_normal_path(j.branch))
                .map(|j| JPosScroll {
                    time_ms: j.time_ms + offset,
                    branch: -1,
                    segment_index: -1,
                    ..j.clone()
                }),
        );

        // the parts' measures on the common path, the normal path of each branch section (cs:2955-2972)
        common_measures += course.common_measures
            + course
                .branch_section_measures
                .iter()
                .map(|paths| paths[0])
                .sum::<u32>();
        let mut exams = Vec::new();
        if index == 0 {
            exams.extend(meta.global_exams.iter().map(|exam| DanExam {
                individual: false,
                ..*exam
            }));
        }
        exams.extend(song_exams(&part.exams));
        dan_songs.push(DanSong {
            title: part.title.clone(),
            subtitle: part.subtitle.clone(),
            genre: part.genre.clone(),
            file_name: part.file_name.clone(),
            score_init: part.score_init,
            score_diff: part.score_diff,
            level: part.level,
            level_decimal: Some(part.level_decimal),
            difficulty: part.difficulty,
            title_show: false,
            exams,
            tick: meta.tick,
            tick_color: meta.tick_color,
            start_time_ms: content,
            end_time_ms: if index < last {
                next_gate
            } else {
                content + end
            },
        });
        chart_end = content + end;

        if index < last {
            gate = next_gate;
            // th16 at gate+1: the song's end on the scroll clock plus one millisecond at its last BPM (cs:612-620)
            scroll_base = base + scroll_at_end + bpm_at_end / 15000.0;
            content = gate + CURTAIN_MS;
        }
    }

    notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    for (id, note) in notes.iter_mut().enumerate() {
        note.id = id as u32;
    }
    bars.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    scroll.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

    let mut course = TjaCourse {
        course: CourseId::parse("Dan"),
        custom_commands: BTreeMap::new(),
        level: DAN_LEVEL,
        level_decimal: None,
        notes,
        branch_segments: Vec::new(),
        branch_notes: [Vec::new(), Vec::new(), Vec::new()],
        bars,
        common_measures,
        branch_section_measures: Vec::new(),
        branch_points: Vec::new(),
        score_init: parts[0].score_init,
        score_diff: parts[0].score_diff,
        score_mode: courses[0].score_mode,
        has_branch: false,
        segment_end_times: Vec::new(),
        gogo_ranges,
        jp_ranges,
        hb_ranges,
        section_times,
        section_events,
        lyrics,
        level_hold_times,
        jpos_scrolls,
        scroll_points: scroll,
        tempo_changes: tempo,
        bpm: first_bpm,
        // CTja's defaults for the built chart: the course sets no gauge of its own (cs:690-699)
        gauge_type: GaugeType::Normal,
        boom_rule: courses[0].boom_rule,
        boom_rule_value: courses[0].boom_rule_value,
        chart_end_time_ms: chart_end,
        gauge_increase_mode: GaugeIncreaseMode::Normal,
        dan_songs,
        tower_lives: None,
        tower_type: None,
        dan_tick: meta.tick,
        dan_tick_color: meta.tick_color,
        ..TjaCourse::default()
    };
    course.init_derived();

    Ok(TjaSong {
        title: meta.title.clone(),
        subtitle: meta.subtitle.clone(),
        bpm: first_bpm,
        genre: Some(DAN_GENRE.to_string()),
        courses: vec![course],
        source_path: "dynamic_dan.tja".to_string(),
        song_volume: DEFAULT_SONG_VOL,
        se_volume: 100,
        ..TjaSong::default()
    })
}

/// The chart path of a built dan: no file exists for it (`CTja.DanBuilderSentinelPath`, CTja.cs:403). A play that
/// starts from this path takes the built song from [`take_published`].
pub const SENTINEL_PATH: &str = "::dan_builder::";

/// `CSound.DefaultSongVol` (FDK/src/03.Sound/CSound.cs:19): the BGM volume of each built part (LuaDanBuildFunc.cs:429)
/// and of a course without SONGVOL (CTja.cs:652). The built dan has no SE attenuation of its own: its SE volume is the
/// player's setting alone, so the Pocket default of 100 is the no-op value.
pub const DEFAULT_SONG_VOL: i32 = 100;

/// Whether a finished play of `chart_path` enters the saves. A built dan has no unique ID, so `DBSaves.RegisterPlay`
/// returns false for it (DBSaves.cs:458-459): no best play, no dan record, no recently-played entry (CStageResult.cs:997-1002).
pub fn records_plays(chart_path: &str) -> bool {
    chart_path != SENTINEL_PATH
}

/// The built dan handed to the play that starts next (`OpenTaiko.DanBuilderPrebuiltTja`, cs:121).
static PUBLISHED: std::sync::Mutex<Option<TjaSong>> = std::sync::Mutex::new(None);

/// Hands a built dan to the play that starts next.
pub fn publish(song: TjaSong) {
    *PUBLISHED.lock().unwrap_or_else(|error| error.into_inner()) = Some(song);
}

/// Takes the dan handed over by [`publish`], if there is one. The play takes it once (stage loading, CStageSongLoading.cs:321-324).
pub fn take_published() -> Option<TjaSong> {
    PUBLISHED
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse_with, ParseOptions};

    #[test]
    fn a_built_dan_plays_at_the_default_song_volume_and_no_se_attenuation() {
        // CSound.cs:19 (DefaultSongVol = 100); the SE volume is the player's own setting, so 100 attenuates nothing
        let built = build_dan(
            &[part_for_publish()],
            &DanBuilderMeta {
                title: "Volume".into(),
                subtitle: String::new(),
                tick: 2,
                tick_color: DanTickColor::WHITE,
                global_exams: Vec::new(),
            },
        )
        .expect("builds");
        assert_eq!(built.song_volume, DEFAULT_SONG_VOL);
        assert_eq!(DEFAULT_SONG_VOL, 100);
        assert_eq!(built.se_volume, 100);
    }

    #[test]
    fn a_built_dan_is_not_recorded() {
        // DBSaves.cs:458-459: a DanBuilder chart has no unique ID, so its play is not registered
        assert!(!records_plays(SENTINEL_PATH));
        assert!(records_plays("/storage/emulated/0/songs/alpha.tja"));
    }

    #[test]
    fn a_published_dan_is_taken_once() {
        // one test owns the slot: the others here build songs and never publish
        let built = build_dan(
            &[part_for_publish()],
            &DanBuilderMeta {
                title: "Published".into(),
                subtitle: String::new(),
                tick: 2,
                tick_color: DanTickColor::WHITE,
                global_exams: Vec::new(),
            },
        )
        .expect("builds");
        publish(built.clone());
        assert_eq!(
            take_published().map(|song| song.title),
            Some("Published".to_string())
        );
        assert!(take_published().is_none(), "the hand-over is taken once");
    }

    fn part_for_publish() -> DanBuilderSong {
        let text = "TITLE:P\nBPM:120\nCOURSE:Oni\nLEVEL:5\n#START\n1111,\n#END\n";
        DanBuilderSong {
            song: parse_with(text, ParseOptions::new("publish_test.tja")).expect("parses"),
            difficulty: 3,
            title: "Part".into(),
            subtitle: String::new(),
            genre: "Pop".into(),
            file_name: String::new(),
            level: 5,
            level_decimal: 5.0,
            score_init: -1,
            score_diff: -1,
            exams: Vec::new(),
        }
    }

    fn song(text: &str) -> TjaSong {
        parse_with(text, ParseOptions::new("dan_builder_test.tja")).expect("test chart parses")
    }

    fn part(text: &str, difficulty: i32) -> DanBuilderSong {
        DanBuilderSong {
            song: song(text),
            difficulty,
            title: "Part".into(),
            subtitle: String::new(),
            genre: "Pop".into(),
            file_name: "bgm.ogg".into(),
            level: 5,
            level_decimal: 5.0,
            score_init: -1,
            score_diff: -1,
            exams: Vec::new(),
        }
    }

    fn meta() -> DanBuilderMeta {
        DanBuilderMeta {
            title: "Dan".into(),
            subtitle: String::new(),
            tick: 2,
            tick_color: DanTickColor::WHITE,
            global_exams: Vec::new(),
        }
    }

    const ONE_MEASURE: &str = "TITLE:A\nBPM:120\nCOURSE:Oni\nLEVEL:5\n#START\n1111,\n#END\n";

    #[test]
    fn the_medley_clock_matches_the_parser_for_two_songs() {
        // the parser's own #NEXTSONG timing: an opening #NEXTSONG names the first song (the curtain at start, cs:2516),
        // and the second song follows at the boundary
        let medley = "TITLE:Medley\nBPM:120\nCOURSE:Dan\nLEVEL:5\n#START\n#NEXTSONG A,,Pop,a.ogg,-1,-1,5,3,0\n1111,\n#NEXTSONG B,,Pop,b.ogg,-1,-1,5,3,0\n1111,\n#END\n";
        let parsed = song(medley);
        let parsed_course = &parsed.courses[0];

        let built =
            build_dan(&[part(ONE_MEASURE, 3), part(ONE_MEASURE, 3)], &meta()).expect("builds");
        let course = &built.courses[0];

        assert_eq!(course.dan_songs.len(), 2);
        assert_eq!(
            course.dan_songs[0].start_time_ms,
            parsed_course.dan_songs[0].start_time_ms
        );
        assert_eq!(
            course.dan_songs[1].start_time_ms,
            parsed_course.dan_songs[1].start_time_ms
        );
        assert_eq!(
            course.dan_songs[0].end_time_ms,
            parsed_course.dan_songs[0].end_time_ms
        );
        let built_times: Vec<f64> = course.notes.iter().map(|note| note.time_ms).collect();
        let parsed_times: Vec<f64> = parsed_course
            .notes
            .iter()
            .map(|note| note.time_ms)
            .collect();
        assert_eq!(built_times, parsed_times);
    }

    #[test]
    fn global_exams_sit_on_the_first_song_and_song_exams_on_their_own() {
        let global = DanExam {
            slot: 1,
            individual: false,
            kind: crate::model::DanExamType::Gauge,
            red_value: 90,
            gold_value: 95,
            less: false,
        };
        let mut second = part(ONE_MEASURE, 3);
        second.exams.push(DanExam {
            slot: 3,
            individual: false,
            kind: crate::model::DanExamType::JudgeBad,
            red_value: 50,
            gold_value: 20,
            less: true,
        });
        let mut meta = meta();
        meta.global_exams.push(global.clone());
        let built = build_dan(&[part(ONE_MEASURE, 3), second], &meta).expect("builds");
        let songs = &built.courses[0].dan_songs;
        assert_eq!(
            songs[0].exams,
            vec![DanExam {
                individual: false,
                ..global
            }]
        );
        assert_eq!(songs[1].exams.len(), 1);
        assert!(
            songs[1].exams[0].individual,
            "a per-song exam is individual"
        );
        assert_eq!(songs[1].exams[0].slot, 3);
    }

    #[test]
    fn the_scroll_clock_carries_across_the_gate() {
        let built =
            build_dan(&[part(ONE_MEASURE, 3), part(ONE_MEASURE, 3)], &meta()).expect("builds");
        let course = &built.courses[0];
        let first_song_last = course
            .notes
            .iter()
            .filter(|n| n.time_ms < course.dan_songs[1].start_time_ms)
            .map(|n| n.scroll_position)
            .fold(f64::MIN, f64::max);
        let second_song_first = course
            .notes
            .iter()
            .filter(|n| n.time_ms >= course.dan_songs[1].start_time_ms)
            .map(|n| n.scroll_position)
            .fold(f64::MAX, f64::min);
        assert!(
            second_song_first > first_song_last,
            "the second song continues the scroll position"
        );
        // the boundary's clock sample sits at the gate plus one millisecond (cs:278-283)
        assert!(course
            .scroll_points
            .iter()
            .any(|p| (p.time_ms - (course.dan_songs[0].end_time_ms + 1.0)).abs() < 1e-9));
    }

    #[test]
    fn no_gimmick_runs_past_the_next_gate() {
        // a go-go time that the song leaves on (the parser ends it at its #END) must not reach the next song
        let gogo = "TITLE:G\nBPM:120\nCOURSE:Oni\nLEVEL:5\n#START\n#GOGOSTART\n1111,\n#END\n";
        let built = build_dan(&[part(gogo, 3), part(ONE_MEASURE, 3)], &meta()).expect("builds");
        let course = &built.courses[0];
        let gate = course.dan_songs[0].end_time_ms;
        assert!(
            !course.gogo_ranges.is_empty(),
            "the source's go-go time is carried over"
        );
        assert!(
            course
                .gogo_ranges
                .iter()
                .all(|range| range.end >= 0.0 && range.end <= gate + 1.0),
            "it ends by gate+1 (cs:3233)"
        );
    }

    #[test]
    fn a_dan_without_songs_is_an_error() {
        assert!(build_dan(&[], &meta()).is_err());
    }

    #[test]
    fn a_song_without_its_difficulty_is_an_error() {
        // the chart has only Oni (index 3); asking for Easy (0) names no course
        assert!(build_dan(&[part(ONE_MEASURE, 0)], &meta()).is_err());
    }
}
