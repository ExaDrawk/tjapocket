//! OpenTaiko SkinConfig.ini parser: flat `key=value` lines, `;` comments,
//! comma-separated multi-values, `Resolution=w,h` and recursive
//! `#include filename` from the skin directory (PLAN #5).

use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SkinFormat {
    #[default]
    Current,
    OpenTaiko05,
}

#[derive(Debug, Default)]
pub struct SkinConfig {
    values: HashMap<String, String>,
    includes: Vec<String>,
}

impl SkinConfig {
    /// Load SkinConfig.ini from `dir`, following `#include` directives.
    pub fn load(dir: &Path) -> Result<SkinConfig, String> {
        let mut config = SkinConfig::default();
        config.include_file(dir, "SkinConfig.ini", 0)?;
        Ok(config)
    }

    fn include_file(&mut self, dir: &Path, name: &str, depth: u32) -> Result<(), String> {
        if depth > 8 {
            return Err("SkinConfig #include depth exceeded".into());
        }
        let path = dir.join(name);
        let root = dir.canonicalize().map_err(|e| format!("skin root: {e}"))?;
        let resolved = path
            .canonicalize()
            .map_err(|e| format!("skin {}: {e}", path.display()))?;
        if !resolved.starts_with(&root) {
            return Err("SkinConfig include escapes skin root".into());
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("skin {}: {e}", path.display()))?;
        // Skin INIs are frequently Shift_JIS (Japanese comments/labels).
        let text = tja_core::decode(&bytes);
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with(';') {
                continue;
            }
            if let Some(target) = line.strip_prefix("#include") {
                let target = target.trim();
                if !target.is_empty() {
                    self.include_file(dir, target, depth + 1)?;
                }
                continue;
            }
            if let Some(eq) = line.find('=') {
                let key = line[..eq].trim().to_string();
                let value = line[eq + 1..].trim().to_string();
                self.values.insert(key, value);
            }
        }
        self.includes.push(name.to_string());
        Ok(())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(|s| s.as_str())
    }

    pub fn format(&self) -> SkinFormat {
        match self.get("TjaPocket_SkinFormat") {
            Some("opentaiko-0.5") => SkinFormat::OpenTaiko05,
            _ => SkinFormat::Current,
        }
    }

    /// Canonical sheets can be repacked for current OpenTaiko while the legacy
    /// renderer keeps the original state layout and full-gauge soul blink.
    pub fn result_asset_path(&self, dir: &Path, name: &str) -> std::path::PathBuf {
        if self.format() == SkinFormat::OpenTaiko05 {
            let original = dir.join("Original/Graphics/6_Result").join(name);
            if original.is_file() {
                return original;
            }
        }
        dir.join("Graphics/6_Result").join(name)
    }

    /// First value of a comma list as i32 (OpenTaiko per-player columns).
    pub fn int2(&self, key: &str, default: i32) -> i32 {
        self.get(key)
            .and_then(|v| v.split(',').next())
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(default)
    }

    /// `key=a,b` → (a, b) with fallbacks.
    pub fn size2(&self, key: &str, default: (u32, u32)) -> (u32, u32) {
        match self.get(key) {
            Some(v) => {
                let parts: Vec<&str> = v.split(',').collect();
                let a = parts
                    .first()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(default.0);
                let b = parts
                    .get(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(a);
                (a, b)
            }
            None => default,
        }
    }

    /// Immutable copy of all parsed values for downstream loaders.
    pub fn values_snapshot(&self) -> HashMap<String, String> {
        self.values.clone()
    }

    /// `key=x,y,w,h` → (x, y, w, h).
    pub fn rect4(&self, key: &str, default: (u32, u32, u32, u32)) -> (u32, u32, u32, u32) {
        match self.get(key) {
            Some(v) => {
                let parts: Vec<u32> = v
                    .split(',')
                    .map(|s| s.trim().parse().unwrap_or(0))
                    .collect();
                if parts.len() == 4 {
                    (parts[0], parts[1], parts[2], parts[3])
                } else {
                    default
                }
            }
            None => default,
        }
    }

    /// `Resolution=1920,1080` → (1920.0, 1080.0).
    pub fn resolution(&self) -> (f32, f32) {
        match self.get("Resolution") {
            Some(v) => {
                let parts: Vec<&str> = v.split(',').collect();
                let w = parts
                    .first()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(1920.0);
                let h = parts
                    .get(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(1080.0);
                (w, h)
            }
            None => (1920.0, 1080.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_includes_comments_and_lists() {
        let dir = std::env::temp_dir().join(format!("tjaskin_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("SkinConfig.ini"),
            "; comment\nName=Test\nResolution=1920,1080\n#include Game.ini\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Game.ini"),
            "Game_Notes_Size=195,195\nGame_Notes_Interval=960\n",
        )
        .unwrap();

        let config = SkinConfig::load(&dir).unwrap();
        assert_eq!(config.get("Name"), Some("Test"));
        assert_eq!(config.resolution(), (1920.0, 1080.0));
        assert_eq!(config.size2("Game_Notes_Size", (0, 0)), (195, 195));
        assert_eq!(config.int2("Game_Notes_Interval", 0), 960);
    }

    #[test]
    fn missing_root_reports_error() {
        assert!(SkinConfig::load(Path::new("/nonexistent-skin-dir-xyz")).is_err());
    }

    #[test]
    fn include_cannot_read_outside_the_skin() {
        let parent = std::env::temp_dir().join(format!("skin-containment-{}", std::process::id()));
        let dir = parent.join("skin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(parent.join("outside.ini"), "Secret=not-a-skin\n").unwrap();
        std::fs::write(dir.join("SkinConfig.ini"), "#include ../outside.ini\n").unwrap();
        assert!(SkinConfig::load(&dir)
            .unwrap_err()
            .contains("escapes skin root"));
        std::fs::remove_dir_all(parent).unwrap();
    }
}
