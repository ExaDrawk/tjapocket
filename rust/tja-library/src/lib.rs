//! Platform-neutral song library services.
//!
//! The Android/iOS shells own document pickers and persistent permissions;
//! this crate owns the part that must behave identically on every platform:
//! bounded chart discovery, metadata extraction, case-insensitive audio
//! resolution, incremental reuse, search, and safe ZIP import.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CourseSummary {
    pub index: i32,
    pub label: String,
    pub level: i32,
    pub is_dan: bool,
    pub is_tower: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SongRecord {
    pub path: PathBuf,
    pub stamp: FileStamp,
    pub title: String,
    pub subtitle: String,
    pub maker: String,
    pub bpm: i32,
    pub genre: String,
    pub wave: Option<PathBuf>,
    pub courses: Vec<CourseSummary>,
}

/// Minimal OpenTaiko `box.def` presentation metadata used to preserve folders
/// in song selection. Charts remain indexed independently of their container.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoxRecord {
    pub path: PathBuf,
    pub title: String,
    pub genre: String,
    pub background_type: Option<usize>,
    pub background_color: u32,
    pub bar_color: u32,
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

#[derive(Clone, Debug, Default, Eq, PartialEq)]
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
                    let box_def = path.join("box.def");
                    if box_def.is_file() {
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
                match parse_record(&path, stamp, limits.max_chart_bytes) {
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

fn parse_box_def(path: &Path) -> Result<BoxRecord, String> {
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
    let mut background_type = None;
    let mut background_color = 0xFFFF_FFFF;
    let mut bar_color = 0xFFFF_FFFF;
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or_default().trim();
        let Some((key, raw_value)) = line.split_once(':') else {
            continue;
        };
        let key = key.trim().to_ascii_uppercase();
        let value = raw_value.trim().trim_end_matches(',').trim();
        match key.as_str() {
            "#TITLE" => title = Some(value.to_string()),
            "#TITLEJA" => title_ja = Some(value.to_string()),
            "#GENRE" => genre = value.to_string(),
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

fn parse_record(path: &Path, stamp: FileStamp, max_bytes: u64) -> Result<SongRecord, String> {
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
    let wave = song
        .wave
        .as_deref()
        .and_then(|wave| resolve_audio(path.parent().unwrap_or_else(|| Path::new(".")), wave));
    Ok(SongRecord {
        path: path.to_path_buf(),
        stamp,
        title: song.title,
        subtitle: song.subtitle,
        maker: song.maker,
        bpm: song.bpm.round().max(0.0) as i32,
        genre: song.genre.unwrap_or_default(),
        wave,
        courses: song
            .courses
            .iter()
            .map(|course| CourseSummary {
                index: course.course.index,
                label: course.course.label.clone(),
                level: course.level,
                is_dan: course.course.is_dan(),
                is_tower: course.course.is_tower(),
            })
            .collect(),
    })
}

fn resolve_audio(parent: &Path, raw: &str) -> Option<PathBuf> {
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
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.to_lowercase() == wanted)
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZipLimits {
    pub max_entries: usize,
    pub max_depth: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for ZipLimits {
    fn default() -> Self {
        Self {
            max_entries: 10_000,
            max_depth: 64,
            max_file_bytes: 512 * 1024 * 1024,
            max_total_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}

#[derive(Debug)]
pub enum ImportError {
    Io(io::Error),
    Zip(zip::result::ZipError),
    UnsafePath(String),
    LimitExceeded(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "I/O: {error}"),
            Self::Zip(error) => write!(f, "ZIP: {error}"),
            Self::UnsafePath(path) => write!(f, "unsafe ZIP path: {path}"),
            Self::LimitExceeded(message) => write!(f, "ZIP limit: {message}"),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<io::Error> for ImportError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for ImportError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

/// Extract a song ZIP into a new directory while preventing zip-slip and
/// archive bombs. Existing files are never overwritten by this function.
pub fn extract_zip_safely(
    archive_path: &Path,
    destination: &Path,
    limits: ZipLimits,
) -> Result<usize, ImportError> {
    if destination.exists() {
        return Err(ImportError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination already exists",
        )));
    }
    let file = File::open(archive_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    fs::create_dir_all(destination)?;
    let mut total = 0u64;
    let mut extracted = 0usize;
    let result = (|| {
        for index in 0..archive.len() {
            if index >= limits.max_entries {
                return Err(ImportError::LimitExceeded("entry count".into()));
            }
            let mut entry = archive.by_index(index)?;
            let name = entry.name().to_string();
            let relative = checked_zip_entry_path(&name, limits.max_depth)?;
            let target = destination.join(&relative);
            if entry.is_dir() {
                fs::create_dir_all(&target)?;
                continue;
            }
            let declared = entry.size();
            if declared > limits.max_file_bytes {
                return Err(ImportError::LimitExceeded(format!("file {name}")));
            }
            if checked_archive_total(total, declared, limits.max_total_bytes).is_err() {
                return Err(ImportError::LimitExceeded("total size".into()));
            }
            if target.exists() {
                return Err(ImportError::Io(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("duplicate destination {name}"),
                )));
            }
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut output = File::create(&target)?;
            let written = io::copy(
                &mut entry.by_ref().take(limits.max_file_bytes + 1),
                &mut output,
            )?;
            if written > limits.max_file_bytes {
                return Err(ImportError::LimitExceeded(format!("expanded file {name}")));
            }
            total = checked_archive_total(total, written, limits.max_total_bytes)?;
            extracted += 1;
        }
        Ok(extracted)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

fn safe_relative_path(raw: &str) -> Result<PathBuf, ImportError> {
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => result.push(value),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(ImportError::UnsafePath(raw.into()))
            }
        }
    }
    if result.as_os_str().is_empty() {
        return Err(ImportError::UnsafePath(raw.into()));
    }
    Ok(result)
}

fn checked_zip_entry_path(raw: &str, max_depth: usize) -> Result<PathBuf, ImportError> {
    let path = safe_relative_path(raw)?;
    if path.components().count() > max_depth {
        return Err(ImportError::LimitExceeded("directory nesting".into()));
    }
    Ok(path)
}

fn checked_archive_total(current: u64, additional: u64, limit: u64) -> Result<u64, ImportError> {
    let total = current.saturating_add(additional);
    if total > limit {
        Err(ImportError::LimitExceeded("total size".into()))
    } else {
        Ok(total)
    }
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
        fs::write(
            root.join("real_hypernova.tja"),
            include_bytes!("../../difftest/fixtures/real_hypernova.tja"),
        )
        .unwrap();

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
    fn rejects_unsafe_zip_paths_before_writing() {
        assert!(matches!(
            safe_relative_path("../escape.tja"),
            Err(ImportError::UnsafePath(_))
        ));
        assert!(matches!(
            safe_relative_path("C:/escape.tja"),
            Err(ImportError::UnsafePath(_))
        ));
    }

    #[test]
    fn zip_import_preserves_chart_audio_siblings_and_folder_structure() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let root = temp_root("zip_pair");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("songs.zip");
        let mut archive = ZipWriter::new(File::create(&archive_path).unwrap());
        archive
            .start_file("Song/import-smoke.tja", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(CHART.as_bytes()).unwrap();
        archive
            .start_file("Song/music.ogg", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"wave-data").unwrap();
        archive.finish().unwrap();

        let destination = root.join("imported");
        assert_eq!(
            extract_zip_safely(&archive_path, &destination, ZipLimits::default()).unwrap(),
            2
        );
        assert!(destination.join("Song/import-smoke.tja").is_file());
        assert!(destination.join("Song/music.ogg").is_file());
        let report = SongIndex::scan(&destination);
        assert_eq!(report.records.len(), 1);
        assert_eq!(
            report.records[0].wave.as_deref(),
            Some(destination.join("Song/music.ogg").as_path())
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn zip_import_rejects_zip_slip_and_removes_partial_destination() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let root = temp_root("zip_slip");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("unsafe.zip");
        let mut archive = ZipWriter::new(File::create(&archive_path).unwrap());
        archive
            .start_file("../escape.tja", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(CHART.as_bytes()).unwrap();
        archive.finish().unwrap();

        let destination = root.join("imported");
        assert!(matches!(
            extract_zip_safely(&archive_path, &destination, ZipLimits::default()),
            Err(ImportError::UnsafePath(_))
        ));
        assert!(!root.join("escape.tja").exists());
        assert!(!destination.exists());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn zip_import_enforces_size_and_depth_limits_and_rolls_back() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let root = temp_root("zip_limits");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let archive_path = root.join("large.zip");
        let mut archive = ZipWriter::new(File::create(&archive_path).unwrap());
        archive
            .start_file("folder/entry.bin", SimpleFileOptions::default())
            .unwrap();
        archive.write_all(b"12345").unwrap();
        archive.finish().unwrap();

        let destination = root.join("imported");
        let limits = ZipLimits {
            max_entries: 2,
            max_depth: 1,
            max_file_bytes: 4,
            max_total_bytes: 4,
        };
        assert!(matches!(
            extract_zip_safely(&archive_path, &destination, limits),
            Err(ImportError::LimitExceeded(_))
        ));
        assert!(!destination.exists());
        assert!(matches!(
            checked_zip_entry_path("a/b.tja", 1),
            Err(ImportError::LimitExceeded(_))
        ));
        assert!(matches!(
            checked_archive_total(4, 1, 4),
            Err(ImportError::LimitExceeded(_))
        ));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rejects_archive_entries_nested_beyond_the_import_limit() {
        let path =
            PathBuf::from((0..65).map(|_| "folder").collect::<Vec<_>>().join("/")).join("song.tja");
        assert!(matches!(
            checked_zip_entry_path(path.to_str().unwrap(), 64),
            Err(ImportError::LimitExceeded(_))
        ));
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
}
