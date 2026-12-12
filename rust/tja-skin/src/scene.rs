//! Startup-only selection of DBSkinPreset regular scenes. Every renderer gets
//! the same resolved selection; no random choice or filesystem scan in draw().
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkinScene {
    pub has_preset: bool,
    pub up: Option<String>,
    pub down: Option<String>,
    pub dancer: Option<String>,
    pub footer: Option<String>,
    pub mob: Option<String>,
    pub runner: Option<String>,
    pub dan_up: Option<String>,
    pub dan_down: Option<String>,
    pub(crate) seed: u64,
}

fn child_name(value: &str) -> bool {
    !value.is_empty() && value != "." && value != ".." && !value.contains(['/', '\\', ':'])
}

impl SkinScene {
    pub fn load(root: &Path, requested: &[&str], seed: u64) -> Result<Self, String> {
        Self::load_with_fallback(root, requested, &[], seed)
    }

    pub fn load_for_chart(
        root: &Path,
        requested: &[&str],
        chart: &Path,
        seed: u64,
    ) -> Result<Self, String> {
        let fallback = chart
            .parent()
            .into_iter()
            .flat_map(Path::ancestors)
            .find_map(|directory| {
                let bytes = std::fs::read(directory.join("box.def")).ok()?;
                tja_core::decode(&bytes)
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .find(|(key, _)| key.trim().eq_ignore_ascii_case("#SCENEPRESET"))
                    .map(|(_, value)| {
                        value
                            .split(',')
                            .map(str::trim)
                            .map(str::to_owned)
                            .collect::<Vec<_>>()
                    })
            })
            .unwrap_or_default();
        let names = fallback.iter().map(String::as_str).collect::<Vec<_>>();
        Self::load_with_fallback(root, requested, &names, seed)
    }

    fn load_with_fallback(
        root: &Path,
        requested: &[&str],
        fallback: &[&str],
        seed: u64,
    ) -> Result<Self, String> {
        let path = root.join("Graphics/5_Game/5_Background/Presets.json");
        if !path.is_file() {
            return Ok(Self {
                seed,
                ..Self::default()
            });
        }
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let data: Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))
                .map_err(|e| format!("{}: {e}", path.display()))?;
        let empty_map = serde_json::Map::new();
        let empty_entry = Value::Object(serde_json::Map::new());
        let regular = data
            .get("Regular")
            .and_then(Value::as_object)
            .unwrap_or(&empty_map);
        if regular.is_empty()
            && data
                .get("Dan")
                .and_then(Value::as_object)
                .is_none_or(|dan| dan.is_empty())
        {
            return Ok(Self {
                seed,
                ..Self::default()
            });
        }
        let candidates = [requested, fallback]
            .into_iter()
            .map(|group| {
                group
                    .iter()
                    .filter_map(|key| regular.get(*key))
                    .collect::<Vec<_>>()
            })
            .find(|group| !group.is_empty())
            .unwrap_or_default();
        let entry = if !candidates.is_empty() {
            candidates[seed as usize % candidates.len()]
        } else if let Some(default) = regular.get("") {
            default
        } else if !regular.is_empty() {
            regular.values().nth(seed as usize % regular.len()).unwrap()
        } else {
            &empty_entry
        };
        let pick_from = |entry: &Value, key: &str, salt: u64| -> Result<Option<String>, String> {
            let Some(array) = entry.get(key).filter(|v| !v.is_null()) else {
                return Ok(None);
            };
            let array = array
                .as_array()
                .ok_or_else(|| format!("scene {key} must be an array"))?;
            if array.is_empty() {
                return Ok(None);
            };
            let name = array[((seed.wrapping_add(salt)) % array.len() as u64) as usize]
                .as_str()
                .ok_or_else(|| format!("scene {key} entry must be a name"))?;
            if !child_name(name) {
                return Err(format!("invalid scene {key} asset name"));
            }
            Ok(Some(name.to_owned()))
        };
        let pick = |key: &str, salt: u64| pick_from(entry, key, salt);
        let resolve = |directory: &str, selected: Option<String>, enabled: bool, salt: u64| {
            if !enabled {
                return None;
            }
            let base = root.join("Graphics/5_Game").join(directory);
            if let Some(name) = selected.as_ref().filter(|name| base.join(name).is_dir()) {
                return Some(name.clone());
            }
            let mut names = std::fs::read_dir(&base)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .filter(|entry| entry.path().is_dir())
                .filter_map(|entry| entry.file_name().into_string().ok())
                .collect::<Vec<_>>();
            names.sort();
            if names.is_empty() {
                selected
            } else {
                Some(names[(seed.wrapping_add(salt) % names.len() as u64) as usize].clone())
            }
        };
        let up = resolve("5_Background/Normal/Up", pick("UP", 0)?, true, 0);
        let down = resolve("5_Background/Normal/Down", pick("DOWN", 1)?, true, 1);
        let dancer = pick("DANCER", 2)?;
        let dancer = resolve("2_Dancer", dancer.clone(), dancer.is_some(), 2);
        let mob = pick("MOB", 4)?;
        let mob = resolve("3_Mob", mob.clone(), mob.is_some(), 4);
        let runner = pick("RUNNER", 5)?;
        let runner = resolve("16_Runner", runner.clone(), runner.is_some(), 5);
        let mut footer = pick("FOOTER", 3)?;
        if entry.get("FOOTER").is_some_and(|value| !value.is_null()) {
            let base = root.join("Graphics/5_Game/8_Footer");
            if !footer
                .as_ref()
                .is_some_and(|name| base.join(format!("{name}.png")).is_file())
            {
                let mut names = std::fs::read_dir(base)
                    .into_iter()
                    .flatten()
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| {
                        path.extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    })
                    .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
                    .collect::<Vec<_>>();
                names.sort();
                if !names.is_empty() {
                    footer = Some(names[(seed % names.len() as u64) as usize].clone());
                }
            }
        }
        let dan_entry = data.get("Dan").and_then(Value::as_object).and_then(|dan| {
            [requested, fallback]
                .into_iter()
                .flat_map(|group| group.iter())
                .find_map(|key| dan.get(*key))
                .or_else(|| dan.get(""))
                // HScenePreset.cs:57-59: with no chart/box choice, 0.7 picks a
                // Dan scene at random. The seed makes the same pick reproducible.
                .or_else(|| {
                    (!dan.is_empty()).then(|| dan.values().nth(seed as usize % dan.len()).unwrap())
                })
        });
        let dan_up = dan_entry
            .map(|entry| pick_from(entry, "UP", 0))
            .transpose()?
            .flatten();
        let dan_down = dan_entry
            .map(|entry| pick_from(entry, "DOWN", 1))
            .transpose()?
            .flatten();
        Ok(Self {
            has_preset: true,
            up,
            down,
            dancer,
            footer,
            mob,
            runner,
            dan_up,
            dan_down,
            seed,
        })
    }

    pub fn asset(&self, root: &Path, directory: &str, set: Option<&str>, file: &str) -> PathBuf {
        root.join("Graphics/5_Game")
            .join(directory)
            .join(set.unwrap_or("0"))
            .join(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_priority_is_chart_then_box_then_default_and_selection_is_stable() {
        let root = std::env::temp_dir().join(format!("tja-preset-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Graphics/5_Game/5_Background")).unwrap();
        std::fs::create_dir_all(root.join("Songs/Box/Sub")).unwrap();
        std::fs::write(root.join("Graphics/5_Game/5_Background/Presets.json"),r#"{"Regular":{"":{"UP":["default"]},"song":{"UP":["a","b"],"DANCER":["Dashy"]},"box":{"UP":["box"]}}}"#).unwrap();
        std::fs::write(root.join("Songs/Box/box.def"), "#SCENEPRESET:box").unwrap();
        let chart = root.join("Songs/Box/Sub/chart.tja");
        let selected = SkinScene::load_for_chart(&root, &["missing", "song"], &chart, 17).unwrap();
        assert_eq!(selected.up.as_deref(), Some("b"));
        assert_eq!(selected.dancer.as_deref(), Some("Dashy"));
        assert_eq!(
            selected,
            SkinScene::load_for_chart(&root, &["missing", "song"], &chart, 17).unwrap()
        );
        assert_eq!(
            SkinScene::load_for_chart(&root, &["missing"], &chart, 0)
                .unwrap()
                .up
                .as_deref(),
            Some("box")
        );
        assert_eq!(
            SkinScene::load(&root, &["missing"], 0)
                .unwrap()
                .up
                .as_deref(),
            Some("default")
        );
        std::fs::write(
            root.join("Graphics/5_Game/5_Background/Presets.json"),
            r#"{"Regular":{"":{"UP":["../escape"]}}}"#,
        )
        .unwrap();
        assert!(SkinScene::load(&root, &[], 0).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn dan_presets_follow_chart_and_box_selection() {
        let root = std::env::temp_dir().join(format!("tja-dan-preset-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Graphics/5_Game/5_Background")).unwrap();
        std::fs::create_dir_all(root.join("Songs/Box")).unwrap();
        std::fs::write(
            root.join("Graphics/5_Game/5_Background/Presets.json"),
            r#"{"Regular":{"":{}},"Dan":{"Spring":{"UP":["Spring"]},"Winter":{"UP":["Winter"]}}}"#,
        )
        .unwrap();
        std::fs::write(root.join("Songs/Box/box.def"), "#SCENEPRESET:Winter").unwrap();
        let chart = root.join("Songs/Box/chart.tja");
        assert_eq!(
            SkinScene::load_for_chart(&root, &["Spring"], &chart, 0)
                .unwrap()
                .dan_up
                .as_deref(),
            Some("Spring")
        );
        assert_eq!(
            SkinScene::load_for_chart(&root, &[], &chart, 0)
                .unwrap()
                .dan_up
                .as_deref(),
            Some("Winter")
        );
        // No chart or box choice: like HScenePreset.cs:57-59, a Dan scene is still picked.
        let plain = root.join("Songs/Other/chart.tja");
        let picked = SkinScene::load_for_chart(&root, &[], &plain, 0).unwrap();
        assert!(picked.dan_up.is_some());
        assert_eq!(
            picked,
            SkinScene::load_for_chart(&root, &[], &plain, 0).unwrap()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
