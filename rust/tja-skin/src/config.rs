//! OpenTaiko SkinConfig.ini parser: flat `key=value` lines, `;` comments,
//! comma-separated multi-values, `Resolution=w,h` and recursive
//! `#include filename` from the skin directory.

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
        // CSkin's 1280x720 defaults must not depend on a particular skin's
        // adapter. Read before user includes so explicit values always win.
        config.values.extend(
            include_str!("opentaiko_game_defaults.ini")
                .lines()
                .filter(|line| !line.starts_with(';'))
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.trim().to_owned(), value.trim().to_owned())),
        );
        config.include_file(dir, "SkinConfig.ini", 0)?;
        if config.get("TjaPocket_SkinFormat").is_none()
            && dir.join("Graphics/5_Game/1_Chara").is_dir()
        {
            config
                .values
                .insert("TjaPocket_SkinFormat".into(), "opentaiko-0.5".into());
        }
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

    /// Optional skin-wide text palette; absent keys retain each stage's defaults.
    pub fn text_colors(&self, defaults: (u32, u32)) -> (u32, u32) {
        let color = |key, fallback| {
            self.get(key)
                .and_then(tja_render::ini::parse_hex_color)
                .unwrap_or(fallback)
        };
        (
            color("Text_ForeColor", defaults.0),
            color("Text_BackColor", defaults.1),
        )
    }

    pub fn text_outline_scale(&self) -> f32 {
        self.get("Text_OutlineScale")
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| v.is_finite() && (0.0..=4.0).contains(v))
            .unwrap_or(1.0)
    }

    pub fn format(&self) -> SkinFormat {
        match self.get("TjaPocket_SkinFormat") {
            Some("opentaiko-0.5") => SkinFormat::OpenTaiko05,
            _ => SkinFormat::Current,
        }
    }

    /// Original legacy layout takes precedence over a copied compatibility tree.
    pub fn character_relative_directory(&self, dir: &Path) -> String {
        if let Some(asset) = self.selected_content_asset(dir, "Characters") {
            let system = dir.parent().and_then(|path| path.canonicalize().ok());
            if let Some(relative) = system
                .as_ref()
                .and_then(|system| asset.strip_prefix(system).ok())
            {
                return format!("../{}", relative.to_string_lossy().replace('\\', "/"));
            }
        }
        if let Some(directory) = self.global_directory(dir, "Characters") {
            return format!(
                "../../Global/Characters/{}",
                directory.file_name().unwrap().to_string_lossy()
            );
        }
        if self.format() == SkinFormat::OpenTaiko05 && dir.join("Graphics/5_Game/1_Chara").is_dir()
        {
            "Graphics/5_Game/1_Chara".into()
        } else {
            "Graphics/11_Characters/0".into()
        }
    }

    /// Resolve a qualified asset only inside a real System skin and a supported layout.
    pub fn selected_content_asset(&self, dir: &Path, kind: &str) -> Option<std::path::PathBuf> {
        let system = dir.parent()?;
        if system.file_name()? != "System" {
            return None;
        }
        let content = system.parent()?;
        let values = crate::read_kv_ini(&content.join(".tjapocket-content.ini"));
        let selected = values.get(kind)?;
        let relative = if let Some(relative) = selected.strip_prefix("@content/System/") {
            relative.to_owned()
        } else if kind == "Characters" {
            format!(
                "{}/{}",
                dir.file_name()?.to_str()?,
                selected.strip_prefix("@skin/")?
            )
        } else {
            return None;
        };
        let parts = relative.split('/').collect::<Vec<_>>();
        if parts.iter().any(|part| {
            part.is_empty()
                || matches!(*part, "." | "..")
                || part.contains(['\\', ':', '\n', '\r', '='])
        }) {
            return None;
        }
        let skin = system.join(parts[0]);
        let system = system.canonicalize().ok()?;
        let skin = skin.canonicalize().ok()?;
        if skin.parent()? != system || !skin.join("SkinConfig.ini").is_file() {
            return None;
        }
        let tail = parts[1..].join("/");
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        let valid = match kind {
            "Characters" => {
                tail == "Graphics/5_Game/1_Chara"
                    || tail
                        .strip_prefix("Graphics/11_Characters/")
                        .is_some_and(digits)
            }
            "PuchiChara" => {
                tail.strip_prefix("Graphics/5_Game/18_PuchiChara/")
                    .and_then(|s| s.strip_suffix(".png"))
                    .is_some_and(digits)
                    || (parts.len() == 4 && parts[1] == "Global" && parts[2] == "PuchiChara")
            }
            _ => false,
        };
        if !valid {
            return None;
        }
        let asset = skin.join(tail).canonicalize().ok()?;
        if !asset.starts_with(&skin) {
            return None;
        }
        let exists = if kind == "Characters" {
            asset.is_dir()
                && (asset.join("Normal/0.png").is_file() || asset.join("CharaConfig.txt").is_file())
        } else {
            asset.is_file() || asset.join("Chara.png").is_file()
        };
        exists.then_some(asset)
    }

    pub(crate) fn character_format(&self, dir: &Path) -> SkinFormat {
        if self
            .character_directory(dir)
            .ends_with("Graphics/5_Game/1_Chara")
        {
            SkinFormat::OpenTaiko05
        } else {
            SkinFormat::Current
        }
    }

    pub fn character_skin_directory(&self, dir: &Path) -> std::path::PathBuf {
        self.selected_content_asset(dir, "Characters")
            .and_then(|path| {
                path.ancestors()
                    .find(|p| p.join("SkinConfig.ini").is_file())
                    .map(Path::to_owned)
            })
            .unwrap_or_else(|| dir.to_owned())
    }

    /// Global assets belong to the content root, independently of the selected skin.
    pub fn global_directory(&self, dir: &Path, kind: &str) -> Option<std::path::PathBuf> {
        if !matches!(kind, "Characters" | "PuchiChara" | "HitSounds") {
            return None;
        }
        if kind == "HitSounds" {
            let root = dir.parent()?.parent()?;
            let selected = crate::read_kv_ini(&root.join(".tjapocket-content.ini"))
                .get(kind)
                .cloned();
            let entries = crate::play_options::hit_sound_entries(dir);
            let own = dir.canonicalize().ok();
            return entries
                .iter()
                .find(|e| Some(&e.id) == selected.as_ref())
                .or_else(|| {
                    entries
                        .iter()
                        .find(|e| own.as_ref().is_some_and(|own| e.directory.starts_with(own)))
                })
                .or_else(|| entries.iter().find(|e| !e.id.starts_with("@content/")))
                .or_else(|| entries.first())
                .map(|e| e.directory.clone());
        }
        if self.selected_content_asset(dir, kind).is_some() {
            return None;
        }
        let system = dir.parent()?;
        if system.file_name()? != "System" {
            return None;
        }
        let root = system.parent()?;
        let parent = root.join("Global").join(kind).canonicalize().ok()?;
        let values = crate::read_kv_ini(&root.join(".tjapocket-content.ini"));
        let folder_policy = std::fs::read_to_string(parent.join(".tjapocket-folders")).ok();
        let mut choices = std::fs::read_dir(&parent)
            .ok()?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_dir()
                    && tja_core::content_folder_enabled(
                        folder_policy.as_deref(),
                        &path.file_name().unwrap().to_string_lossy(),
                    )
                    && path
                        .canonicalize()
                        .ok()
                        .and_then(|p| p.parent().map(Path::to_owned))
                        == Some(parent.clone())
                    && (path
                        .join(match kind {
                            "Characters" => "CharaConfig.txt",
                            "HitSounds" => "HitSounds.json",
                            _ => "PuchiConfig.txt",
                        })
                        .is_file()
                        || path.join("Metadata.json").is_file())
            })
            .collect::<Vec<_>>();
        choices.sort();
        if let Some(selected) = values.get(kind) {
            if let Some(path) = choices.iter().find(|path| {
                path.file_name()
                    .is_some_and(|name| name == selected.as_str())
            }) {
                return Some(path.clone());
            }
        }
        choices
            .iter()
            .find(|path| {
                path.join(match kind {
                    "Characters" => "Normal/0.png",
                    "HitSounds" => "dong.wav",
                    _ => "Chara.png",
                })
                .is_file()
            })
            .cloned()
            .or_else(|| choices.into_iter().next())
    }

    pub fn character_directory(&self, dir: &Path) -> std::path::PathBuf {
        dir.join(self.character_relative_directory(dir))
    }

    /// Legacy actors read global SkinConfig values; current actors read the
    /// selected character's CharaConfig. Keep this contract common to stages.
    pub(crate) fn character_values(&self, dir: &Path) -> HashMap<String, String> {
        let mut values = crate::read_kv_ini(&self.character_directory(dir).join("CharaConfig.txt"));
        if self.character_format(dir) == SkinFormat::OpenTaiko05 {
            let source = self.character_skin_directory(dir);
            let source_config = if source == dir {
                None
            } else {
                Self::load(&source).ok()
            };
            let source_config = source_config.as_ref().unwrap_or(self);
            values.extend(source_config.values_snapshot());
            let (w, h) = source_config.resolution();
            values
                .entry("Chara_Resolution".into())
                .or_insert_with(|| format!("{w},{h}"));
        }
        values
    }

    /// CSkin.ReferencePoint: Center=0, Left=1, Right=2.
    pub fn reference_anchor(&self, key: &str) -> f32 {
        match self.int2(key, 0) {
            1 => 0.0,
            2 => 1.0,
            _ => 0.5,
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

    /// `Resolution=w,h`; OpenTaiko's default is 1280x720.
    pub fn resolution(&self) -> (f32, f32) {
        match self.get("Resolution") {
            Some(v) => {
                let parts: Vec<&str> = v.split(',').collect();
                let w = parts
                    .first()
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(1280.0);
                let h = parts
                    .get(1)
                    .and_then(|s| s.trim().parse().ok())
                    .unwrap_or(720.0);
                (w, h)
            }
            None => (1280.0, 720.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_skin_character_overrides_global_and_keeps_its_format() {
        let root = std::env::temp_dir().join(format!("skin-content-{}", std::process::id()));
        let skin = root.join("System/Nijiiro");
        let legacy = skin.join("Graphics/5_Game/1_Chara");
        let modern = skin.join("Graphics/11_Characters/1");
        let global = root.join("Global/Characters/A");
        for path in [&legacy, &modern, &global] {
            std::fs::create_dir_all(path.join("Normal")).unwrap();
            std::fs::write(path.join("Normal/0.png"), "fixture").unwrap();
            std::fs::write(path.join("CharaConfig.txt"), "Game_Chara_Beat_Normal=7\n").unwrap();
        }
        std::fs::write(skin.join("SkinConfig.ini"), "Game_Chara_Beat_Normal=3\n").unwrap();
        let other = root.join("System/Other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("SkinConfig.ini"), "Resolution=1920,1080\n").unwrap();
        std::fs::write(
            root.join(".tjapocket-content.ini"),
            "Characters=@content/System/Nijiiro/Graphics/5_Game/1_Chara\n",
        )
        .unwrap();
        let other_config = SkinConfig::load(&other).unwrap();
        assert_eq!(
            other_config
                .character_directory(&other)
                .canonicalize()
                .unwrap(),
            legacy.canonicalize().unwrap()
        );
        assert_eq!(
            other_config
                .character_skin_directory(&other)
                .canonicalize()
                .unwrap(),
            skin.canonicalize().unwrap()
        );
        assert_eq!(
            other_config.character_values(&other)["Game_Chara_Beat_Normal"],
            "3"
        );
        let config = SkinConfig::load(&skin).unwrap();
        for (value, directory, format, beat) in [
            (
                "@skin/Graphics/5_Game/1_Chara",
                &legacy,
                SkinFormat::OpenTaiko05,
                "3",
            ),
            (
                "@skin/Graphics/11_Characters/1",
                &modern,
                SkinFormat::Current,
                "7",
            ),
            ("@skin/../../outside", &global, SkinFormat::Current, "7"),
            (
                "@skin/Graphics/11_Characters/99",
                &global,
                SkinFormat::Current,
                "7",
            ),
            ("A", &global, SkinFormat::Current, "7"),
        ] {
            std::fs::write(
                root.join(".tjapocket-content.ini"),
                format!("Characters={value}\n"),
            )
            .unwrap();
            assert_eq!(
                config.character_directory(&skin).canonicalize().unwrap(),
                directory.canonicalize().unwrap()
            );
            assert_eq!(config.character_format(&skin), format);
            assert_eq!(
                config.character_values(&skin)["Game_Chara_Beat_Normal"],
                beat
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn global_selection_is_shared_by_skins_and_cannot_escape_its_root() {
        let root = std::env::temp_dir().join(format!("global-content-{}", std::process::id()));
        let skin = root.join("System/Custom Skin");
        let chara = root.join("Global/Characters/My Character");
        std::fs::create_dir_all(skin.join("Graphics/5_Game/1_Chara")).unwrap();
        std::fs::create_dir_all(chara.join("Normal")).unwrap();
        std::fs::create_dir_all(root.join("Global/Characters/None")).unwrap();
        std::fs::write(root.join("Global/Characters/None/Metadata.json"), "{}").unwrap();
        std::fs::write(chara.join("Normal/0.png"), "fixture").unwrap();
        std::fs::write(
            chara.join("CharaConfig.txt"),
            "Chara_Resolution=1920,1080\nGame_Chara_Beat_Normal=3\n",
        )
        .unwrap();
        std::fs::write(
            skin.join("SkinConfig.ini"),
            "Resolution=1280,720\nGame_Chara_Beat_Normal=1\n",
        )
        .unwrap();
        let config = SkinConfig::load(&skin).unwrap();
        std::fs::write(
            root.join(".tjapocket-content.ini"),
            "Characters=My Character\n",
        )
        .unwrap();
        assert_eq!(
            config.character_directory(&skin).canonicalize().unwrap(),
            chara.canonicalize().unwrap()
        );
        assert_eq!(
            config
                .character_values(&skin)
                .get("Game_Chara_Beat_Normal")
                .unwrap(),
            "3"
        );
        std::fs::write(root.join(".tjapocket-content.ini"), "Characters=None\n").unwrap();
        assert!(config.character_directory(&skin).ends_with("None"));
        std::fs::write(
            root.join(".tjapocket-content.ini"),
            "Characters=../../outside\n",
        )
        .unwrap();
        assert_eq!(
            config.character_directory(&skin).canonicalize().unwrap(),
            chara.canonicalize().unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn raw_legacy_skin_uses_original_character_tree_without_adapter_flags() {
        let dir = std::env::temp_dir().join(format!("legacy-layout-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Graphics/5_Game/1_Chara")).unwrap();
        std::fs::create_dir_all(dir.join("Graphics/11_Characters/0")).unwrap();
        std::fs::write(dir.join("SkinConfig.ini"), "Name=Original\n").unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        assert_eq!(config.format(), SkinFormat::OpenTaiko05);
        assert_eq!(
            config.character_directory(&dir),
            dir.join("Graphics/5_Game/1_Chara")
        );
        std::fs::write(
            dir.join("Graphics/5_Game/1_Chara/CharaConfig.txt"),
            "Game_Chara_Balloon_Timer=99\nChara_Resolution=320,180\n",
        )
        .unwrap();
        let values = config.character_values(&dir);
        assert_eq!(values.get("Game_Chara_Balloon_Timer").map(String::as_str), Some("28"),
            "legacy stages share the source SkinConfig default rather than copied character overrides");
        assert_eq!(
            values.get("Chara_Resolution").map(String::as_str),
            Some("320,180")
        );
        std::fs::write(dir.join("SkinConfig.ini"), "TjaPocket_SkinFormat=current\n").unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        assert_eq!(config.format(), SkinFormat::Current);
        assert_eq!(
            config.character_directory(&dir),
            dir.join("Graphics/11_Characters/0")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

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
    fn sparse_skin_uses_reference_geometry_and_preserves_explicit_overrides() {
        let dir = std::env::temp_dir().join(format!("reference-defaults-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("SkinConfig.ini"), "Game_Lane_X=987,654\n").unwrap();
        let config = SkinConfig::load(&dir).unwrap();
        assert_eq!(config.size2("Game_Notes_Size", (0, 0)), (130, 130));
        assert_eq!(config.int2("Game_Lane_X", 0), 987);
        assert_eq!(config.int2("Game_Lane_Y", 0), 192);
        assert_eq!(config.int2("Game_ScrollField_X", 0), 349);
        assert_eq!(config.int2("Gauge_Soul_X", 0), 1184);
        assert_eq!(config.int2("Game_Notes_Anime", 1), 0);
        std::fs::remove_dir_all(dir).unwrap();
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
