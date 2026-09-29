//! Tiny INI reader for TjaPocket layout config (PLAN #6: coordinates
//! live in config files, never in code). Accepts `key=value` inside
//! `[section]` blocks, `//` comments, and OpenTaiko-style absolute pixel
//! values in the skin resolution space.

use std::collections::HashMap;

pub fn parse_hex_color(value: &str) -> Option<u32> {
    let value = value.trim().trim_start_matches('#');
    match value.len() {
        6 => u32::from_str_radix(value, 16)
            .ok()
            .map(|rgb| 0xFF00_0000 | rgb),
        8 => u32::from_str_radix(value, 16).ok(),
        _ => None,
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ini {
    sections: HashMap<String, HashMap<String, String>>,
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        let mut sections: HashMap<String, HashMap<String, String>> = HashMap::new();
        let mut current = String::new();
        for raw in text.lines() {
            let line = raw.trim();
            let line = match line.find("//") {
                Some(i) => line[..i].trim(),
                None => line,
            };
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                current = line[1..line.len() - 1].trim().to_string();
                continue;
            }
            if let Some(eq) = line.find('=') {
                let key = line[..eq].trim().to_string();
                let value = line[eq + 1..].trim().to_string();
                sections
                    .entry(current.clone())
                    .or_default()
                    .insert(key, value);
            }
        }
        Ini { sections }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections.get(section)?.get(key).map(|s| s.as_str())
    }

    /// Apply a higher-priority config layer without changing the lower layer.
    /// This is used for the TJA Pocket overlay: OpenTaiko skin values remain
    /// the base, while mobile-only values replace only their own keys.
    pub fn overlay(&mut self, higher: &Ini) {
        for (section, values) in &higher.sections {
            self.sections.entry(section.clone()).or_default().extend(
                values
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone())),
            );
        }
    }

    pub fn with_overlay(base: &str, overlay: Option<&str>) -> Ini {
        let mut ini = Ini::parse(base);
        if let Some(overlay) = overlay {
            ini.overlay(&Ini::parse(overlay));
        }
        ini
    }

    pub fn f32(&self, section: &str, key: &str, default: f32) -> f32 {
        self.get(section, key)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }

    /// Hex colour. 6-digit values (#RRGGBB) gain the opaque alpha byte; 8-digit
    /// values (#AARRGGBB) are taken as-is. OpenTaiko configs use 6 digits.
    pub fn u32_hex(&self, section: &str, key: &str, default: u32) -> u32 {
        self.get(section, key)
            .and_then(parse_hex_color)
            .unwrap_or(default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sections_comments_and_hex() {
        let ini =
            Ini::parse("[Gameplay]\njudge_x=500 // comment\nnote_color=#E63C28\n\n[Other]\nx=1\n");
        assert_eq!(ini.f32("Gameplay", "judge_x", 0.0), 500.0);
        assert_eq!(ini.u32_hex("Gameplay", "note_color", 0), 0xFFE63C28); // 6-digit gains alpha
        assert_eq!(ini.f32("Gameplay", "missing", 7.0), 7.0);
        assert_eq!(ini.get("Other", "x"), Some("1"));
    }

    #[test]
    fn higher_priority_overlay_replaces_only_its_keys() {
        let mut base = Ini::parse("[Gameplay]\na=1\nb=2\n");
        base.overlay(&Ini::parse("[Gameplay]\na=9\n[TjaPocket]\nx=3\n"));
        assert_eq!(base.get("Gameplay", "a"), Some("9"));
        assert_eq!(base.get("Gameplay", "b"), Some("2"));
        assert_eq!(base.get("TjaPocket", "x"), Some("3"));
    }
}
