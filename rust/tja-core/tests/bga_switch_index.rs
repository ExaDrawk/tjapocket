//! `#BGAON` / `#BGAOFF` read the BGA index as OpenTaiko does: two characters, one digit each (CTja.cs:1975-1986).
//! `01` is BGA 1; a single digit is `Too few arguments` (the second character is missing), so the command is ignored
//! with the C# warning line (CTja.cs:1770-1773).

use tja_core::model::{RejectedTjaCommand, TjaVideoEventKind};
use tja_core::ParseOptions;

#[test]
fn bga_switch_indices_are_two_digits_and_a_single_digit_is_refused_like_ctja() {
    let parse = |body: &str| {
        let text = format!("TITLE:t\nBPM:120\nCOURSE:Oni\nLEVEL:1\n#START\n{body}\n#END\n");
        tja_core::parse_with(&text, ParseOptions::new("bga.tja")).unwrap()
    };

    // `#BGAON 1 0.5` and `#BGAOFF 1`: refused, no event, and one warning each.
    let refused = parse("#BGAON 1 0.5\n1111,\n#BGAOFF 1\n1111,");
    assert!(
        refused.courses[0].video_events.is_empty(),
        "a one-digit index has no effect"
    );
    assert_eq!(
        refused.rejected_commands,
        vec![
            RejectedTjaCommand {
                command: "#BGAON".into(),
                argument: "1 0.5".into(),
                line_no: 6,
                reason: "Too few arguments".into(),
            },
            RejectedTjaCommand {
                command: "#BGAOFF".into(),
                argument: "1".into(),
                line_no: 8,
                reason: "Too few arguments".into(),
            },
        ]
    );
    assert_eq!(
        refused.rejected_commands[0].warning(),
        "line 6: Bad #BGAON arguments: [1 0.5]: Too few arguments"
    );

    // `#BGAON 01 0.5` / `#BGAOFF 01`: BGA 1 (`01` = 0*10 + 1, then +2 for the listVD key, CTja.cs:1980).
    let accepted = parse("#BGAON 01 0.5\n1111,\n#BGAOFF 01\n1111,");
    assert!(accepted.rejected_commands.is_empty());
    let events = &accepted.courses[0].video_events;
    assert_eq!(events.len(), 2);
    assert!(
        matches!(events[0].kind, TjaVideoEventKind::Start { index: 3, start_ms } if (start_ms - 500.0).abs() < 1e-9)
    );
    assert!(matches!(
        events[1].kind,
        TjaVideoEventKind::Stop { index: 3 }
    ));
}
