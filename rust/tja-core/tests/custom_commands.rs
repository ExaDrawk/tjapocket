//! `.KEY:value` headers (custom commands) are kept by scope, as written (CTja.cs ParseGlobalHeader and
//! ParsePerPlayerSideHeader): before the first COURSE they belong to the song, after a COURSE to that course.

use tja_core::{parse_with, ParseOptions};

#[test]
fn custom_headers_are_kept_by_scope_with_their_name_as_written() {
    let text = ".VAULT_NAME:Global Vault\nTITLE:Scope\nCOURSE:Oni\n.Vault_Name:Course\nLEVEL:7\n#START\n1111,\n#END\nCOURSE:Easy\nLEVEL:1\n#START\n1111,\n#END\n";
    let song = parse_with(text, ParseOptions::new("scope.tja")).expect("the chart parses");
    assert_eq!(
        song.metadata
            .custom_commands
            .get(".VAULT_NAME")
            .map(String::as_str),
        Some("Global Vault")
    );
    assert!(
        !song.metadata.custom_commands.contains_key(".Vault_Name"),
        "a course header is not a song header"
    );
    assert_eq!(
        song.courses[0]
            .custom_commands
            .get(".Vault_Name")
            .map(String::as_str),
        Some("Course")
    );
    assert!(
        song.courses[1].custom_commands.is_empty(),
        "the next course starts with its own set"
    );
}
