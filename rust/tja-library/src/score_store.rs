//! Persistent play records feeding the OpenTaiko song-select HUD: per-chart
//! best score/rank/clear statuses plus the medal wallet. OpenTaiko keeps this
//! in Saves.db3; TJA Pocket uses a small line format so no new dependency is
//! pulled into the runtime.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Rank thresholds from OpenTaiko `CActImplScoreRank`
/// (`{500k, 600k, 700k, 800k, 900k, 950k, gen4 ceiling}`); the stored rank is
/// the highest threshold index reached, or -1 below the first.
pub use tja_core::{score_rank, score_rank_with_ceiling, RANK_THRESHOLDS};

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
    pub last_played_ms: u64,
    /// None for old saves whose top rank was calculated at a fixed million.
    pub rank_ceiling: Option<i64>,
}

impl CourseBest {
    fn reconcile_rank(&mut self, ceiling: i64) {
        if self.rank_ceiling.is_none() && ceiling >= 1_000_000 {
            self.rank = score_rank_with_ceiling(self.score, ceiling);
            self.rank_ceiling = Some(ceiling);
        }
    }

    fn merge(mut self, mut other: Self) -> Self {
        if let Some(ceiling) = other.rank_ceiling {
            self.reconcile_rank(ceiling);
        }
        if let Some(ceiling) = self.rank_ceiling {
            other.reconcile_rank(ceiling);
        }
        let rank_ceiling = if other.rank > self.rank {
            other.rank_ceiling
        } else {
            self.rank_ceiling
        };
        Self {
            score: self.score.max(other.score),
            rank: self.rank.max(other.rank),
            clear: self.clear.max(other.clear),
            play_count: self.play_count.saturating_add(other.play_count),
            last_played_ms: self.last_played_ms.max(other.last_played_ms),
            rank_ceiling,
        }
    }
}

#[derive(Debug, Default)]
pub struct ScoreStore {
    pub medals: i64,
    /// `SaveFile.Data.TotalEarnedMedals`: every coin ever earned (spending does not lower it).
    pub total_earned: i64,
    /// `AIBattleModePlaycount` / `AIBattleModeWins` (SaveFile.Data).
    pub ai_playcount: i32,
    pub ai_wins: i32,
    /// The plays of each equipped character, keyed by its folder (`.character_playcount_<folder>`, CStageResult.cs:711-716).
    pub character_playcounts: BTreeMap<String, u64>,
    /// Keyed by the chart path the library scanned.
    pub songs: HashMap<String, [Option<CourseBest>; 5]>,
    pub favorites: HashSet<String>,
}

/// The sidecar file of the totals, beside the score file (see `ScoreStore::load_totals`).
fn totals_path(path: &Path) -> std::path::PathBuf {
    path.with_file_name("score_totals.txt")
}

/// The store key of a chart file: the path with the Android storage aliases folded.
pub fn chart_key(path: &str) -> String {
    chart_identity(path)
}

/// Android exposes the same primary storage through several path aliases.
/// Keep missing/removed chart records resolvable without filesystem access.
fn chart_identity(path: &str) -> String {
    for alias in ["/sdcard/", "/storage/self/primary/", "/mnt/sdcard/"] {
        if let Some(relative) = path.strip_prefix(alias) {
            return format!("/storage/emulated/0/{relative}");
        }
    }
    path.to_string()
}

pub fn clear_status(cleared: bool, good: i64, bad: i64, mine: i64) -> i32 {
    if !cleared {
        return CLEAR_ASSISTED;
    }
    if bad > 0 || mine > 0 {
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
    rank_ceiling: i64,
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
    // CStage結果 uses integer Math.Min(10, stars) / 2 before assigning
    // to float; odd star counts must not earn an extra half-star bonus.
    let star_rate = (stars.min(10.0) / 2.0).floor();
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
    let tier = (score_rank_with_ceiling(score, rank_ceiling) + 1).clamp(0, 7) as usize;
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
    /// Index 0..=6 = the 500k..1M rank tiers; unranked scores are excluded.
    pub score_rank_counts: [i32; 7],
    /// Index 0 = assisted, 1 = clear, 2 = full combo, 3 = all perfect.
    pub crown_counts: [i32; 4],
    pub medals: i64,
}

impl ScoreStore {
    pub fn load(path: &Path) -> ScoreStore {
        let mut store = ScoreStore::default();
        store.load_totals(&totals_path(path));
        let Ok(text) = std::fs::read_to_string(path) else {
            return store;
        };
        let mut current: Option<String> = None;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("medals=") {
                store.medals = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("favorite\t") {
                store.favorites.insert(chart_identity(rest.trim()));
            } else if let Some(rest) = line.strip_prefix("song\t") {
                let key = chart_identity(rest.trim());
                store.songs.entry(key.clone()).or_default();
                current = Some(key);
            } else if let Some(rest) = line.strip_prefix("course\t") {
                if let Some(key) = &current {
                    let parts: Vec<&str> = rest.split('\t').collect();
                    if parts.len() >= 4 {
                        let course: usize = parts[0].parse().unwrap_or(0);
                        if course < 5 {
                            let songs = store.songs.get_mut(key);
                            if let Some(slots) = songs {
                                let loaded = CourseBest {
                                    score: parts[1].parse().unwrap_or(0),
                                    rank: parts[2].parse().unwrap_or(-1),
                                    clear: parts[3].parse().unwrap_or(-1),
                                    play_count: parts
                                        .get(4)
                                        .and_then(|v| v.parse().ok())
                                        .unwrap_or(1),
                                    last_played_ms: parts
                                        .get(5)
                                        .and_then(|v| v.parse().ok())
                                        .unwrap_or(0),
                                    rank_ceiling: parts
                                        .get(6)
                                        .and_then(|value| value.parse().ok())
                                        .filter(|ceiling| *ceiling >= 1_000_000),
                                };
                                slots[course] = Some(match slots[course] {
                                    Some(previous) => previous.merge(loaded),
                                    None => loaded,
                                });
                            }
                        }
                    }
                }
            }
        }
        store
    }

    /// The totals and AI counts live in their own file beside the score file: an earlier build rewrites
    /// the score file without knowing these lines, and would drop them; it never touches this file.
    fn load_totals(&mut self, path: &Path) {
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("total_earned=") {
                self.total_earned = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("ai_playcount=") {
                self.ai_playcount = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("ai_wins=") {
                self.ai_wins = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("character_playcount.") {
                // the folder is everything before the last '=', so a folder name may hold one
                if let Some((folder, count)) = rest.rsplit_once('=') {
                    self.character_playcounts
                        .insert(folder.to_string(), count.trim().parse().unwrap_or(0));
                }
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let mut text = String::new();
        text.push_str(&format!("medals={}\n", self.medals));
        let mut favorites: Vec<&String> = self.favorites.iter().collect();
        favorites.sort();
        for path in favorites {
            text.push_str(&format!("favorite\t{path}\n"));
        }
        let mut keys: Vec<&String> = self.songs.keys().collect();
        keys.sort();
        for key in keys {
            text.push_str(&format!("song\t{key}\n"));
            if let Some(slots) = self.songs.get(key) {
                for (course, best) in slots.iter().enumerate() {
                    if let Some(best) = best {
                        text.push_str(&format!(
                            "course\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                            course,
                            best.score,
                            best.rank,
                            best.clear,
                            best.play_count,
                            best.last_played_ms,
                            best.rank_ceiling
                                .map(|ceiling| ceiling.to_string())
                                .unwrap_or_default()
                        ));
                    }
                }
            }
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, text)?;
        let mut totals = format!(
            "total_earned={}\nai_playcount={}\nai_wins={}\n",
            self.total_earned, self.ai_playcount, self.ai_wins
        );
        for (folder, count) in &self.character_playcounts {
            totals.push_str(&format!("character_playcount.{folder}={count}\n"));
        }
        std::fs::write(totals_path(path), totals)
    }

    /// One more play of the equipped character `folder` (CStageResult.cs:711-716): counted for every play that is not
    /// auto play, whatever the play registers.
    pub fn record_character_play(&mut self, folder: &str) {
        *self
            .character_playcounts
            .entry(folder.to_string())
            .or_insert(0) += 1;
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
        mine: i64,
        cleared: bool,
        auto_play: bool,
        rank_ceiling: i64,
    ) -> i64 {
        if auto_play {
            return 0;
        }
        let rank_ceiling = rank_ceiling.max(1_000_000);
        let rank = score_rank_with_ceiling(score, rank_ceiling);
        let clear = clear_status(cleared, good, bad, mine);
        let medals = earned_medals(
            course as i32,
            level,
            score,
            perfect,
            good,
            bad,
            cleared,
            auto_play,
            rank_ceiling,
        );
        self.medals += medals;
        self.total_earned += medals;
        let last_played_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let slots = self.songs.entry(chart_identity(chart_key)).or_default();
        let slot = &mut slots[course.min(4)];
        let played = CourseBest {
            score,
            rank,
            clear,
            play_count: 1,
            last_played_ms,
            rank_ceiling: Some(rank_ceiling),
        };
        *slot = Some(slot.map_or(played, |previous| previous.merge(played)));
        medals
    }

    /// One finished AI battle: the play count, and the win count when the player won.
    pub fn record_ai_battle(&mut self, won: bool) {
        self.ai_playcount += 1;
        if won {
            self.ai_wins += 1;
        }
    }

    /// Repair legacy ranks using already-indexed chart metadata, without I/O.
    /// Unavailable charts stay unverified until they become available again.
    pub fn reconcile_rank_ceilings(&mut self, chart_key: &str, ceilings: &[i64; 5]) {
        if let Some(slots) = self.songs.get_mut(&chart_identity(chart_key)) {
            for (slot, &ceiling) in slots.iter_mut().zip(ceilings) {
                if let Some(best) = slot {
                    best.reconcile_rank(ceiling);
                }
            }
        }
    }

    /// OpenTaiko score pads: 0..=4 select a course, 5 combines Oni and Ura.
    pub fn hud_counts(&self, table: usize) -> HudCounts {
        let mut counts = HudCounts {
            medals: self.medals,
            ..HudCounts::default()
        };
        for slots in self.songs.values() {
            for (course, best) in slots.iter().enumerate() {
                if !(course == table.min(5) || (table >= 5 && course >= 3)) {
                    continue;
                }
                let Some(best) = best else { continue };
                if (0..7).contains(&best.rank) {
                    counts.score_rank_counts[best.rank as usize] += 1;
                }
                let clear_bucket = (best.clear).clamp(CLEAR_ASSISTED, CLEAR_PERFECT) as usize;
                counts.crown_counts[clear_bucket] += 1;
            }
        }
        counts
    }

    pub fn course_bests(&self, chart_key: &str) -> Option<&[Option<CourseBest>; 5]> {
        self.songs.get(&chart_identity(chart_key))
    }

    pub fn high_score(&self, chart_key: &str) -> Option<(usize, i64)> {
        let slots = self.course_bests(chart_key)?;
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

    pub fn is_favorite(&self, chart_key: &str) -> bool {
        self.favorites.contains(&chart_identity(chart_key))
    }

    pub fn toggle_favorite(&mut self, chart_key: &str) -> bool {
        let key = chart_identity(chart_key);
        if self.favorites.remove(&key) {
            false
        } else {
            self.favorites.insert(key);
            true
        }
    }

    pub fn recent_paths(&self) -> Vec<String> {
        let mut recent = self
            .songs
            .iter()
            .filter_map(|(path, courses)| {
                courses
                    .iter()
                    .flatten()
                    .map(|best| best.last_played_ms)
                    .max()
                    .filter(|played_at| *played_at > 0)
                    .map(|played_at| (played_at, path.clone()))
            })
            .collect::<Vec<_>>();
        recent.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        recent.into_iter().map(|(_, path)| path).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_plays_are_counted_per_folder_and_kept_in_the_totals() {
        // CStageResult.cs:711-716: `.character_playcount_<folder>` += 1 for each play; the folder may hold '='
        let dir =
            std::env::temp_dir().join(format!("score-character-plays-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("score.txt");
        let mut store = ScoreStore::default();
        store.record_character_play("Normal");
        store.record_character_play("Normal");
        store.record_character_play("Hard=Mode");
        store.save(&path).unwrap();
        let reloaded = ScoreStore::load(&path);
        assert_eq!(reloaded.character_playcounts.get("Normal"), Some(&2));
        assert_eq!(reloaded.character_playcounts.get("Hard=Mode"), Some(&1));
        // a later score write keeps the totals (the score file is rewritten by every play)
        reloaded.save(&path).unwrap();
        assert_eq!(
            ScoreStore::load(&path).character_playcounts.get("Normal"),
            Some(&2)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A build before the totals existed writes only the score file, in its own format, and drops
    /// any line it does not know. The totals sidecar must survive that rewrite.
    #[test]
    fn totals_survive_an_earlier_build_rewriting_the_score_file() {
        let dir = std::env::temp_dir().join(format!("score-totals-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("score.txt");
        let store = ScoreStore {
            medals: 42,
            total_earned: 777,
            ai_playcount: 5,
            ai_wins: 2,
            ..Default::default()
        };
        store.save(&path).unwrap();
        let reloaded = ScoreStore::load(&path);
        assert_eq!(
            (
                reloaded.total_earned,
                reloaded.ai_playcount,
                reloaded.ai_wins
            ),
            (777, 5, 2)
        );
        // the earlier build: its own format, no totals lines
        std::fs::write(
            &path,
            "medals=42\nsong\t/songs/a.tja\ncourse\t3\t800000\t5\t2\t1\t0\n",
        )
        .unwrap();
        let after = ScoreStore::load(&path);
        assert_eq!(after.medals, 42);
        assert_eq!(
            after.songs["/songs/a.tja"][3].map(|b| b.score),
            Some(800_000)
        );
        assert_eq!(
            (after.total_earned, after.ai_playcount, after.ai_wins),
            (777, 5, 2)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn chart_ceiling_controls_saved_rank_medals_and_autoplay_guard() {
        let mut store = ScoreStore::default();
        assert_eq!(
            store.record_result(
                "chart.tja",
                3,
                10,
                1_000_000,
                100,
                0,
                0,
                0,
                true,
                false,
                1_000_020
            ),
            31
        );
        assert_eq!(store.course_bests("chart.tja").unwrap()[3].unwrap().rank, 5);
        assert_eq!(
            store.record_result(
                "chart.tja",
                3,
                10,
                1_000_020,
                100,
                0,
                0,
                0,
                true,
                false,
                1_000_020
            ),
            34
        );
        let best = store.course_bests("chart.tja").unwrap()[3].unwrap();
        assert_eq!(best.rank, 6);
        assert_eq!(best.rank_ceiling, Some(1_000_020));
        let medals = store.medals;
        assert_eq!(
            store.record_result(
                "chart.tja",
                3,
                10,
                2_000_000,
                100,
                0,
                0,
                0,
                true,
                true,
                1_000_020
            ),
            0
        );
        assert_eq!(store.medals, medals);
        assert_eq!(store.course_bests("chart.tja").unwrap()[3], Some(best));
    }

    #[test]
    fn legacy_rank_reconciliation_preserves_scores_clears_counts_and_survives_round_trip() {
        let path =
            std::env::temp_dir().join(format!("tja-rank-ceiling-{}.dat", std::process::id()));
        std::fs::write(
            &path,
            "medals=123\nsong\t/sdcard/chart.tja\ncourse\t3\t1000000\t6\t2\t7\t42\n",
        )
        .unwrap();
        let mut store = ScoreStore::load(&path);
        let old = store.course_bests("/storage/emulated/0/chart.tja").unwrap()[3].unwrap();
        assert_eq!(old.rank_ceiling, None);
        store.reconcile_rank_ceilings("/sdcard/chart.tja", &[0, 0, 0, 1_000_020, 0]);
        let best = store.course_bests("/sdcard/chart.tja").unwrap()[3].unwrap();
        assert_eq!(best.rank, 5);
        assert_eq!(
            (best.score, best.clear, best.play_count, best.last_played_ms),
            (old.score, old.clear, old.play_count, old.last_played_ms)
        );
        assert_eq!(store.medals, 123);
        store.save(&path).unwrap();
        let loaded = ScoreStore::load(&path);
        assert_eq!(
            loaded.course_bests("/sdcard/chart.tja").unwrap()[3],
            Some(best)
        );
        assert_eq!(
            loaded.hud_counts(5).score_rank_counts,
            [0, 0, 0, 0, 0, 1, 0]
        );
        // A later chart revision must not retroactively demote verified plays.
        store.reconcile_rank_ceilings("/sdcard/chart.tja", &[0, 0, 0, 2_000_000, 0]);
        assert_eq!(
            store.course_bests("/sdcard/chart.tja").unwrap()[3],
            Some(best)
        );
        std::fs::remove_file(path).unwrap();
    }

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
        assert_eq!(clear_status(false, 0, 10, 0), CLEAR_ASSISTED);
        assert_eq!(clear_status(true, 3, 1, 0), CLEAR_CLEARED);
        assert_eq!(clear_status(true, 3, 0, 0), CLEAR_FULL_COMBO);
        assert_eq!(clear_status(true, 0, 0, 0), CLEAR_PERFECT);
        assert_eq!(clear_status(true, 0, 0, 1), CLEAR_CLEARED);
        assert_eq!(clear_status(true, 3, 0, 1), CLEAR_CLEARED);
    }

    #[test]
    fn medal_formula_matches_the_result_stage_constants() {
        // Autoplay earns nothing, failed plays floor at 5.
        assert_eq!(
            earned_medals(3, 10, 900_000, 100, 0, 5, false, true, 1_000_000),
            0
        );
        assert_eq!(
            earned_medals(3, 10, 400_000, 100, 0, 5, false, false, 1_000_000),
            5
        );
        // Oni Lv10 all-perfect 1M: diffModifier=2.75 so
        // (int)(5 + (int)(2.75*5*1.0) + 3*2.75 + 3*2.75) = (int)34.5 = 34.
        assert_eq!(
            earned_medals(3, 10, 1_000_000, 100, 0, 0, true, false, 1_000_000),
            34
        );
        // Cleared with misses at 500k-600k: acc=(100*40/(100*50))^3=0.512,
        // 5 + (int)(2.75*5*0.512) + 0 + 0 = 12.
        assert_eq!(
            earned_medals(3, 10, 550_000, 40, 0, 10, true, false, 1_000_000),
            12
        );
        assert_eq!(
            earned_medals(0, 3, 1_000_000, 100, 0, 0, true, false, 1_000_000),
            19
        );
        assert_eq!(
            earned_medals(3, 5, 1_000_000, 100, 0, 0, true, false, 1_000_000),
            26
        );
    }

    #[test]
    fn hud_counts_keep_all_seven_rank_tiers_and_separate_course_pads() {
        let mut store = ScoreStore::default();
        for course in 0..5 {
            for (tier, score) in [
                499_999, 500_000, 600_000, 700_000, 800_000, 900_000, 950_000, 1_000_000,
            ]
            .into_iter()
            .enumerate()
            {
                store.record_result(
                    &format!("/songs/{course}-{tier}.tja"),
                    course,
                    5,
                    score,
                    100,
                    0,
                    0,
                    0,
                    true,
                    false,
                    1_000_000,
                );
            }
        }
        for course in 0..5 {
            let counts = store.hud_counts(course);
            assert_eq!(counts.score_rank_counts, [1; 7], "course {course}");
            assert_eq!(counts.crown_counts, [0, 0, 0, 8], "course {course}");
        }
        assert_eq!(store.hud_counts(5).score_rank_counts, [2; 7]);
        assert_eq!(store.hud_counts(5).crown_counts, [0, 0, 0, 16]);
    }

    #[test]
    fn store_round_trips_and_aggregates_hud_counts() {
        let path = std::env::temp_dir().join(format!("tja-score-store-{}.txt", std::process::id()));
        let mut store = ScoreStore::default();
        assert_eq!(
            store.record_result(
                "/songs/mada.tja",
                3,
                10,
                1_202_820,
                999,
                0,
                0,
                0,
                true,
                false,
                1_000_000
            ),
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
            0,
            false,
            false,
            1_000_000,
        );
        store.record_result(
            "/songs/visual.tja",
            2,
            5,
            700_000,
            60,
            30,
            0,
            0,
            true,
            false,
            1_000_000,
        );
        store.save(&path).expect("save");
        let loaded = ScoreStore::load(&path);
        assert_eq!(loaded.medals, store.medals);
        let counts = loaded.hud_counts(5);
        // Hard (diff 2, Lv5) full combo at 700k: sr tier 3 -> modifier 0, so
        // C# integer Lv5/2 is 2: (int)(5 + (int)(2.5*2*acc) + 2*2.5) = 12.
        let visual_medals = 12_i64;
        assert_eq!(counts.medals, 34 + 5 + visual_medals);
        // The combined Oni/Ura board includes the 1M rank and excludes
        // Normal/Hard records, which have their own score pads.
        let mut expected_ranks = [0i32; 7];
        expected_ranks[6] = 1;
        assert_eq!(counts.score_rank_counts, expected_ranks);
        let expected_crowns = [0, 0, 0, 1];
        assert_eq!(counts.crown_counts, expected_crowns);
        assert_eq!(loaded.hud_counts(1).score_rank_counts, [0; 7]);
        assert_eq!(loaded.hud_counts(1).crown_counts, [1, 0, 0, 0]);
        assert_eq!(
            loaded.hud_counts(2).score_rank_counts,
            [0, 0, 1, 0, 0, 0, 0]
        );
        assert_eq!(loaded.high_score("/songs/mada.tja"), Some((3, 1_202_820)));
        assert_eq!(loaded.high_score("/songs/missing.tja"), None);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn autoplay_does_not_update_records_or_create_an_unplayed_course() {
        let mut store = ScoreStore::default();
        store.record_result(
            "/songs/a.tja",
            3,
            6,
            1440,
            1,
            0,
            452,
            0,
            false,
            false,
            1_000_000,
        );
        let songs = store.songs.clone();
        let medals = store.medals;
        assert_eq!(
            store.record_result(
                "/songs/a.tja",
                3,
                6,
                1_004_560,
                453,
                0,
                0,
                0,
                true,
                true,
                1_000_000
            ),
            0
        );
        assert_eq!(
            store.record_result(
                "/songs/new.tja",
                4,
                8,
                1_200_000,
                999,
                0,
                0,
                0,
                true,
                true,
                1_000_000
            ),
            0
        );
        assert_eq!(store.songs, songs);
        assert_eq!(store.medals, medals);
    }

    #[test]
    fn mine_hit_cannot_save_a_full_combo_or_perfect_crown() {
        let mut store = ScoreStore::default();
        store.record_result(
            "/songs/mines.tja",
            3,
            6,
            1_000_000,
            100,
            0,
            0,
            1,
            true,
            false,
            1_000_000,
        );
        let best = store.songs["/songs/mines.tja"][3].unwrap();
        assert_eq!(best.clear, CLEAR_CLEARED);
        assert_eq!(best.rank, 6);
        store.record_result(
            "/songs/mines.tja",
            3,
            6,
            1_000_000,
            100,
            0,
            0,
            0,
            true,
            false,
            1_000_000,
        );
        assert_eq!(
            store.songs["/songs/mines.tja"][3].unwrap().clear,
            CLEAR_PERFECT
        );
    }

    #[test]
    fn best_records_keep_the_higher_score_rank_and_clear() {
        let mut store = ScoreStore::default();
        store.record_result(
            "/songs/a.tja",
            3,
            10,
            600_000,
            50,
            5,
            5,
            0,
            true,
            false,
            1_000_000,
        );
        store.record_result(
            "/songs/a.tja",
            3,
            10,
            400_000,
            10,
            0,
            90,
            0,
            false,
            false,
            1_000_000,
        );
        store.record_result(
            "/songs/a.tja",
            3,
            10,
            950_000,
            90,
            10,
            0,
            0,
            true,
            false,
            1_000_000,
        );
        let best = &store.songs["/songs/a.tja"][3].unwrap();
        assert_eq!(best.score, 950_000);
        assert_eq!(best.rank, 5);
        assert_eq!(best.clear, CLEAR_FULL_COMBO);
        assert_eq!(best.play_count, 3);
    }
}
