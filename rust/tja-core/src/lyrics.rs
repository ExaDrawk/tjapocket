//! External lyric file parsers (.lrc / .vtt), ported from Kotlin
//! `TjaLyricFileParser.kt`. Formats accepted by OpenTaiko's CTja.

use crate::model::TjaLyric;

/// Returns `None` for an unsupported or malformed file, otherwise its lyric events.
pub fn parse_lyric_file(file_name: &str, text: &str) -> Option<Vec<TjaLyric>> {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".lrc") {
        Some(parse_lrc(text))
    } else if lower.ends_with(".vtt") {
        Some(parse_vtt(text))
    } else {
        None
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

fn parse_lrc(text: &str) -> Vec<TjaLyric> {
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut events: Vec<TjaLyric> = Vec::new();
    for line in kotlin_lines(stripped) {
        let chars: Vec<char> = line.chars().collect();
        let mut consumed = 0usize;
        let mut times: Vec<f64> = Vec::new();
        let mut i = 0usize;
        while i < chars.len() {
            if chars[i] != '[' {
                i += 1;
                continue;
            }
            match parse_lrc_timestamp(&chars, i) {
                Some((end, minutes, seconds, fraction)) => {
                    if i != consumed && chars[consumed..i].iter().any(|c| !c.is_whitespace()) {
                        break;
                    }
                    consumed = end;
                    if !(0..=59).contains(&seconds) {
                        i = end;
                        continue;
                    }
                    let fraction_ms = match fraction.len() {
                        0 => 0.0,
                        1 => fraction.parse::<f64>().unwrap_or(0.0) * 100.0,
                        2 => fraction.parse::<f64>().unwrap_or(0.0) * 10.0,
                        _ => fraction[..3].parse::<f64>().unwrap_or(0.0),
                    };
                    times.push(minutes as f64 * 60_000.0 + seconds as f64 * 1_000.0 + fraction_ms);
                    i = end;
                }
                None => i += 1,
            }
        }
        if times.is_empty() {
            continue;
        }
        let rest: String = chars[consumed.min(chars.len())..].iter().collect();
        let value = clean_text(rest.trim());
        for time in times {
            events.push(TjaLyric {
                time_ms: time,
                text: value.clone(),
                branch: -1,
                segment_index: -1,
            });
        }
    }
    events.sort_by(|a, b| {
        a.time_ms
            .partial_cmp(&b.time_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.text.cmp(&b.text))
    });
    events
}

/// Parses `[mm:ss]` / `[mm:ss.frac]` starting at `chars[start] == '['`.
/// Returns (end_index_exclusive, minutes, seconds, fraction_digits).
fn parse_lrc_timestamp(chars: &[char], start: usize) -> Option<(usize, i64, i64, String)> {
    let mut i = start + 1;
    let digits = |chars: &[char], i: &mut usize, max: usize, min: usize| -> Option<String> {
        let begin = *i;
        while *i < chars.len() && chars[*i].is_ascii_digit() && *i - begin < max {
            *i += 1;
        }
        if *i - begin < min {
            None
        } else {
            Some(chars[begin..*i].iter().collect())
        }
    };
    let minutes = digits(chars, &mut i, 3, 1)?;
    if i >= chars.len() || chars[i] != ':' {
        return None;
    }
    i += 1;
    let seconds = digits(chars, &mut i, 2, 2)?;
    let mut fraction = String::new();
    if i < chars.len() && (chars[i] == '.' || chars[i] == ':') {
        let save = i;
        i += 1;
        match digits(chars, &mut i, 3, 1) {
            Some(f) => fraction = f,
            None => i = save,
        }
    }
    if i >= chars.len() || chars[i] != ']' {
        return None;
    }
    let minutes_v = minutes.parse::<i64>().ok()?;
    let seconds_v = seconds.parse::<i64>().ok()?;
    Some((i + 1, minutes_v, seconds_v, fraction))
}

fn parse_vtt(text: &str) -> Vec<TjaLyric> {
    let stripped = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let lines = kotlin_lines(stripped);
    if lines
        .first()
        .map(|l| l.trim().to_ascii_lowercase().starts_with("webvtt"))
        != Some(true)
    {
        return Vec::new();
    }

    struct VttCue {
        start_ms: f64,
        end_ms: f64,
        text: String,
    }
    let mut cues: Vec<VttCue> = Vec::new();
    let mut index = 1usize;
    while index < lines.len() {
        while index < lines.len() && lines[index].trim().is_empty() {
            index += 1;
        }
        if index >= lines.len() {
            break;
        }
        if lines[index]
            .trim_start()
            .to_ascii_lowercase()
            .starts_with("note ")
        {
            while index < lines.len() && !lines[index].trim().is_empty() {
                index += 1;
            }
            continue;
        }
        let mut timing = &lines[index];
        if !timing.contains("-->") {
            index += 1;
            if index >= lines.len() {
                break;
            }
            timing = &lines[index];
        }
        let arrow = match timing.find("-->") {
            Some(a) => a,
            None => {
                index += 1;
                continue;
            }
        };
        let start = parse_vtt_time(&timing[..arrow]);
        let after = timing[arrow + 3..].trim();
        let end_str = match after.find(' ') {
            Some(sp) => &after[..sp],
            None => after,
        };
        let end = parse_vtt_time(end_str);
        index += 1;
        let mut body: Vec<&str> = Vec::new();
        while index < lines.len() && !lines[index].trim().is_empty() {
            body.push(&lines[index]);
            index += 1;
        }
        if let (Some(s), Some(e)) = (start, end) {
            if e >= s {
                let value = clean_text(body.join(" ").trim());
                if !value.is_empty() {
                    cues.push(VttCue {
                        start_ms: s,
                        end_ms: e,
                        text: value,
                    });
                }
            }
        }
    }

    cues.sort_by(|a, b| {
        a.start_ms
            .partial_cmp(&b.start_ms)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.text.cmp(&b.text))
    });
    let mut events: Vec<TjaLyric> = Vec::new();
    for (cue_index, cue) in cues.iter().enumerate() {
        events.push(TjaLyric {
            time_ms: cue.start_ms,
            text: cue.text.clone(),
            branch: -1,
            segment_index: -1,
        });
        let next_start = cues.get(cue_index + 1).map(|c| c.start_ms);
        if next_start.is_none() || next_start.is_some_and(|ns| cue.end_ms < ns) {
            events.push(TjaLyric {
                time_ms: cue.end_ms,
                text: String::new(),
                branch: -1,
                segment_index: -1,
            });
        }
    }
    events
}

fn parse_vtt_time(raw: &str) -> Option<f64> {
    let value = raw.trim();
    let parts: Vec<&str> = value.split(':').collect();
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let seconds_part = parts.last().unwrap().replace(',', ".");
    let seconds = seconds_part.parse::<f64>().ok()?;
    if !(0.0..60.0).contains(&seconds) {
        return None;
    }
    let minutes = parts[parts.len() - 2].parse::<i64>().ok()?;
    if !(0..=59).contains(&minutes) {
        return None;
    }
    let hours = if parts.len() == 3 {
        parts[0].parse::<i64>().ok()?
    } else {
        0
    };
    if hours < 0 {
        return None;
    }
    Some((hours * 3_600_000 + minutes * 60_000) as f64 + seconds * 1_000.0)
}

fn clean_text(value: &str) -> String {
    // strip <tag> markup
    let mut out = String::with_capacity(value.len());
    let mut in_tag = false;
    for c in value.chars() {
        if c == '<' {
            in_tag = true;
        } else if c == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(c);
        }
    }
    // case-insensitive entity replacement
    for (entity, replacement) in [
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
    ] {
        out = replace_ignore_case(&out, entity, replacement);
    }
    out.trim().to_string()
}

fn replace_ignore_case(haystack: &str, needle: &str, replacement: &str) -> String {
    let lower = haystack.to_ascii_lowercase();
    let target = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(haystack.len());
    let mut rest = 0usize;
    let mut i = 0usize;
    while i < lower.len() {
        if lower[i..].starts_with(&target) {
            out.push_str(&haystack[rest..i]);
            out.push_str(replacement);
            i += target.len();
            rest = i;
        } else {
            let ch_len = haystack[i..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1);
            i += ch_len;
        }
    }
    out.push_str(&haystack[rest..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lrc_timestamps_and_cleanup() {
        let events =
            parse_lyric_file("song.lrc", "[00:01.5]<i>A &amp; B</i>\n[01:00]second").unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].time_ms, 1500.0);
        assert_eq!(events[0].text, "A & B");
        assert_eq!(events[1].time_ms, 60_000.0);
        assert_eq!(events[1].text, "second");
    }

    #[test]
    fn lrc_multi_timestamp_line() {
        let events = parse_lyric_file("a.lrc", "[00:01][00:05]echo").unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].time_ms, 1000.0);
        assert_eq!(events[1].time_ms, 5000.0);
    }

    #[test]
    fn vtt_cues_emit_clear_events() {
        let vtt = "WEBVTT\n\n00:01.000 --> 00:03.000\nhello\n\n00:05.000 --> 00:06.000\nbye\n";
        let events = parse_lyric_file("lyrics.vtt", vtt).unwrap();
        let times: Vec<f64> = events.iter().map(|e| e.time_ms).collect();
        assert_eq!(times, vec![1000.0, 3000.0, 5000.0, 6000.0]);
        assert_eq!(events[1].text, "");
        assert_eq!(events[2].text, "bye");
    }

    #[test]
    fn unsupported_extension_is_none() {
        assert!(parse_lyric_file("a.txt", "x").is_none());
    }
}
