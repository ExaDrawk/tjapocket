//! Diagnostic probe: scan a Songs folder and print what the select would get.
use std::path::Path;

#[test]
fn songs_scan_probe_prints_what_the_select_would_get() {
    // It needs a local folder. Without TJAPOCKET_SCAN_PROBE_ROOT it skips instead of failing the run.
    let Ok(root) = std::env::var("TJAPOCKET_SCAN_PROBE_ROOT") else {
        eprintln!("skipped: TJAPOCKET_SCAN_PROBE_ROOT is not set");
        return;
    };
    let report = tja_library::SongIndex::scan(Path::new(&root));
    println!(
        "visited={} records={} boxes={} failures={}",
        report.visited_files,
        report.records.len(),
        report.boxes.len(),
        report.failures.len()
    );
    for failure in &report.failures {
        println!("FAILURE {:?} :: {}", failure.path, failure.reason);
    }
    for record in &report.records {
        let courses: Vec<String> = record
            .courses
            .iter()
            .map(|c| format!("{}:{}:dan={}", c.index, c.label, c.is_dan))
            .collect();
        println!(
            "RECORD {:?} title={:?} genre={:?} courses=[{}]",
            record.path,
            record.title,
            record.genre,
            courses.join(",")
        );
    }
    for folder in &report.boxes {
        println!("BOX {:?} genre={:?}", folder.path, folder.genre);
    }
}
