//! Platform-neutral song library services.
//!
//! The Android/iOS shells own document pickers and persistent permissions;
//! this crate owns the part that must behave identically on every platform:
//! bounded chart discovery, metadata extraction, case-insensitive audio
//! resolution, incremental reuse, and search.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub mod score_store;

const DEFAULT_MAX_CHART_BYTES: u64 = 8 * 1024 * 1024;
const MAX_BOX_DEF_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FileStamp {
    pub size: u64,
    pub modified_ns: u128,
}

impl FileStamp {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        Ok(Self {
            size: metadata.len(),
            modified_ns,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CourseSummary {
    pub index: i32,
    pub label: String,
    /// The course's `.KEY:value` headers (see `TjaCourse::custom_commands`).
    pub custom_commands: std::collections::BTreeMap<String, String>,
    pub level: i32,
    /// The level as written with its decimals (OpenTaiko `LEVELtaikoDecimal`);
    /// `None` when the chart gives only the integer level.
    pub level_decimal: Option<f64>,
    pub is_dan: bool,
    pub is_tower: bool,
    pub rank_ceiling: i64,
    pub dan_songs: Vec<tja_core::DanSong>,
    /// OpenTaiko `DANTICK`: the danplate frame index for Dan charts.
    pub dan_tick: i32,
    /// OpenTaiko `DANTICKCOLOR`: the danplate tint.
    pub dan_tick_color: tja_core::DanTickColor,
    /// OpenTaiko `LIFE` header (`LuaSongChart.Life`); None when the chart has none.
    pub tower_lives: Option<i32>,
    /// OpenTaiko `TOWERTYPE` header (`LuaSongChart.TowerType`); None when the chart has none.
    pub tower_type: Option<String>,
    /// `nTotalFloor` (`LuaSongChart.TotalFloorCount`, CSongManager.cs:629-637); 0 outside tower courses.
    pub tower_floor_count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SongRecord {
    pub metadata: tja_core::model::SongMetadata,
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub title: String,
    pub subtitle: String,
    pub maker: String,
    /// `#DEMOSTART` in milliseconds (`ChartInfo.nDemoBGMOffset`), when the file gives one.
    pub demo_start_ms: Option<f64>,
    /// Song-select base/min/max BPM, computed once while parsing the chart.
    pub bpms: [i32; 3],
    pub genre: String,
    pub wave: Option<PathBuf>,
    pub preimage: Option<PathBuf>,
    pub courses: Vec<CourseSummary>,
}

/// Minimal OpenTaiko `box.def` presentation metadata used to preserve folders
/// in song selection. Charts remain indexed independently of their container.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoxRecord {
    pub font_color: Option<u32>,
    pub box_character: String,
    pub path: PathBuf,
    pub title: String,
    pub genre: String,
    pub background_type: Option<usize>,
    pub background_color: u32,
    pub bar_color: u32,
}

/// CSong管理: list genre prefers the immediate parent BOX; the panel prefers TJA GENRE.
pub fn resolve_song_genres<'a>(chart: &'a str, parent_box: Option<&'a str>) -> (&'a str, &'a str) {
    let parent = parent_box.filter(|genre| !genre.is_empty()).unwrap_or("");
    (
        if !parent.is_empty() { parent } else { chart },
        if !chart.is_empty() { chart } else { parent },
    )
}

impl SongRecord {
    pub fn chart_name(&self) -> &str {
        self.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
    }

    pub fn matches(&self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        [
            self.title.as_str(),
            self.subtitle.as_str(),
            self.genre.as_str(),
            self.chart_name(),
        ]
        .into_iter()
        .any(|value| value.to_lowercase().contains(&query))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScanFailure {
    pub path: PathBuf,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScanReport {
    pub records: Vec<SongRecord>,
    pub boxes: Vec<BoxRecord>,
    pub failures: Vec<ScanFailure>,
    pub visited_files: usize,
    pub reparsed_files: usize,
    pub reused_files: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ScanLimits {
    pub max_chart_bytes: u64,
    pub max_directories: usize,
    pub max_files: usize,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            max_chart_bytes: DEFAULT_MAX_CHART_BYTES,
            max_directories: 100_000,
            max_files: 1_000_000,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SongIndex {
    records: Vec<SongRecord>,
    boxes: Vec<BoxRecord>,
}

impl SongIndex {
    pub fn records(&self) -> &[SongRecord] {
        &self.records
    }

    pub fn boxes(&self) -> &[BoxRecord] {
        &self.boxes
    }

    pub fn search(&self, query: &str) -> Vec<&SongRecord> {
        let mut found: Vec<_> = self
            .records
            .iter()
            .filter(|song| song.matches(query))
            .collect();
        found.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        });
        found
    }

    pub fn scan(root: &Path) -> ScanReport {
        Self::scan_with_previous(root, None, ScanLimits::default())
    }

    pub fn scan_with_previous(
        root: &Path,
        previous: Option<&SongIndex>,
        limits: ScanLimits,
    ) -> ScanReport {
        let previous = previous
            .map(|index| {
                index
                    .records
                    .iter()
                    .map(|record| (record.path.clone(), record))
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        let mut report = ScanReport::default();
        let mut directories = vec![root.to_path_buf()];
        let folder_policy = fs::read_to_string(root.join(".tjapocket-folders")).ok();
        let mut seen_directories = 0usize;

        while let Some(directory) = directories.pop() {
            seen_directories += 1;
            if seen_directories > limits.max_directories {
                report.failures.push(ScanFailure {
                    path: directory,
                    reason: "directory scan limit exceeded".into(),
                });
                break;
            }
            let entries = match fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(error) => {
                    report.failures.push(ScanFailure {
                        path: directory,
                        reason: format!("cannot read directory: {error}"),
                    });
                    continue;
                }
            };
            for entry in entries {
                if report.visited_files >= limits.max_files {
                    report.failures.push(ScanFailure {
                        path: root.to_path_buf(),
                        reason: "file scan limit exceeded".into(),
                    });
                    directories.clear();
                    break;
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(error) => {
                        report.failures.push(ScanFailure {
                            path: directory.clone(),
                            reason: format!("cannot inspect entry: {error}"),
                        });
                        continue;
                    }
                };
                let path = entry.path();
                if directory == root
                    && !tja_core::content_folder_enabled(
                        folder_policy.as_deref(),
                        &entry.file_name().to_string_lossy(),
                    )
                {
                    continue;
                }
                let file_type = match entry.file_type() {
                    Ok(file_type) => file_type,
                    Err(error) => {
                        report.failures.push(ScanFailure {
                            path,
                            reason: format!("cannot inspect file type: {error}"),
                        });
                        continue;
                    }
                };
                if file_type.is_dir() {
                    // OpenTaiko metadata takes precedence; Daijiro folders migrate directly.
                    if let Some(box_def) = box_definition(&path) {
                        match parse_box_def(&box_def) {
                            Ok(box_record) => report.boxes.push(box_record),
                            Err(reason) => report.failures.push(ScanFailure {
                                path: box_def,
                                reason,
                            }),
                        }
                    }
                    directories.push(path);
                    continue;
                }
                report.visited_files += 1;
                if !file_type.is_file()
                    || !path
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| extension.eq_ignore_ascii_case("tja"))
                {
                    continue;
                }
                let stamp = match FileStamp::read(&path) {
                    Ok(stamp) => stamp,
                    Err(error) => {
                        report.failures.push(ScanFailure {
                            path,
                            reason: format!("cannot stat chart: {error}"),
                        });
                        continue;
                    }
                };
                if stamp.size > limits.max_chart_bytes {
                    report.failures.push(ScanFailure {
                        path,
                        reason: format!("chart exceeds {} bytes", limits.max_chart_bytes),
                    });
                    continue;
                }
                if let Some(cached) = previous.get(&path) {
                    if cached.stamp == stamp {
                        report.records.push((*cached).clone());
                        report.reused_files += 1;
                        continue;
                    }
                }
                match parse_record(root, &path, stamp, limits.max_chart_bytes) {
                    Ok(record) => {
                        report.records.push(record);
                        report.reparsed_files += 1;
                    }
                    Err(reason) => report.failures.push(ScanFailure { path, reason }),
                }
            }
        }
        report.records.sort_by(|a, b| a.path.cmp(&b.path));
        report.boxes.sort_by(|a, b| a.path.cmp(&b.path));
        report
    }

    pub fn replace_from_report(&mut self, report: ScanReport) -> ScanReport {
        self.records = report.records.clone();
        self.boxes = report.boxes.clone();
        report
    }
}

pub fn box_definition(directory: &Path) -> Option<PathBuf> {
    ["box.def", "genre.ini"]
        .into_iter()
        .map(|name| directory.join(name))
        .find(|path| path.is_file())
}

pub fn parse_box_def(path: &Path) -> Result<BoxRecord, String> {
    let size = fs::metadata(path)
        .map_err(|error| format!("cannot stat box.def: {error}"))?
        .len();
    if size > MAX_BOX_DEF_BYTES {
        return Err(format!("box.def exceeds {MAX_BOX_DEF_BYTES} bytes"));
    }
    let bytes = fs::read(path).map_err(|error| format!("cannot read box.def: {error}"))?;
    let text = tja_core::decode(&bytes);
    let mut title = None;
    let mut title_ja = None;
    let mut genre = String::new();
    let mut box_character = "0".to_owned();
    let mut background_type = None;
    let mut background_color = 0xFFFF_FFFF;
    let mut bar_color = 0xFFFF_FFFF;
    let mut font_color = None;
    let daijiro = path.file_name().and_then(|s| s.to_str()) == Some("genre.ini");
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        let Some((key, raw_value)) = line.split_once(if daijiro { '=' } else { ':' }) else {
            continue;
        };
        let key = key.trim().to_ascii_uppercase();
        let value = raw_value.trim().trim_end_matches(',').trim();
        match key.as_str() {
            "GENRENAME" if daijiro => {
                title = Some(value.to_string());
                genre = value.to_string();
            }
            "GENRECOLOR" if daijiro => {
                background_color = parse_box_color(value).ok_or("invalid GenreColor")?;
                bar_color = background_color;
            }
            "FONTCOLOR" if daijiro => {
                font_color = Some(parse_box_color(value).ok_or("invalid FontColor")?)
            }
            "#FONTCOLOR" => font_color = Some(parse_box_color(value).ok_or("invalid #FONTCOLOR")?),
            "#TITLE" => title = Some(value.to_string()),
            "#TITLEJA" => title_ja = Some(value.to_string()),
            "#GENRE" => genre = value.to_string(),
            "#BOXCHARA" => box_character = value.to_string(),
            "#BGTYPE" => background_type = value.parse::<usize>().ok(),
            "#BGCOLOR" => background_color = parse_box_color(value).unwrap_or(background_color),
            "#BOXCOLOR" => bar_color = parse_box_color(value).unwrap_or(bar_color),
            _ => {}
        }
    }
    let title = title_ja
        .or(title)
        .filter(|title| !title.is_empty())
        .or_else(|| path.parent()?.file_name()?.to_str().map(str::to_owned))
        .unwrap_or_else(|| "Folder".to_string());
    Ok(BoxRecord {
        font_color,
        box_character,
        path: path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf(),
        title,
        genre,
        background_type,
        background_color,
        bar_color,
    })
}

fn parse_box_color(value: &str) -> Option<u32> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    if digits.len() == 6 {
        u32::from_str_radix(digits, 16)
            .ok()
            .map(|rgb| 0xFF00_0000 | rgb)
    } else if digits.len() == 8 {
        u32::from_str_radix(digits, 16).ok()
    } else {
        None
    }
}

fn parse_record(
    root: &Path,
    path: &Path,
    stamp: FileStamp,
    max_bytes: u64,
) -> Result<SongRecord, String> {
    let bytes = fs::read(path).map_err(|error| format!("cannot read chart: {error}"))?;
    if bytes.len() as u64 > max_bytes {
        return Err(format!("chart exceeds {max_bytes} bytes"));
    }
    let text = tja_core::decode(&bytes);
    let song = tja_core::parse_with(
        &text,
        tja_core::ParseOptions::new(path.to_string_lossy().as_ref()),
    )
    .map_err(|error| error.to_string())?;
    let wave = song.wave.as_deref().and_then(|wave| {
        resolve_audio(root, path.parent().unwrap_or_else(|| Path::new(".")), wave)
    });
    let preimage = song.preimage.as_deref().and_then(|image| {
        let image = image.trim().trim_matches(['"', '\'']);
        let image = Path::new(image);
        let resolved = if image.is_absolute() {
            image.to_path_buf()
        } else {
            path.parent().unwrap_or_else(|| Path::new(".")).join(image)
        };
        resolved.is_file().then_some(resolved)
    });
    let bpms = song.select_bpms();
    Ok(SongRecord {
        metadata: song.metadata,
        path: path.to_path_buf(),
        stamp,
        title: song.title,
        subtitle: song.subtitle,
        maker: song.maker,
        demo_start_ms: song.demo_start_ms,
        bpms,
        genre: song.genre.unwrap_or_default(),
        wave,
        preimage,
        courses: song
            .courses
            .iter()
            .map(|course| CourseSummary {
                index: course.course.index,
                label: course.course.label.clone(),
                custom_commands: course.custom_commands.clone(),
                level: course.level,
                level_decimal: course.level_decimal,
                is_dan: course.course.is_dan(),
                is_tower: course.course.is_tower(),
                rank_ceiling: tja_core::ShinuchiScoreParameters::for_course(course).rank_ceiling,
                dan_songs: if course.course.is_dan() {
                    course.dan_songs.clone()
                } else {
                    Vec::new()
                },
                dan_tick: course.dan_tick,
                dan_tick_color: course.dan_tick_color,
                tower_lives: course.tower_lives,
                tower_type: course.tower_type.clone(),
                tower_floor_count: course.tower_floor_count(),
            })
            .collect(),
    })
}

pub fn resolve_audio(root: &Path, parent: &Path, raw: &str) -> Option<PathBuf> {
    let raw = raw.trim().trim_matches(['"', '\'']);
    if raw.is_empty() {
        return None;
    }
    let direct = parent.join(raw.replace('\\', "/"));
    if direct.is_file() {
        return Some(direct);
    }
    let wanted = Path::new(raw)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(raw)
        .to_lowercase();
    let Ok(entries) = fs::read_dir(parent) else {
        return None;
    };
    let found = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.to_lowercase() == wanted)
        });
    if found.is_some() {
        return found;
    }
    // Alternate TJA variants in a package can share the exact named audio in
    // an enclosing folder. Never search outside the indexed root or guess a song.
    if !raw.contains(['/', '\\']) && parent != root {
        if let Some(ancestor) = parent
            .parent()
            .filter(|ancestor| ancestor.starts_with(root))
        {
            return resolve_audio(root, ancestor, raw);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("tjapocket_library_{label}_{}", std::process::id()))
    }

    const CHART: &str =
        "TITLE:Library Test\nWAVE:music.ogg\nCOURSE:Oni\nLEVEL:7\n#START\n1111,\n#END\n";

    #[test]
    fn alternate_chart_resolves_exact_audio_only_inside_scan_root() {
        let root = temp_root("shared_variant");
        fs::create_dir_all(root.join("variant")).unwrap();
        fs::write(root.join("music.ogg"), b"audio").unwrap();
        fs::write(root.join("variant/song.tja"), CHART).unwrap();
        let report = SongIndex::scan(&root);
        assert_eq!(report.records[0].wave, Some(root.join("music.ogg")));
        assert_eq!(SongIndex::scan(&root.join("variant")).records[0].wave, None);
        fs::write(
            root.join("variant/song.tja"),
            CHART.replace("music.ogg", "different.ogg"),
        )
        .unwrap();
        assert_eq!(SongIndex::scan(&root).records[0].wave, None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn bpm_ranges_survive_incremental_reuse_and_refresh_when_the_chart_changes() {
        let root = temp_root("bpm_range");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("song.tja");
        let chart = "TITLE:BPM Test\nBPM:120.9\nCOURSE:Oni\n#START\n\
                     #BPMCHANGE 90.7\n0,\n#BPMCHANGE 150.9\n#END\n";
        fs::write(&path, chart).unwrap();
        let first = SongIndex::scan(&root);
        assert_eq!(first.records[0].bpms, [120, 90, 150]);
        let mut index = SongIndex::default();
        index.replace_from_report(first);
        let second = SongIndex::scan_with_previous(&root, Some(&index), ScanLimits::default());
        assert_eq!((second.reused_files, second.reparsed_files), (1, 0));
        assert_eq!(second.records[0].bpms, [120, 90, 150]);
        index.replace_from_report(second);
        // Different byte length also changes the stamp on coarse filesystems.
        fs::write(&path, chart.replace("150.9", "2500.9")).unwrap();
        let third = SongIndex::scan_with_previous(&root, Some(&index), ScanLimits::default());
        assert_eq!((third.reused_files, third.reparsed_files), (0, 1));
        assert_eq!(third.records[0].bpms, [120, 90, 2500]);
        fs::remove_file(path).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn scans_metadata_resolves_audio_and_reuses_unchanged_file() {
        let root = temp_root("scan");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("song.tja"), CHART).unwrap();
        fs::write(root.join("MUSIC.OGG"), b"audio").unwrap();
        let first = SongIndex::scan(&root);
        assert_eq!(first.records.len(), 1);
        assert_eq!(first.records[0].title, "Library Test");
        assert_eq!(
            first.records[0]
                .wave
                .as_deref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
                .map(str::to_ascii_lowercase),
            Some("music.ogg".into())
        );
        let mut index = SongIndex::default();
        index.replace_from_report(first);
        let second = SongIndex::scan_with_previous(&root, Some(&index), ScanLimits::default());
        assert_eq!(second.reused_files, 1);
        assert_eq!(second.reparsed_files, 0);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn resolves_the_tja_wave_name_instead_of_a_shortened_chart_name() {
        let root = temp_root("wave_name");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let chart = root.join("real_hypernova.tja");
        fs::write(&chart, CHART.replace("music.ogg", "HYPERNOVA.ogg")).unwrap();

        // The chart filename is a shortened fixture name. A same-basename
        // audio file is not the TJA WAVE reference and must not be guessed.
        fs::write(root.join("real_hypernova.ogg"), b"wrong-name").unwrap();
        let missing = SongIndex::scan(&root);
        assert_eq!(missing.records[0].wave, None);

        fs::write(root.join("HYPERNOVA.ogg"), b"canonical-wave").unwrap();
        let resolved = SongIndex::scan(&root);
        assert_eq!(
            resolved.records[0]
                .wave
                .as_deref()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str()),
            Some("HYPERNOVA.ogg")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn real_hypernova_subtitle_survives_tja_scan_for_song_select() {
        let root = temp_root("subtitle");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../difftest/fixtures/real_hypernova.tja");
        if !fixture.is_file() {
            eprintln!("skip: real chart fixture is not present");
            return;
        }
        fs::copy(fixture, root.join("real_hypernova.tja")).unwrap();

        let report = SongIndex::scan(&root);
        let chart = report
            .records
            .iter()
            .find(|record| record.chart_name() == "real_hypernova.tja")
            .expect("HYPERNOVA is indexed");
        assert_eq!(chart.subtitle, "「SUPERNOVA」Remixed by モリモリあつし");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scans_open_taiko_subtitle_for_song_select() {
        let root = temp_root("open_taiko_subtitle");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../difftest/fixtures/real_hypernova.tja");
        let Ok(bytes) = fs::read(&fixture) else {
            eprintln!("skip: real chart fixture is not present");
            return;
        };
        fs::write(root.join("real_hypernova.tja"), bytes).unwrap();

        let report = SongIndex::scan(&root);
        let chart = report
            .records
            .iter()
            .find(|record| record.chart_name() == "real_hypernova.tja")
            .expect("HYPERNOVA is indexed");
        assert_eq!(chart.subtitle, "「SUPERNOVA」Remixed by モリモリあつし");
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn search_matches_title_genre_and_filename() {
        let root = temp_root("search");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("song.tja"),
            CHART.replace("TITLE:Library Test", "TITLE:検索曲"),
        )
        .unwrap();
        let mut index = SongIndex::default();
        index.replace_from_report(SongIndex::scan(&root));
        assert_eq!(index.search("検索").len(), 1);
        assert_eq!(index.search("song.tja").len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scan_does_not_stop_on_broken_chart() {
        let root = temp_root("broken");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("broken.tja"), b"not a chart").unwrap();
        fs::write(root.join("good.tja"), CHART).unwrap();
        let report = SongIndex::scan(&root);
        assert_eq!(report.records.len(), 1);
        assert_eq!(report.failures.len(), 1);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn scan_preserves_opentaiko_box_def_folder_metadata() {
        let root = temp_root("box_def");
        let folder = root.join("custom");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&folder).unwrap();
        fs::write(
            folder.join("box.def"),
            "#TITLE:Custom Charts\n#TITLEJA:カスタム譜面\n#GENRE:Anime\n#BGTYPE:3\n#BGCOLOR:#00FC15\n#BOXCOLOR:#FF90D2\n",
        )
        .unwrap();
        fs::write(folder.join("song.tja"), CHART).unwrap();

        let report = SongIndex::scan(&root);
        assert_eq!(report.records.len(), 1);
        assert_eq!(report.boxes.len(), 1);
        assert_eq!(report.boxes[0].path, folder);
        assert_eq!(report.boxes[0].title, "カスタム譜面");
        assert_eq!(report.boxes[0].genre, "Anime");
        assert_eq!(report.boxes[0].background_type, Some(3));
        assert_eq!(report.boxes[0].background_color, 0xFF00_FC15);
        assert_eq!(report.boxes[0].bar_color, 0xFFFF_90D2);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn daijiro_genre_preserves_name_background_and_font_and_box_takes_precedence() {
        let root = temp_root("daijiro_genre");
        let folder = root.join("genre");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("song.tja"), CHART).unwrap();
        let encoded = b"[Genre]\nGenreName=\x83\x57\x83\x83\x83\x93\x83\x8b\nGenreColor=#123456\nFontColor=#abcdef\n";
        fs::write(folder.join("genre.ini"), encoded).unwrap();
        let scan = SongIndex::scan(&root);
        assert_eq!(scan.boxes.len(), 1);
        assert_eq!(scan.boxes[0].title, "ジャンル");
        assert_eq!(scan.boxes[0].bar_color, 0xff12_3456);
        assert_eq!(scan.boxes[0].background_color, 0xff12_3456);
        assert_eq!(scan.boxes[0].font_color, Some(0xffab_cdef));
        fs::write(
            folder.join("box.def"),
            "#TITLE:Edited\n#FONTCOLOR:#112233\n",
        )
        .unwrap();
        let scan = SongIndex::scan(&root);
        assert_eq!(scan.boxes.len(), 1);
        assert_eq!(scan.boxes[0].title, "Edited");
        assert_eq!(scan.boxes[0].font_color, Some(0xff11_2233));
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod genre_resolution_tests {
    #[test]
    fn matches_opentaiko_list_and_panel_genre_precedence() {
        use super::resolve_song_genres;
        assert_eq!(
            resolve_song_genres("Anime", Some("Game")),
            ("Game", "Anime")
        );
        assert_eq!(resolve_song_genres("", Some("Game")), ("Game", "Game"));
        assert_eq!(resolve_song_genres("Anime", Some("")), ("Anime", "Anime"));
        assert_eq!(resolve_song_genres("Anime", None), ("Anime", "Anime"));
        assert_eq!(resolve_song_genres("", None), ("", ""));
    }
}
