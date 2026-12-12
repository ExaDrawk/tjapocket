use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tja_audio::DecodedAudio;

const EXTENSIONS: [&str; 6] = ["ogg", "wav", "mp3", "flac", "m4a", "aac"];

/// TextureLoader.LoadCharacterVoices: the selected character owns these
/// voices. Older skins keep their original skin-level fallback paths.
pub fn load_character_voice(
    root: &Path,
    group: &str,
    name: &str,
    sample_rate: u32,
) -> Option<Arc<DecodedAudio>> {
    let config = tja_skin::SkinConfig::load(root).ok()?;
    let character = config.character_directory(root);
    load_skin_audio(&character, &format!("Sounds/{group}/{name}"), sample_rate)
}

pub fn load_stage_sound(
    root: &Path,
    relative: &str,
    sample_rate: u32,
) -> Option<Arc<DecodedAudio>> {
    let character = match relative {
        "Sounds/SongSelect" => Some(("Menu", "SongSelect")),
        "Sounds/SongDecide" => Some(("Menu", "SongDecide")),
        "Sounds/DiffSelect" => Some(("Menu", "DiffSelect")),
        "Sounds/Failed" => Some(("Clear", "Failed")),
        "Sounds/Clear" => Some(("Clear", "Clear")),
        "Sounds/FullCombo" => Some(("Clear", "FullCombo")),
        "Sounds/AllPerfect" => Some(("Clear", "AllPerfect")),
        "Sounds/ResultScreen/Donchan_Clear" => Some(("Result", "ClearSuccess")),
        "Sounds/ResultScreen/Donchan_Miss" => Some(("Result", "ClearFailed")),
        "Sounds/ResultScreen/BestScore" => Some(("Result", "BestScore")),
        _ => None,
    };
    character
        .and_then(|(group, name)| load_character_voice(root, group, name, sample_rate))
        .or_else(|| load_skin_audio(root, relative, sample_rate))
}

pub fn load_skin_audio(root: &Path, relative: &str, sample_rate: u32) -> Option<Arc<DecodedAudio>> {
    let relative = Path::new(relative);
    let mut candidates = Vec::new();
    if relative.extension().is_some() {
        candidates.push(relative.to_path_buf());
    } else {
        candidates.extend(EXTENSIONS.iter().map(|extension| {
            let mut path = relative.to_path_buf();
            path.set_extension(extension);
            path
        }));
    }
    candidates.into_iter().find_map(|path| {
        resolve_skin_file(root, &path).and_then(|path| load_audio_file(&path, sample_rate))
    })
}

pub fn load_audio_file(path: &Path, sample_rate: u32) -> Option<Arc<DecodedAudio>> {
    let bytes = std::fs::read(path).ok()?;
    match tja_audio::decode_owned_audio(bytes) {
        Ok(audio) => Some(Arc::new(if sample_rate > 0 {
            audio.resampled_to(sample_rate)
        } else {
            audio
        })),
        Err(error) => {
            eprintln!("TjaSkinAudio decode {}: {error}", path.display());
            None
        }
    }
}

/// OpenTaiko character voices take precedence over legacy 1P skin voices.
/// Decode before playback; the audio callback only looks up an Arc by count.
pub fn load_combo_voices(
    root: &Path,
    sample_rate: u32,
    max_combo: usize,
) -> std::collections::BTreeMap<i64, Arc<DecodedAudio>> {
    let mut voices = std::collections::BTreeMap::new();
    let config = tja_skin::SkinConfig::load(root).ok();
    let character = config
        .as_ref()
        .map(|config| config.character_directory(root));
    let legacy = config.as_ref().and_then(|config| {
        resolve_skin_path(
            &config.character_skin_directory(root),
            Path::new("Sounds/Combo_1P"),
        )
    });
    let directories = character
        .into_iter()
        .map(|path| path.join("Sounds/Combo"))
        .chain(legacy)
        .chain(resolve_skin_path(root, Path::new("Sounds/Combo_1P")));
    for directory in directories {
        let Ok(entries) = std::fs::read_dir(directory) else {
            continue;
        };
        let mut paths: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .collect();
        paths.sort();
        for path in paths {
            let Some(count) = path
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<i64>().ok())
            else {
                continue;
            };
            if count <= 0
                || count as usize > max_combo
                || voices.contains_key(&count)
                || !path
                    .extension()
                    .is_some_and(|s| EXTENSIONS.iter().any(|ext| s.eq_ignore_ascii_case(ext)))
            {
                continue;
            }
            if let Some(audio) = load_audio_file(&path, sample_rate) {
                voices.insert(count, audio);
            }
        }
    }
    eprintln!(
        "TjaComboVoice loaded={} skin={}",
        voices.len(),
        root.display()
    );
    voices
}

pub fn resolve_skin_file(root: &Path, relative: &Path) -> Option<PathBuf> {
    let resolved = resolve_skin_path(root, relative)?;
    resolved.is_file().then_some(resolved)
}

fn resolve_skin_path(root: &Path, relative: &Path) -> Option<PathBuf> {
    if relative
        .components()
        .any(|component| !matches!(component, Component::Normal(_)))
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let mut current = root.clone();
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return None;
        };
        let exact = current.join(name);
        current = if exact.exists() {
            exact
        } else {
            std::fs::read_dir(&current)
                .ok()?
                .filter_map(Result::ok)
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .eq_ignore_ascii_case(&name.to_string_lossy())
                })?
                .path()
        };
    }
    let resolved = current.canonicalize().ok()?;
    resolved.starts_with(root).then_some(resolved)
}

pub fn load_hit_sound(root: &Path, name: &str, sample_rate: u32) -> Option<Arc<DecodedAudio>> {
    if let Some(global) = tja_skin::SkinConfig::load(root)
        .ok()
        .and_then(|config| config.global_directory(root, "HitSounds"))
    {
        if let Some(audio) = load_skin_audio(&global, name, sample_rate) {
            return Some(audio);
        }
    }
    if let Some(audio) = load_skin_audio(root, &format!("Sounds/Taiko/{name}"), sample_rate) {
        return Some(audio);
    }
    if let Some(sets) = resolve_skin_path(root, Path::new("Global/HitSounds")) {
        if let Ok(entries) = std::fs::read_dir(&sets) {
            let mut directories: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .filter(|entry| {
                    entry.path().is_dir()
                        && !entry
                            .file_name()
                            .to_string_lossy()
                            .eq_ignore_ascii_case("_fallback")
                })
                .map(|entry| entry.path())
                .collect();
            directories.sort_by_key(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_lowercase())
            });
            if let Some(audio) = directories.iter().find_map(|directory| {
                let relative = directory.strip_prefix(root).ok()?.join(name);
                load_skin_audio(root, relative.to_str()?, sample_rate)
            }) {
                return Some(audio);
            }
        }
    }
    load_skin_audio(
        root,
        &format!("Global/HitSounds/_fallback/{name}"),
        sample_rate,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn skin_paths_are_case_insensitive_and_cannot_escape_the_skin() {
        let root = std::env::temp_dir().join(format!(
            "tja-skin-audio-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(root.join("Sounds/BGM")).unwrap();
        let file = root.join("Sounds/BGM/Result.ogg");
        std::fs::write(&file, b"asset").unwrap();
        assert_eq!(
            resolve_skin_file(&root, Path::new("sounds/bgm/result.OGG")),
            Some(file.canonicalize().unwrap())
        );
        assert!(resolve_skin_file(&root, Path::new("../outside.ogg")).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod character_voice_tests {
    use super::*;
    fn wav(path: &Path, sample: i16) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut bytes = b"RIFF".to_vec();
        bytes.extend(40u32.to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(48000u32.to_le_bytes());
        bytes.extend(96000u32.to_le_bytes());
        bytes.extend(2u16.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(4u32.to_le_bytes());
        bytes.extend(sample.to_le_bytes());
        bytes.extend(sample.to_le_bytes());
        std::fs::write(path, bytes).unwrap();
    }
    #[test]
    fn selected_other_skin_hit_sound_decodes_instead_of_current_skin() {
        let root = std::env::temp_dir().join(format!("shared-hit-audio-{}", std::process::id()));
        for (name, sample) in [("A", 8192), ("B", 16384)] {
            let skin = root.join("System").join(name);
            std::fs::create_dir_all(&skin).unwrap();
            std::fs::write(skin.join("SkinConfig.ini"), "Resolution=1280,720").unwrap();
            wav(&skin.join("Sounds/Taiko/dong.wav"), sample);
        }
        std::fs::write(
            root.join(".tjapocket-content.ini"),
            "HitSounds=@content/System/B/Sounds/Taiko\n",
        )
        .unwrap();
        let audio = load_hit_sound(&root.join("System/A"), "dong", 48000).unwrap();
        assert!((audio.samples[0] - 0.5).abs() < 0.0001);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn selected_character_menu_clear_result_voices_override_skin_audio() {
        let root = std::env::temp_dir().join(format!("tja-char-voices-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("SkinConfig.ini"), "Resolution=1280,720").unwrap();
        let cases = [
            ("Menu/SongDecide", "Sounds/SongDecide"),
            ("Clear/AllPerfect", "Sounds/AllPerfect"),
            ("Result/ClearSuccess", "Sounds/ResultScreen/Donchan_Clear"),
            ("Result/BestScore", "Sounds/ResultScreen/BestScore"),
        ];
        for (character, legacy) in cases {
            let character_path =
                root.join(format!("Graphics/11_Characters/0/Sounds/{character}.wav"));
            wav(&character_path, 8192);
            wav(&root.join(format!("{legacy}.wav")), 16384);
            let voice = load_stage_sound(&root, legacy, 48000).unwrap();
            assert!((voice.samples[0] - 0.25).abs() < 0.0001);
            std::fs::remove_file(character_path).unwrap();
            assert!(
                (load_stage_sound(&root, legacy, 48000).unwrap().samples[0] - 0.5).abs() < 0.0001
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
