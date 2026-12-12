//! EXTREME kill zone on a branched chart: the zone's denominator is the notes of the route the player is on
//! (HGaugeMethods.cs:541-542 `UNSAFE_RouteNotesCount`), so choosing another route changes it.

use tja_core::{parse_with, GameEngine, GameSettings, ParseOptions};

/// Common notes: 4. Normal route: 4 more. Expert route: 8 more. Master route: 4 more.
const BRANCHED: &str = "BPM:120\nCOURSE:Oni\nLEVEL:10\n#START\n1111,\n#BRANCHSTART r,1,2\n#N\n1111,\n#E\n1111,1111,\n#M\n1111,\n#BRANCHEND\n#END\n";

#[test]
fn extreme_kill_zone_denominator_follows_the_chosen_route() {
    let song = parse_with(BRANCHED, ParseOptions::new("branch.tja")).expect("the chart parses");
    let mut course = song.courses[0].clone();
    course.gauge_type = tja_core::GaugeType::Extreme;
    let mut engine = GameEngine::new(course, GameSettings::default());
    engine.start();

    engine.training_live_options(true, Some(0));
    let normal = engine.current_route_note_count();
    engine.training_live_options(true, Some(1));
    let expert = engine.current_route_note_count();

    assert_eq!(normal, 8, "common 4 + normal route 4");
    assert_eq!(expert, 12, "common 4 + expert route 8");
    assert_ne!(normal, expert, "a chosen branch changes the route's total");
}
