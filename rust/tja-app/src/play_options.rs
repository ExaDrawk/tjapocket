//! Gameplay transformations selected by the skinned CActPlayOption panel.
use tja_core::{NoteType, TjaCourse, TjaNote};
use tja_skin::play_options::PlayOptions;

// A single per-play seed keeps duplicate branch views of a chip identical.
fn random_percent(seed: u64, id: u32, salt: u64) -> u64 {
    let mut x = seed.wrapping_add(id as u64).wrapping_add(salt);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    (x ^ (x >> 31)) % 100
}

pub fn apply_course(course: &mut TjaCourse, options: &PlayOptions, seed: u64) {
    let rate = options.song_speed();
    let flip = options.values[2] != 0;
    let random = options.values[3];
    let swap_percent = match random {
        1 => 21,
        2 if flip => 81,
        2 => 51,
        _ if flip => 100,
        _ => 0,
    };
    let transform = |note: &mut TjaNote| {
        if random_percent(seed, note.id, 0) < swap_percent {
            note.kind = match note.kind {
                NoteType::Don => NoteType::Kat,
                NoteType::Kat => NoteType::Don,
                NoteType::DonBig => NoteType::KatBig,
                NoteType::KatBig => NoteType::DonBig,
                kind => kind,
            };
            if note.is_judgeable() {
                note.fixed_senote = None;
            }
        }
        match options.values[11] {
            1 => note.scroll *= (random_percent(seed, note.id, 1) + 50) as f32 / 100.0,
            // DBCharacter.CEffect defaults: BombFactor 20, FuseRollFactor 0.
            2 if note.is_judgeable() && random_percent(seed, note.id, 2) < 20 => {
                note.kind = NoteType::Mine
            }
            _ => {}
        }
        note.time_ms /= rate;
        note.end_time_ms /= rate;
        note.bpm *= rate;
        note.sudden_show_ms /= rate;
        note.sudden_move_ms /= rate;
        if let Some(end) = note.roll_end.as_mut() {
            end.time_ms /= rate;
            end.bpm *= rate;
            end.sudden_move_ms /= rate;
        }
    };
    for note in &mut course.notes {
        transform(note);
    }
    for segment in &mut course.branch_segments {
        for notes in segment {
            for note in notes {
                transform(note);
            }
        }
    }
    for notes in &mut course.branch_notes {
        for note in notes {
            transform(note);
        }
    }
    for bar in &mut course.bars {
        bar.time_ms /= rate;
        bar.bpm *= rate;
    }
    for tempo in &mut course.tempo_changes {
        tempo.time_ms /= rate;
        tempo.bpm *= rate;
    }
    for point in &mut course.branch_points {
        point.time_ms /= rate;
        point.judge_time_ms /= rate;
    }
    for times in [
        &mut course.segment_end_times,
        &mut course.section_times,
        &mut course.level_hold_times,
    ] {
        for t in times {
            *t /= rate;
        }
    }
    for ranges in [
        &mut course.gogo_ranges,
        &mut course.jp_ranges,
        &mut course.hb_ranges,
    ] {
        for r in ranges {
            r.start /= rate;
            r.end /= rate;
        }
    }
    for event in &mut course.section_events {
        event.time_ms /= rate;
    }
    for lyric in &mut course.lyrics {
        lyric.time_ms /= rate;
    }
    for event in &mut course.video_events {
        event.time_ms /= rate;
    }
    for scroll in &mut course.jpos_scrolls {
        scroll.time_ms /= rate;
        scroll.move_duration_ms /= rate;
    }
    for point in &mut course.scroll_points {
        point.time_ms /= rate;
        point.bpm *= rate;
    }
    for song in &mut course.dan_songs {
        song.start_time_ms /= rate;
        song.end_time_ms /= rate;
    }
    course.bpm *= rate;
    course.chart_end_time_ms /= rate;
    course.init_derived();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branch_decision_and_split_follow_song_speed_together() {
        let song=tja_core::parse_with("BPM:120\nCOURSE:Oni\n#START\n1,\n0,\n#BRANCHSTART p,50,90\n#N\n1,\n#E\n2,\n#M\n3,\n#BRANCHEND\n#END\n",tja_core::ParseOptions::new("branch.tja")).unwrap();
        let mut course = song.courses[0].clone();
        let mut options = PlayOptions::new(false);
        options.values[9] = 15;
        apply_course(&mut course, &options, 1);
        let point = &course.branch_points[0];
        assert_eq!((point.judge_time_ms, point.time_ms), (1000.0, 2000.0));
    }
    #[test]
    fn song_speed_transforms_tempo_event_time_and_effective_bpm_together() {
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n0000,\n#BPMCHANGE 180\n#DELAY 1\n0000,\n#END\n",
            tja_core::ParseOptions::new("tempo.tja"),
        )
        .unwrap();
        let mut course = song.courses[0].clone();
        let mut options = PlayOptions::new(false);
        options.values[9] = 15;
        apply_course(&mut course, &options, 1);
        assert_eq!(course.tempo_changes[0].time_ms, 1000.0);
        assert_eq!(course.tempo_changes[0].bpm, 360.0);
        let engine = tja_core::GameEngine::new(course, tja_core::GameSettings::default());
        assert_eq!(engine.bpm_at(999.0), 240.0);
        assert_eq!(engine.bpm_at(1000.0), 360.0);
    }

    #[test]
    fn mirror_and_song_speed_change_chart_and_all_branch_views_consistently() {
        let song = tja_core::parse_with(
            "BPM:120\nCOURSE:Oni\n#START\n1234,\n#END\n",
            tja_core::ParseOptions::new("options.tja"),
        )
        .unwrap();
        let mut course = song.courses[0].clone();
        let original = course.clone();
        let mut options = PlayOptions::new(false);
        options.values[2] = 1;
        options.values[9] = 15;
        apply_course(&mut course, &options, 1);
        assert_eq!(course.notes[0].kind, NoteType::Kat);
        assert_eq!(course.notes[1].kind, NoteType::Don);
        assert_eq!(course.notes[2].kind, NoteType::KatBig);
        assert_eq!(course.notes[3].kind, NoteType::DonBig);
        assert_eq!(course.notes[1].time_ms, original.notes[1].time_ms / 2.0);
        assert_eq!(course.bpm, 240.0);
        assert_eq!(course.chart_end_time_ms, original.chart_end_time_ms / 2.0);
        assert_eq!(options.scroll_speed(), 1.0);
    }
}
