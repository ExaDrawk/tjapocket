#[test]
fn normal_skin_metadata_keeps_per_course_branch_and_level_icons() {
    let song=crate::parse_with("SCENEPRESET:Dashy,Clouds\nEXPLICIT:1\nBGMOVIE:movie.mp4\nBPM:120\nCOURSE:Oni\nLEVEL:10.7\n#START\n1000,\n#BRANCHSTART p,50,80\n#N\n1000,\n#E\n1100,\n#M\n1111,\n#BRANCHEND\n#END\nCOURSE:Easy\nLEVEL:3.2\n#START\n1000,\n#END",crate::ParseOptions::new("metadata.tja")).unwrap();
    assert_eq!(song.scene_presets, ["Dashy", "Clouds"]);
    assert!(song.metadata.explicit && song.metadata.movie);
    assert_eq!(song.metadata.branches, [false, false, false, true, false]);
    assert_eq!(
        song.metadata.level_icons,
        [Some(0), None, None, Some(2), None]
    );
}
