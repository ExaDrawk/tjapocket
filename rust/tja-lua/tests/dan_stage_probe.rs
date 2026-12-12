//! Host-only probe; reads an independently copied fixture.
//! Needs TJAPOCKET_SONGS_DIR and TJAPOCKET_TEST_SKIN_DIR; without them the tests skip instead of failing the workspace run.
use std::{path::PathBuf, rc::Rc};
use tja_lua::api::songs::SongLibrary;
use tja_lua::{lifecycle::Stage, Env, World};

fn probe_paths() -> Option<(PathBuf, PathBuf)> {
    let (Some(songs), Some(skin)) = (
        std::env::var_os("TJAPOCKET_SONGS_DIR"),
        std::env::var_os("TJAPOCKET_TEST_SKIN_DIR"),
    ) else {
        eprintln!("skipped: TJAPOCKET_SONGS_DIR / TJAPOCKET_TEST_SKIN_DIR are not set");
        return None;
    };
    Some((PathBuf::from(songs), PathBuf::from(skin)))
}

#[test]
fn dan_predicate_on_recorded_layout() {
    let Some((songs, skin)) = probe_paths() else {
        return;
    };
    let report = tja_library::SongIndex::scan(&songs);
    println!(
        "scan records={} failures={:?}",
        report.records.len(),
        report.failures
    );
    for r in &report.records {
        println!(
            "record {:?} {:?}",
            r.path.file_name(),
            r.courses.iter().map(|c| c.index).collect::<Vec<_>>()
        );
    }
    let world: Rc<World> = World::new(Env::new(skin.clone()));
    world.state::<SongLibrary>().set_index(&songs, &report);
    let dir = skin.join("Modules/Stages/dan_probe_stage");
    let stage = Stage::load(&world, "dan_probe_stage", dir, false);
    stage.borrow_mut().begin_on_start();
    while stage.borrow_mut().step_on_start().is_some() {}
    let logs = world.drain_logs();
    println!("lua logs: {logs:?}");
    assert!(
        logs.iter().any(|s| s.contains("DAN=十段")),
        "dan entry missing: {logs:?}"
    );
}

#[test]
fn index_is_snapshot_until_rescanned() {
    let Some((songs, skin)) = probe_paths() else {
        return;
    };
    let mut first = tja_library::SongIndex::scan(&songs);
    first
        .records
        .retain(|r| r.path.file_name().unwrap() != "dan10.tja");
    let world = World::new(Env::new(skin.clone()));
    world.state::<SongLibrary>().set_index(&songs, &first);
    let run = || {
        let stage = Stage::load(
            &world,
            "dan_probe_stage",
            skin.join("Modules/Stages/dan_probe_stage"),
            false,
        );
        stage.borrow_mut().begin_on_start();
        while stage.borrow_mut().step_on_start().is_some() {}
        world.drain_logs()
    };
    let before = run();
    println!("first scan snapshot: {before:?}");
    assert!(!before.iter().any(|s| s.contains("DAN=十段")));
    let after_without_rescan = run();
    println!("without rescan: {after_without_rescan:?}");
    assert!(!after_without_rescan.iter().any(|s| s.contains("DAN=十段")));
    world
        .state::<SongLibrary>()
        .set_index(&songs, &tja_library::SongIndex::scan(&songs));
    let after = run();
    println!("after rescan: {after:?}");
    assert!(after.iter().any(|s| s.contains("DAN=十段")));
}
