//! Tiny INI reader for TjaPocket layout config (PLAN #6: coordinates
//! live in config files, never in code). Accepts `key=value` inside
//! `[section]` blocks, `//` comments, and OpenTaiko-style absolute pixel
//! values in the skin resolution space.

use std::collections::HashMap;

#[derive(Debug, Default)]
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
                sections.entry(current.clone()).or_default().insert(key, value);
            }
        }
        Ini { sections }
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.sections.get(section)?.get(key).map(|s| s.as_str())
    }

    pub fn f32(&self, section: &str, key: &str, default: f32) -> f32 {
        self.get(section, key).and_then(|v| v.parse().ok()).unwrap_or(default)
    }

    /// Hex colour. 6-digit values (#RRGGBB) gain the opaque alpha byte; 8-digit
    /// values (#AARRGGBB) are taken as-is. OpenTaiko configs use 6 digits.
    pub fn u32_hex(&self, section: &str, key: &str, default: u32) -> u32 {
        self.get(section, key)
            .and_then(|v| {
                let v = v.trim().trim_start_matches('#');
                match v.len() {
                    6 => u32::from_str_radix(v, 16).ok().map(|rgb| 0xFF00_0000 | rgb),
                    8 => u32::from_str_radix(v, 16).ok(),
                    _ => None,
                }
            })
            .unwrap_or(default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sections_comments_and_hex() {
        let ini = Ini::parse("[Gameplay]\njudge_x=500 // comment\nnote_color=#E63C28\n\n[Other]\nx=1\n");
        assert_eq!(ini.f32("Gameplay", "judge_x", 0.0), 500.0);
        assert_eq!(ini.u32_hex("Gameplay", "note_color", 0), 0xFFE63C28); // 6-digit gains alpha
        assert_eq!(ini.f32("Gameplay", "missing", 7.0), 7.0);
        assert_eq!(ini.get("Other", "x"), Some("1"));
    }
}
