use super::*;

/// `Dan_Cert.Start(0)`: an exam slot is judged song by song only when the
/// medley has more than one song and its last song declares the slot (`CTja`
/// copies the first declaration of every slot into song 0, so that is the
/// second half of PC's `DanSongs[0].Dan_C[j] != null` check).  Every other
/// slot is one exam over the whole medley; `CTja.Dan_C[slot]` keeps the first
/// declaration in chart order, so the later song-level duplicates are dropped.
/// Duplicated declarations inside one song keep the last one, like
/// `Dan_C[slot] = new Dan_C(...)`.
///
/// That song-0 copy is materialized here: a per-song slot that only later
/// songs declare gets the first declaration added to song 0, because
/// `Dan_Cert` judges it over song 0's notes as well (with Amount starting at
/// 0).  Charts that declare a per-song slot in every song keep exactly the
/// rows they had.
pub(super) fn normalize_dan_exam_scopes(songs: &mut [DanSong]) {
    if songs.is_empty() {
        return;
    }
    for song in songs.iter_mut() {
        let mut seen = Vec::new();
        let mut exams: Vec<DanExam> = Vec::with_capacity(song.exams.len());
        for exam in song.exams.drain(..).rev() {
            if seen.contains(&exam.slot) {
                continue;
            }
            seen.push(exam.slot);
            exams.push(exam);
        }
        exams.reverse();
        song.exams = exams;
    }
    let last = songs.len() - 1;
    let per_song: Vec<i32> = if songs.len() > 1 {
        songs[last].exams.iter().map(|exam| exam.slot).collect()
    } else {
        Vec::new()
    };
    let mut total_seen: Vec<i32> = Vec::new();
    for song in songs.iter_mut() {
        song.exams.retain(|exam| {
            if per_song.contains(&exam.slot) {
                return true;
            }
            if total_seen.contains(&exam.slot) {
                return false;
            }
            total_seen.push(exam.slot);
            true
        });
        for exam in song.exams.iter_mut() {
            exam.individual = per_song.contains(&exam.slot);
        }
    }
    // CTja copies the first declaration of every slot into `DanSongs[0]` when
    // that song has none, before `Dan_Cert.Start(0)` decides the scope; a
    // per-song slot declared only by later songs therefore judges song 0 too,
    // with the first declaration's condition (Amount starts at 0).
    let copied: Vec<DanExam> = per_song
        .iter()
        .filter(|slot| !songs[0].exams.iter().any(|exam| exam.slot == **slot))
        .filter_map(|slot| {
            songs
                .iter()
                .find_map(|song| song.exams.iter().find(|exam| exam.slot == *slot))
                .cloned()
                .map(|mut exam| {
                    exam.individual = true;
                    exam
                })
        })
        .collect();
    for exam in copied {
        let at = songs[0]
            .exams
            .iter()
            .position(|existing| existing.slot > exam.slot)
            .unwrap_or(songs[0].exams.len());
        songs[0].exams.insert(at, exam);
    }
}

pub(super) fn convert_note(rn: &RawNote, shift: f64) -> TjaNote {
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
pub(super) fn split_on_separator_runs(s: &str) -> Vec<&str> {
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
            // `#BGA01:file` is not a video header in OpenTaiko: CTja.cs:1728 reads it as the command `#BGA` (its
            // regex takes letters only), and the header pass returns for every `#` command (CTja.cs:3745-3755), so
            // no decoder is ever registered and a `#BGAON 01` finds nothing (CStagePlayScreenCommon.cs:3056-3064).
            // Only `BGA01:file` without the `#` is a video header (below). `#BGAON`/`#BGAOFF` are not matched here.
            if split_bga_command(&body).is_some() {
                continue;
            }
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
                "LEVEL" => p.set_level(&arg),
                "DANTICK" => p.set_dan_tick(&arg),
                "DANTICKCOLOR" => p.set_dan_tick_color(&arg),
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
                "BGAON" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        // CTja.cs:1975-1982: `#BGAON <index> <start seconds>`.
                        let mut fields = arg.split_whitespace();
                        let index_text = fields.next().unwrap_or("");
                        let parsed = bga_index(index_text).and_then(|index| {
                            let start = fields.next().ok_or_else(too_few_arguments)?;
                            let start_ms = first_number(start)
                                .ok_or_else(|| format!("Bad Double format: [{start}]"))?;
                            Ok((index, start_ms * 1000.0))
                        });
                        match parsed {
                            Ok((index, start_ms)) => p.video_events.push(TjaVideoEvent {
                                time_ms: p.cur_time(),
                                branch: p.event_branch(),
                                segment_index: p.event_segment(),
                                kind: TjaVideoEventKind::Start {
                                    index: index + 2,
                                    start_ms,
                                },
                            }),
                            Err(reason) => p.rejected_commands.push(RejectedTjaCommand {
                                command: "#BGAON".into(),
                                argument: arg.to_string(),
                                line_no: line_no + 1,
                                reason,
                            }),
                        }
                    }
                }
                "BGAOFF" => {
                    if p.in_course {
                        if !p.note_buffer.is_empty() {
                            p.flush_measure();
                        }
                        // CTja.cs:1983-1986: `#BGAOFF <index>`.
                        match bga_index(arg.split_whitespace().next().unwrap_or("")) {
                            Ok(index) => p.video_events.push(TjaVideoEvent {
                                time_ms: p.cur_time(),
                                branch: p.event_branch(),
                                segment_index: p.event_segment(),
                                kind: TjaVideoEventKind::Stop { index: index + 2 },
                            }),
                            Err(reason) => p.rejected_commands.push(RejectedTjaCommand {
                                command: "#BGAOFF".into(),
                                argument: arg.to_string(),
                                line_no: line_no + 1,
                                reason,
                            }),
                        }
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
            // a custom command keeps the name as written (CTja.cs compares it as written)
            let raw_key = line[..colon].trim().to_string();
            let key = raw_key.to_ascii_uppercase();
            let value = line[colon + 1..].trim().to_string();
            if raw_key.starts_with('.') {
                if p.seen_course {
                    p.custom_course.insert(raw_key, value.clone());
                } else {
                    p.custom_global.insert(raw_key, value.clone());
                }
            }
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
                "BGMOVIE" => {
                    p.metadata.movie = !value.is_empty();
                    p.movie = (!value.is_empty()).then(|| value.clone());
                }
                "MOVIEOFFSET" => p.movie_offset_ms = first_number(&value).unwrap_or(0.0) * 1000.0,
                ".CUTSCENE_INTRO" => p.cut_scene_intro = parse_cut_scene_intro(&value),
                ".CUTSCENE_OUTRO" => p.cut_scene_outros = parse_cut_scene_outros(&value),
                "SCENEPRESET" => {
                    p.scene_presets = value
                        .split(',')
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned)
                        .collect()
                }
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
                "BPM" => {
                    p.bpm = first_number(&value)
                        .filter(|value| *value > 0.0)
                        .unwrap_or(120.0)
                }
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
                        // CTja.cs:3870: clamped to CSound.MinimumSongVol..=MaximumSongVol (0..=200)
                        p.song_volume = truncate_to_i32(v).clamp(0, crate::model::MAX_SONG_VOL);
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
                    p.custom_course.clear();
                    p.seen_course = true;
                    p.select_course(&value);
                }
                "LEVEL" => p.set_level(&value),
                "DANTICK" => p.set_dan_tick(&value),
                "DANTICKCOLOR" => p.set_dan_tick_color(&value),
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
                key if key.len() == 5
                    && key.starts_with("BGA")
                    && key.as_bytes()[3..].iter().all(u8::is_ascii_digit) =>
                {
                    // CTja.cs:3959-3988: `#BGAxy:<file>` opens listVD key 10*x + y + 2.
                    let index = i32::from(key.as_bytes()[3] - b'0') * 10
                        + i32::from(key.as_bytes()[4] - b'0')
                        + 2;
                    if !value.is_empty() {
                        p.bga_videos.retain(|(existing, _)| *existing != index);
                        p.bga_videos.push((index, value.clone()));
                    }
                }
                other => {
                    if other.starts_with("EXAM") && p.numeric_six_course {
                        p.course = CourseId::parse("Dan");
                    }
                    if (other == "EXAM" || other.starts_with("EXAM")) && p.course.is_dan() {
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
            p.metadata.branches[course.course.index as usize] = !course.branch_points.is_empty();
        }
    }
    Ok(TjaSong {
        metadata: crate::model::SongMetadata {
            custom_commands: p.custom_global,
            ..p.metadata
        },
        title,
        subtitle,
        maker: p.maker,
        bpm: p.bpm,
        wave: p.wave,
        preimage: p.preimage,
        offset_ms: p.offset_ms,
        movie: p.movie,
        movie_offset_ms: p.movie_offset_ms,
        rejected_commands: p.rejected_commands,
        bga_videos: p.bga_videos,
        cut_scene_intro: p.cut_scene_intro,
        cut_scene_outros: p.cut_scene_outros,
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

/// `CTja.cs:4007-4014`: the repeat field (`<0` until first unmet, `>0` every time, else first met).
fn parse_cut_scene_repeat(raw: Option<&str>) -> CutSceneRepeat {
    match raw.and_then(|field| field.trim().parse::<i32>().ok()) {
        Some(value) if value < 0 => CutSceneRepeat::UntilFirstUnmet,
        Some(value) if value > 0 => CutSceneRepeat::EverytimeMet,
        _ => CutSceneRepeat::FirstMet,
    }
}

/// `.CUTSCENE_INTRO:<path>,<repeat?>` (CTja.cs:3994-4020).
fn parse_cut_scene_intro(value: &str) -> Option<CutSceneDef> {
    let mut fields = value.split(',');
    let path = fields.next().unwrap_or("").trim();
    if path.is_empty() {
        return None;
    }
    Some(CutSceneDef {
        path: path.to_string(),
        clear_requirement: 0,
        requirement_range: String::new(),
        repeat: parse_cut_scene_repeat(fields.next()),
    })
}

/// `.CUTSCENE_OUTRO:<path>,<clear status>,<scope>,<repeat?>,...` in groups of four
/// (CTja.cs:4021-4058). An empty path skips its group.
fn parse_cut_scene_outros(value: &str) -> Vec<CutSceneDef> {
    let fields: Vec<&str> = value.split(',').collect();
    let mut outros = Vec::new();
    for group in fields.chunks(4) {
        let path = group[0].trim();
        if path.is_empty() {
            continue;
        }
        let clear_requirement = group
            .get(1)
            .copied()
            .map(str::trim)
            .filter(|field| !field.is_empty())
            .and_then(|field| field.parse::<i32>().ok())
            .unwrap_or(0);
        let requirement_range = group
            .get(2)
            .copied()
            .map(str::trim)
            .filter(|field| !field.is_empty())
            .unwrap_or("me")
            .to_string();
        outros.push(CutSceneDef {
            path: path.to_string(),
            clear_requirement,
            requirement_range,
            repeat: parse_cut_scene_repeat(group.get(3).copied()),
        });
    }
    outros
}

/// `BGAxy[: ]<path>` → (CTja listVD key, path). `None` for `BGAON`/`BGAOFF` and other commands.
fn split_bga_command(body: &str) -> Option<(i32, String)> {
    let prefix = body.get(..3)?;
    if !prefix.eq_ignore_ascii_case("BGA") {
        return None;
    }
    let rest = &body[3..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() != 2 {
        return None;
    }
    let index = digits.parse::<i32>().ok()? + 2;
    let path = rest[2..]
        .trim_start_matches(|c: char| c == ':' || c.is_whitespace())
        .trim();
    (!path.is_empty()).then(|| (index, path.to_string()))
}

fn parse_int_list(arg: &str) -> Vec<i32> {
    arg.split(',')
        .map(str::trim)
        .filter_map(|s| s.parse::<i32>().ok())
        .collect()
}
