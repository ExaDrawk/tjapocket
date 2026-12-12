use super::*;

pub(crate) fn dan_best_store() -> &'static std::sync::Mutex<DanBestStore> {
    DAN_BEST_STORE.get_or_init(|| std::sync::Mutex::new(DanBestStore::default()))
}

pub(crate) fn dan_best_path_cell() -> &'static std::sync::Mutex<Option<std::path::PathBuf>> {
    DAN_BEST_PATH.get_or_init(|| std::sync::Mutex::new(None))
}

pub(crate) fn current_chart_cell() -> &'static std::sync::RwLock<String> {
    DAN_CURRENT_CHART.get_or_init(|| std::sync::RwLock::new(String::new()))
}

/// The chart key of the dan result being shown (set by the app before play).
pub fn set_current_dan_chart(chart_key: &str) {
    *current_chart_cell()
        .write()
        .unwrap_or_else(|error| error.into_inner()) = chart_key.to_owned();
}

pub fn current_dan_chart() -> String {
    current_chart_cell()
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .clone()
}

/// `IsScoreValid[0]`: the play is registered (non-auto, stock mods, saved path).
pub fn set_dan_play_saved(saved: bool) {
    DAN_PLAY_SAVED.store(saved, std::sync::atomic::Ordering::Relaxed);
}

pub fn dan_play_saved() -> bool {
    DAN_PLAY_SAVED.load(std::sync::atomic::Ordering::Relaxed)
}

/// `CStageResult`'s dan grade gate: `!assistedClear && !auto` (a replay keeps
/// none and a unique chart id is assumed), independent of `IsScoreValid`.
pub fn set_dan_play_graded(graded: bool) {
    DAN_PLAY_GRADED.store(graded, std::sync::atomic::Ordering::Relaxed);
}

pub fn dan_play_graded() -> bool {
    DAN_PLAY_GRADED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn escape_field(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
}

pub(crate) fn unescape_field(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('\\') => out.push('\\'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

pub(crate) fn write_store(store: &DanBestStore) {
    let path = dan_best_path_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .clone();
    let Some(path) = path else { return };
    let mut text = String::from("# TJA Pocket dan records\n");
    let mut charts: Vec<_> = store.bests.iter().collect();
    charts.sort_by(|a, b| a.0.cmp(b.0));
    for (key, best) in charts {
        text.push_str(&format!(
            "best\t{}\t{}\t{}\t{}\t{}\n",
            escape_field(key),
            best.score,
            best.saved as u8,
            best.exams.len(),
            best.exams
                .iter()
                .map(|exam| format!(
                    "{}:{}:{}:{}",
                    exam.slot,
                    exam.individual as u8,
                    exam.less as u8,
                    exam.amounts
                        .iter()
                        .map(i32::to_string)
                        .collect::<Vec<_>>()
                        .join(",")
                ))
                .collect::<Vec<_>>()
                .join(";")
        ));
    }
    let mut grades: Vec<_> = store.grades.iter().collect();
    grades.sort_by(|a, b| a.0.cmp(b.0));
    for (title, grade) in grades {
        text.push_str(&format!(
            "grade\t{}\t{}\t{}\n",
            escape_field(title),
            grade.gold as u8,
            grade.tier
        ));
    }
    if let Some((title, grade)) = &store.nameplate {
        text.push_str(&format!(
            "nameplate\t{}\t{}\t{}\n",
            escape_field(title),
            grade.gold as u8,
            grade.tier
        ));
    }
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, text);
}

pub(crate) fn read_store(text: &str) -> DanBestStore {
    let mut store = DanBestStore::default();
    for line in text.lines() {
        let mut fields = line.split('\t');
        match fields.next() {
            Some("best") => {
                let Some(key) = fields.next().map(unescape_field) else {
                    continue;
                };
                let score = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                let saved = fields.next().map(|v| v == "1").unwrap_or(false);
                let exams = fields
                    .next()
                    .and_then(|count| count.parse::<usize>().ok())
                    .unwrap_or(0);
                let mut best = DanBest {
                    score,
                    saved,
                    exams: Vec::with_capacity(exams),
                };
                if let Some(list) = fields.next() {
                    for entry in list.split(';').filter(|entry| !entry.is_empty()) {
                        let mut parts = entry.split(':');
                        let slot = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                        let individual = parts.next().map(|v| v == "1").unwrap_or(false);
                        let less = parts.next().map(|v| v == "1").unwrap_or(false);
                        let amounts = parts
                            .next()
                            .map(|values| {
                                values
                                    .split(',')
                                    .filter_map(|value| value.parse::<i32>().ok())
                                    .collect()
                            })
                            .unwrap_or_default();
                        best.exams.push(DanExamBest {
                            slot,
                            individual,
                            less,
                            amounts,
                        });
                    }
                }
                store.bests.insert(key, best);
            }
            Some("grade") => {
                let Some(title) = fields.next().map(unescape_field) else {
                    continue;
                };
                let gold = fields.next().map(|v| v == "1").unwrap_or(false);
                let tier = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                store.grades.insert(title, DanGrade { gold, tier });
            }
            Some("nameplate") => {
                let Some(title) = fields.next().map(unescape_field) else {
                    continue;
                };
                let gold = fields.next().map(|v| v == "1").unwrap_or(false);
                let tier = fields.next().and_then(|v| v.parse().ok()).unwrap_or(0);
                store.nameplate = Some((title, DanGrade { gold, tier }));
            }
            _ => {}
        }
    }
    store
}

/// Load the dan records from `path` and import the legacy `dan-best` map
/// (`{"<chart path>": <DanResult 1..3>}`, TJA Pocket's pre-shared-preferences
/// store) for charts the file does not know yet.  Called once at app start.
pub fn initialize_dan_best(path: Option<&Path>, legacy_json: &str) {
    {
        let mut cell = dan_best_path_cell()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *cell = path.map(Path::to_path_buf);
    }
    let mut store = match path.and_then(|path| std::fs::read_to_string(path).ok()) {
        Some(text) => read_store(&text),
        None => DanBestStore::default(),
    };
    let legacy: serde_json::Value =
        serde_json::from_str(legacy_json).unwrap_or(serde_json::Value::Null);
    let mut changed = false;
    if let Some(entries) = legacy.as_object() {
        for (key, status) in entries {
            if store.bests.contains_key(key) {
                continue;
            }
            let status = status.as_i64().unwrap_or(0);
            // The legacy value is `info.DanResult` (1 Failure? no: 0 failure,
            // 1 red pass, 2 gold pass after the +1 mapping the app stored).
            let (gold, saved) = match status {
                3 => (true, true),
                2 => (false, true),
                _ => continue,
            };
            store.bests.insert(
                key.clone(),
                DanBest {
                    score: 0,
                    saved,
                    exams: Vec::new(),
                },
            );
            // The dan title is the chart's TITLE, which the app did not store;
            // keep the grade under the chart key so the result can seed one.
            changed = true;
            let _ = gold;
        }
    }
    *dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = store;
    if changed {
        let store = dan_best_store()
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        write_store(&store);
    }
    // The equipped dan follows the saved grade on the next start too.
    if let Some((title, grade)) = nameplate_dan() {
        crate::nameplate::set_player_dan_text(&title);
        crate::nameplate::set_player_dan_grade(grade.tier);
        crate::nameplate::set_player_dan_gold(grade.gold);
    }
}

/// Seed a dan grade from a pre-store save (TJA Pocket's old `dan-best`
/// status), so the first result after the update can still show "new/better".
pub fn seed_dan_grade(title: &str, gold: bool) {
    let title = dan_grade_title(title);
    if title.is_empty() {
        return;
    }
    let mut store = dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    store
        .grades
        .entry(title)
        .or_insert(DanGrade { gold, tier: 0 });
}

/// The saved dan best for a chart key (`GetDanBestPlay`).
pub fn dan_best(chart_key: &str) -> Option<DanBest> {
    dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .bests
        .get(chart_key)
        .cloned()
}

/// The saved grade (gold / FC / AP tier) for a dan title (`CDanTitle`).
pub fn dan_grade(title: &str) -> Option<DanGrade> {
    dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .grades
        .get(title)
        .copied()
}

/// The nameplate's equipped dan (`SaveFile.data.Dan/DanGold/DanType`).
pub fn nameplate_dan() -> Option<(String, DanGrade)> {
    dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .nameplate
        .clone()
}

/// `CStageResult`'s dan title: the chart title's first four text elements.
pub(crate) fn dan_grade_title(title: &str) -> String {
    title.chars().take(4).collect()
}

/// `tUpdateDanTitle`'s return: 0 none, 1 a new dan, 2 a better gold/clear.
pub fn grade_change(previous: Option<DanGrade>, value: u8) -> u8 {
    let Some(grade) = DanGrade::from_clear_value(value) else {
        return 0;
    };
    match previous {
        None => 1,
        Some(old) => {
            if (grade.gold && !old.gold) || grade.tier > old.tier {
                2
            } else {
                0
            }
        }
    }
}

/// Merge a dan play into the store (`DBSaves.RegisterPlay` for Dan): the score
/// wins when higher; each exam keeps max (More) / min (Less) per song; the dan
/// title is upgraded exactly like `tUpdateDanTitle` when the play earns a
/// grade; a change equips the new dan on the nameplate (`tSetNameplateDan`).
/// `saved` is `RegisterPlay`'s record gate, `graded` `CStageResult`'s grade
/// gate: a faster-than-1x play keeps no record but still earns the grade.
#[allow(clippy::too_many_arguments)]
pub fn record_dan_best(
    chart_key: &str,
    title: &str,
    result: &PlayResultTja,
    saved: bool,
    graded: bool,
) -> DanBestCommit {
    let mut store = dan_best_store()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let previous = store.bests.get(chart_key).cloned();
    let mut best = previous.clone().unwrap_or_default();
    if saved {
        if previous.as_ref().is_none_or(|old| result.score > old.score) {
            best.score = result.score;
        }
        best.saved = true;
        // Merge the per-slot amounts (the dan chart's `Dan_C` layout order).
        let grouped = grouped_exams(&result.dan_exam_results, result.dan_song_reached);
        for group in &grouped {
            let slot = group.exam.exam.slot.max(1) as u8;
            let individual = group.exam.exam.individual;
            let less = group.exam.exam.less;
            let incoming: Vec<i32> = group
                .songs
                .iter()
                .map(|value| (*value as i32).max(0))
                .collect();
            if let Some(exam) = best
                .exams
                .iter_mut()
                .find(|exam| exam.slot == slot && exam.individual == individual)
            {
                for (index, amount) in incoming.iter().enumerate() {
                    match exam.amounts.get_mut(index) {
                        Some(current) => {
                            *current = if less {
                                (*current).min(*amount)
                            } else {
                                (*current).max(*amount)
                            };
                        }
                        None => exam.amounts.push(*amount),
                    }
                }
            } else {
                best.exams.push(DanExamBest {
                    slot,
                    individual,
                    less,
                    amounts: incoming,
                });
            }
        }
    }
    // `RegisterPlay` writes only a saved play; a grade-only play must not
    // leave an empty best record behind.
    if saved || previous.is_some() {
        store.bests.insert(chart_key.to_owned(), best);
    }

    // The dan grade: pass && graded && a real title; the store keeps the best.
    // `dan_title` is the PC's first-four-characters form (also what the
    // nameplate equips).
    let dan_title = dan_grade_title(title);
    let value = match result.dan_overall_status {
        Some(status) => dan_clear_value(status, result.bad, result.good),
        None => 0,
    };
    let mut change = 0;
    let mut grade = store.grades.get(&dan_title).copied();
    if graded && value > 0 && !dan_title.is_empty() {
        let old = grade;
        change = grade_change(old, value);
        if change != 0 {
            let incoming = DanGrade::from_clear_value(value).unwrap_or_default();
            let merged = DanGrade {
                gold: incoming.gold || old.is_some_and(|old| old.gold),
                tier: incoming.tier.max(old.map_or(0, |old| old.tier)),
            };
            store.grades.insert(dan_title.clone(), merged);
            grade = Some(merged);
        }
    }
    let previous_nameplate_dan = store
        .nameplate
        .as_ref()
        .map(|(title, grade)| DanPreviousDan {
            title: title.clone(),
            gold: grade.gold,
            tier: grade.tier,
        });
    let mut nameplate_dan = None;
    if change != 0 {
        if let Some(grade) = grade {
            store.nameplate = Some((dan_title.clone(), grade));
            nameplate_dan = Some(dan_title.clone());
            crate::nameplate::set_player_dan_text(&dan_title);
            crate::nameplate::set_player_dan_grade(grade.tier);
            crate::nameplate::set_player_dan_gold(grade.gold);
        }
    }
    write_store(&store);
    let commit = DanBestCommit {
        previous,
        grade_change: change,
        grade,
        nameplate_dan,
        previous_nameplate_dan,
    };
    *last_commit_cell()
        .lock()
        .unwrap_or_else(|error| error.into_inner()) = Some((chart_key.to_owned(), commit.clone()));
    commit
}
