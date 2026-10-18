//! OpenTaiko CTja.tSenotes_Core_V2, using the musical sixteenth-note cursor.
use crate::{NoteType, TjaCourse, TjaNote};
use std::collections::HashMap;

#[allow(clippy::if_same_then_else)] // Keep the source rule precedence explicit.
pub fn senote_rows(course: &TjaCourse) -> HashMap<(i32, u32), i32> {
    let mut out = HashMap::new();
    for branch in 0..3 {
        let mut notes: Vec<&TjaNote> = course
            .notes
            .iter()
            .filter(|n| n.branch < 0 || n.branch == branch)
            .collect();
        if course.has_branch {
            notes.extend(course.branch_notes[branch as usize].iter());
        }
        notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms).then(a.id.cmp(&b.id)));
        let mut seen = std::collections::HashSet::new();
        notes.retain(|note| seen.insert(note.id));
        let mut rows: Vec<i32> = notes
            .iter()
            .map(|n| {
                n.fixed_senote.unwrap_or(match n.kind {
                    NoteType::Don => 0,
                    NoteType::Kat => 3,
                    NoteType::DonBig | NoteType::DonHand => 5,
                    NoteType::KatBig | NoteType::KatHand => 6,
                    NoteType::Roll | NoteType::RollKat => 7,
                    NoteType::RollBig | NoteType::RollClap => 10,
                    NoteType::Balloon => 11,
                    _ => -1,
                })
            })
            .collect();
        let mut doco_count = 0;
        let mut i = 0usize;
        while i < notes.len() {
            let mut time = [0.0f64; 7];
            let mut sort = [-1i32; 7];
            for j in 0..7 {
                let k = i as isize + j as isize - 3;
                if k < 0 {
                    time[j] = (-1e9 - notes[i].scroll_position).abs();
                } else if k as usize >= notes.len() {
                    time[j] = (1e9 - notes[i].scroll_position).abs();
                } else {
                    let n = notes[k as usize];
                    time[j] =
                        ((n.scroll_position - notes[i].scroll_position) * n.scroll as f64).abs();
                    sort[j] = match n.kind {
                        NoteType::Don => 0x11,
                        NoteType::Kat => 0x12,
                        NoteType::DonBig => 0x13,
                        NoteType::KatBig => 0x14,
                        _ => 0x15,
                    };
                }
            }
            if notes[i].fixed_senote.is_some() {
                i += 1;
                continue;
            }
            match notes[i].kind {
                NoteType::Don => {
                    if time[2] > 2.0
                        && time[4] == 2.0
                        && sort[4] == 1
                        && time[5] == 4.0
                        && sort[5] == 0x11
                        && time[6] == 6.0
                        && sort[6] == 0x11
                    {
                        rows[i] = 1;
                        doco_count = 1;
                        i += 1;
                        continue;
                    } else if doco_count != 0 && time[2] == 2.0 && time[4] == 2.0 && sort[4] == 0x11
                    {
                        rows[i] = if doco_count % 2 == 0 { 1 } else { 2 };
                        doco_count += 1;
                        i += 1;
                        continue;
                    } else {
                        doco_count = 0;
                    }
                    if time[1] >= 4.1
                        && time[2] == 2.0
                        && time[4] == 2.0
                        && time[5] >= 4.1
                        && sort[2] == 0x11
                        && sort[4] == 0x11
                    {
                        let triplet = if notes[i].bpm >= 120.0 {
                            [1, 2, 0]
                        } else {
                            [0, 0, 0]
                        };
                        rows[i - 1..=i + 1].copy_from_slice(&triplet);
                        i += 1;
                        continue;
                    }
                    if time[2] >= 2.0 && time[4] >= 2.0 && notes[i].bpm < 120.0 {
                        rows[i] = 0;
                        i += 1;
                        continue;
                    }
                    if time[0] >= 3.4
                        && time[1] == 2.0
                        && time[2] == 1.0
                        && time[4] == 1.0
                        && time[5] == 2.0
                        && time[6] >= 3.4
                        && [1, 2, 4, 5].iter().all(|j| sort[*j] == 0x11)
                    {
                        rows[i - 2..=i + 2].copy_from_slice(&[1, 2, 1, 2, 0]);
                        i += 3;
                        continue;
                    } else if time[1] >= 2.4
                        && time[2] == 1.0
                        && time[4] == 1.0
                        && time[5] >= 2.4
                        && sort[2] == 0x11
                        && sort[4] == 0x11
                    {
                        rows[i] = 2;
                    } else if time[4] > 2.0
                        || (time[4] >= 1.4 && time[2] <= 1.4)
                        || (time[4] >= 2.0 && time[5] <= 3.0)
                        || (time[4] >= 2.0 && matches!(sort[4], 0x13 | 0x14))
                    {
                        rows[i] = 0;
                    } else {
                        rows[i] = 1;
                    }
                }
                NoteType::Kat => {
                    doco_count = 0;
                    if time[2] == 2.0
                        && time[4] == 2.0
                        && i > 0
                        && i + 1 < notes.len()
                        && [i - 1, i, i + 1].iter().all(|j| notes[*j].bpm < 120.0)
                    {
                        rows[i] = 3;
                    } else if time[4] > 2.0
                        || (time[4] >= 1.4 && time[2] <= 1.4)
                        || (time[4] >= 2.0 && time[5] <= 3.0)
                        || (time[4] >= 2.0 && matches!(sort[4], 0x13 | 0x14))
                    {
                        rows[i] = 3;
                    } else {
                        rows[i] = 4;
                    }
                }
                _ => {
                    doco_count = 0;
                }
            }
            i += 1;
        }
        for (note, row) in notes.iter().zip(rows) {
            // Explicit #SENOTECHANGE remains authoritative even when a motif rewrites neighbours.
            out.insert((branch, note.id), note.fixed_senote.unwrap_or(row));
        }
    }
    out
}
