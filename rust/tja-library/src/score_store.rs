//! Persistent play records feeding the OpenTaiko song-select HUD: per-chart
//! best score/rank/clear statuses plus the medal wallet. OpenTaiko keeps this
//! in Saves.db3; TJA Pocket uses a small line format so no new dependency is
//! pulled into the runtime.

use std::collections::HashMap;
use std::path::Path;

/// Rank thresholds from OpenTaiko `CActImplScoreRank`
/// (`{500k, 600k, 700k, 800k, 900k, 950k, gen4 ceiling}`); the stored rank is
/// the highest threshold index reached, or -1 below the first.
pub const RANK_THRESHOLDS: [i64; 7] = [
    500_000, 600_000, 700_000, 800_000, 900_000, 950_000, 1_000_000,
];

/// OpenTaiko clear statuses (`EClearStatus`): -1 none, 0 assisted, 1 clear,
/// 2 full combo, 3 all perfect.
pub const CLEAR_NONE: i32 = -1;
pub const CLEAR_ASSISTED: i32 = 0;
pub const CLEAR_CLEARED: i32 = 1;
pub const CLEAR_FULL_COMBO: i32 = 2;
pub const CLEAR_PERFECT: i32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CourseBest {
    pub score: i64,
    pub rank: i32,
    pub clear: i32,
    pub play_count: i32,
}

#[derive(Debug, Default)]
pub struct ScoreStore {
    pub medals: i64,
    /// Keyed by the chart path the library scanned.
    pub songs: HashMap<String, [Option<CourseBest>; 5]>,
}

pub fn score_rank(score: i64) -> i32 {
    let mut rank = -1;
    for (index, threshold) in RANK_THRESHOLDS.iter().enumerate() {
        if score >= *threshold {
            rank = index as i32;
        }
    }
    rank
}

pub fn clear_status(cleared: bool, good: i64, bad: i64) -> i32 {
    if !cleared {
        return CLEAR_ASSISTED;
    }
    if bad > 0 {
        CLEAR_CLEARED
    } else if good > 0 {
        CLEAR_FULL_COMBO
    } else {
        CLEAR_PERFECT
    }
}

/// OpenTaiko `CStage結果` medal formula for the regular (Ensou) course with
/// no mods: coins multipliers and character effects are all 1 for TJA Pocket.
#[allow(clippy::too_many_arguments)]
pub fn earned_medals(
    course: i32,
    level: i32,
    score: i64,
    perfect: i64,
    good: i64,
    bad: i64,
    cleared: bool,
    auto_play: bool,
) -> i64 {
    if auto_play {
        return 0;
    }
    if !(0..=4).contains(&course) {
        return 0;
    }
    let diff = course as f64;
    let stars = level.clamp(0, 13) as f64;
    let diff_modifier = (2.0 + diff * 0.25).clamp(2.0, 3.0);
    let star_rate = stars.min(10.0) / 2.0;
    let red_star_rate = (stars - 10.0).max(0.0) * 4.0;

    let clear_modifier = if !cleared {
        -1.0
    } else if bad > 0 {
        0.0
    } else if good > 0 {
        2.0 * diff_modifier
    } else {
        3.0 * diff_modifier
    };

    // srModifiers = {0,0,0,0,1,1,2,3} indexed by the rank threshold tier.
    let sr_modifiers = [0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 3.0];
    let tier = (score_rank(score) + 1).clamp(0, 7) as usize;
    let score_rank_modifier = sr_modifiers[tier] * diff_modifier;

    if clear_modifier < 0.0 {
        return 5;
    }
    let total_hits = (perfect + good + bad).max(0) as f64;
    let accuracy = if total_hits <= 0.0 {
        0.0
    } else {
        ((50.0 * good as f64 + 100.0 * perfect as f64) / (100.0 * total_hits)).powi(3)
    };
    let medals = 5.0
        + ((diff_modifier * (star_rate + red_star_rate)) * accuracy).trunc()
        + clear_modifier
        + score_rank_modifier;
    ((medals as i64).max(5)) as i64
}

/// Aggregate HUD counters: per rank bucket, per crown bucket and the wallet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HudCounts {
    /// Index 0 = below the first rank threshold, 1..=7 = rank tier + 1.
    pub score_rank_counts: [i32; 7],
    /// Index 0 = assisted, 1 = clear, 2 = full combo, 3 = all perfect.
    pub crown_counts: [i32; 4],
    pub medals: i64,
}

impl ScoreStore {
    pub fn load(path: &Path) -> ScoreStore {
        let mut store = ScoreStore::default();
        let Ok(text) = std::fs::read_to_string(path) else {
            return store;
        };
        let mut current: Option<String> = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("medals=") {
                store.medals = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("song\t") {
                current = Some(rest.trim().to_string());
                store.songs.entry(rest.trim().to_string()).or_default();
            } else if let Some(rest) = line.strip_prefix("course\t") {
                if let Some(key) = &current {
                    let parts: Vec<&str> = rest.split('\t').collect();
                    if parts.len() >= 4 {
                        let course: usize = parts[0].parse().unwrap_or(0);
                        if course < 5 {
                            let songs = store.songs.get_mut(key);
                            if let Some(slots) = songs {
                                slots[course] = Some(CourseBest {
                                    score: parts[1].parse().unwrap_or(0),
                                    rank: parts[2].parse().unwrap_or(-1),
                                    clear: parts[3].parse().unwrap_or(-1),
                                    play_count: parts
                                        .get(4)
                                        .and_then(|v| v.parse().ok())
                                        .unwrap_or(1),
                                });
                            }
                        }
                    }
                }
            }
        }
        store
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut text = String::new();
        text.push_str(&format!("medals={}\n", self.medals));
        let mut keys: Vec<&String> = self.songs.keys().collect();
        keys.sort();
        for key in keys {
            text.push_str(&format!("song\t{key}\n"));
            if let Some(slots) = self.songs.get(key) {
                for (course, best) in slots.iter().enumerate() {
                    if let Some(best) = best {
                        text.push_str(&format!(
                            "course\t{}\t{}\t{}\t{}\t{}\n",
                            course, best.score, best.rank, best.clear, best.play_count
                        ));
                    }
                }
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)
    }

    /// Record one finished play; returns the medals earned this run.
    #[allow(clippy::too_many_arguments)]
    pub fn record_result(
        &mut self,
        chart_key: &str,
        course: usize,
        level: i32,
        score: i64,
        perfect: i64,
        good: i64,
        bad: i64,
        cleared: bool,
        auto_play: bool,
    ) -> i64 {
        let rank = score_rank(score);
        let clear = clear_status(cleared, good, bad);
        let medals = earned_medals(
            course as i32,
            level,
            score,
            perfect,
            good,
            bad,
            cleared,
            auto_play,
        );
        self.medals += medals;
        let slots = self.songs.entry(chart_key.to_string()).or_default();
        let slot = &mut slots[course.min(4)];
        match slot {
            Some(best) => {
                best.score = best.score.max(score);
                best.rank = best.rank.max(rank);
                best.clear = best.clear.max(clear);
                best.play_count += 1;
            }
            None => {
                *slot = Some(CourseBest {
                    score,
                    rank,
                    clear,
                    play_count: 1,
                });
            }
        }
        medals
    }

    pub fn hud_counts(&self) -> HudCounts {
        let mut counts = HudCounts {
            medals: self.medals,
            ..HudCounts::default()
        };
        for slots in self.songs.values() {
            for best in slots.iter().flatten() {
                let rank_bucket = (best.rank + 1).clamp(0, 7) as usize;
                if rank_bucket < 7 {
                    counts.score_rank_counts[rank_bucket] += 1;
                }
                let clear_bucket = (best.clear).clamp(CLEAR_ASSISTED, CLEAR_PERFECT) as usize;
                counts.crown_counts[clear_bucket] += 1;
            }
        }
        counts
    }

    pub fn high_score(&self, chart_key: &str) -> Option<(usize, i64)> {
        let slots = self.songs.get(chart_key)?;
        // OpenTaiko anchors the select high score on the course closest to
        // Normal that has a record.
        let mut best: Option<(usize, i64)> = None;
        for (course, slot) in slots.iter().enumerate() {
            if let Some(record) = slot {
                best = match best {
                    None => Some((course, record.score)),
                    Some((existing_course, _)) => {
                        let anchor = 1usize; // Normal
                        if course.abs_diff(anchor) < existing_course.abs_diff(anchor) {
                            Some((course, record.score))
                        } else {
                            best
                        }
                    }
                };
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rank_thresholds_follow_the_opentaiko_tiers() {
        assert_eq!(score_rank(0), -1);
        assert_eq!(score_rank(499_999), -1);
        assert_eq!(score_rank(500_000), 0);
        assert_eq!(score_rank(950_000), 5);
        assert_eq!(score_rank(1_000_000), 6);
        assert_eq!(score_rank(1_202_820), 6);
    }

    #[test]
    fn clear_status_matches_the_full_combo_ladder() {
        assert_eq!(clear_status(false, 0, 10), CLEAR_ASSISTED);
        assert_eq!(clear_status(true, 3, 1), CLEAR_CLEARED);
        assert_eq!(clear_status(true, 3, 0), CLEAR_FULL_COMBO);
        assert_eq!(clear_status(true, 0, 0), CLEAR_PERFECT);
    }

    #[test]
    fn medal_formula_matches_the_result_stage_constants() {
        // Autoplay earns nothing, failed plays floor at 5.
        assert_eq!(earned_medals(3, 10, 900_000, 100, 0, 5, false, true), 0);
        assert_eq!(earned_medals(3, 10, 400_000, 100, 0, 5, false, false), 5);
        // Oni Lv10 all-perfect 1M: diffModifier=2.75 so
        // (int)(5 + (int)(2.75*5*1.0) + 3*2.75 + 3*2.75) = (int)34.5 = 34.
        assert_eq!(earned_medals(3, 10, 1_000_000, 100, 0, 0, true, false), 34);
        // Cleared with misses at 500k-600k: acc=(100*40/(100*50))^3=0.512,
        // 5 + (int)(2.75*5*0.512) + 0 + 0 = 12.
        assert_eq!(earned_medals(3, 10, 550_000, 40, 0, 10, true, false), 12);
    }

    #[test]
    fn store_round_trips_and_aggregates_hud_counts() {
        let path = std::env::temp_dir().join(format!("tja-score-store-{}.txt", std::process::id()));
        let mut store = ScoreStore::default();
        assert_eq!(
            store.record_result("/songs/mada.tja", 3, 10, 1_202_820, 999, 0, 0, true, false),
            34
        );
        store.record_result(
            "/songs/hypernova.tja",
            1,
            6,
            400_000,
            10,
            0,
            50,
            false,
            false,
        );
        store.record_result("/songs/visual.tja", 2, 5, 700_000, 60, 30, 0, true, false);
        store.save(&path).expect("save");
        let loaded = ScoreStore::load(&path);
        assert_eq!(loaded.medals, store.medals);
        let counts = loaded.hud_counts();
        // Hard (diff 2, Lv5) full combo at 700k: sr tier 3 -> modifier 0, so
        // (int)(5 + (int)(2.5*2.5*acc) + 2*2.5 + 0) = 13 with acc=0.8333^3.
        let visual_medals = 13_i64;
        assert_eq!(counts.medals, 34 + 5 + visual_medals);
        // rank buckets: mada rank 6 -> bucket 7 clips out of the 7-slot row,
        // hypernova below 500k -> bucket 0, visual 700k -> rank 2 -> bucket 3.
        let mut expected_ranks = [0i32; 7];
        expected_ranks[0] += 1;
        expected_ranks[3] += 1;
        assert_eq!(counts.score_rank_counts, expected_ranks);
        // crowns: hypernova assisted, visual full combo, mada all perfect.
        let expected_crowns = [1, 0, 1, 1];
        assert_eq!(counts.crown_counts, expected_crowns);
        assert_eq!(loaded.high_score("/songs/mada.tja"), Some((3, 1_202_820)));
        assert_eq!(loaded.high_score("/songs/missing.tja"), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn best_records_keep_the_higher_score_rank_and_clear() {
        let mut store = ScoreStore::default();
        store.record_result("/songs/a.tja", 3, 10, 600_000, 50, 5, 5, true, false);
        store.record_result("/songs/a.tja", 3, 10, 400_000, 10, 0, 90, false, false);
        store.record_result("/songs/a.tja", 3, 10, 950_000, 90, 10, 0, true, false);
        let best = &store.songs["/songs/a.tja"][3].unwrap();
        assert_eq!(best.score, 950_000);
        assert_eq!(best.rank, 5);
        assert_eq!(best.clear, CLEAR_FULL_COMBO);
        assert_eq!(best.play_count, 3);
    }
}
