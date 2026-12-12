use std::sync::Arc;
use tja_app::{session::NOTE_SPRITE_STRIDE, Session};
use tja_render::HitImpactDraw;
use tja_skin::GameplaySpriteTexture;

#[test]
fn current_pack_hit_explosion_gpu_wire_uses_full_resolved_cells() {
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let root = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    if !root.join("SkinConfig.ini").is_file() {
        eprintln!("skipped: local Open-World Memories fixture not installed");
        return;
    }
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n1000,\n#END\n",
        "",
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    let mut snapshot = game.render_snapshot(1280, 720);
    Arc::make_mut(&mut snapshot.scene).combo = 12;
    let mut commands = vec![0.0; NOTE_SPRITE_STRIDE * 8192];
    for big in [false, true] {
        for good in [false, true] {
            Arc::make_mut(&mut snapshot.scene).hit_impacts = vec![HitImpactDraw {
                face_frame: None,
                small_frame: Some(0),
                big_frame: None,
                good,
                big,
                position_offset: (0.0, 0.0),
            }];
            let count = game
                .write_hardware_sprites(&snapshot, &mut commands, false, false)
                .unwrap();
            let slots: Vec<_> = commands[..count * NOTE_SPRITE_STRIDE]
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .map(|c| c[0] as u16)
                .collect();
            let combo = slots
                .iter()
                .position(|&s| s == GameplaySpriteTexture::Combo as u16)
                .unwrap();
            let impact = slots
                .iter()
                .position(|&s| s == GameplaySpriteTexture::HitExplosion as u16)
                .unwrap();
            assert!(combo < impact, "combo precedes impact in the sprite stream");
            let command = commands[..count * NOTE_SPRITE_STRIDE]
                .as_chunks::<NOTE_SPRITE_STRIDE>()
                .0
                .iter()
                .find(|c| c[0] == GameplaySpriteTexture::HitExplosion as u16 as f32)
                .expect("impact must reach Android sprite stream");
            assert_eq!(
                &command[3..7],
                &[0.0, if good { 390.0 } else { 0.0 }, 390.0, 390.0]
            );
        }
    }
}

#[test]
fn current_pack_flying_fireworks_wire_uses_resolved_atlas() {
    let Some(reference) = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR") else {
        eprintln!("skipped: TJAPOCKET_PC_REFERENCE_DIR is not set");
        return;
    };
    let root = std::path::PathBuf::from(reference).join("System/Open-World Memories");
    if !root.join("SkinConfig.ini").is_file() {
        eprintln!("skipped: local Open-World Memories fixture not installed");
        return;
    }
    let resolved =
        tja_skin::hit_effect_path(&root, Some(1), tja_skin::HitEffectTexture::Fireworks).unwrap();
    assert_eq!(
        resolved,
        root.join("Graphics/5_Game/Notes Skin (Taiko)/1/Hit/FireWorks.png")
    );
    let atlas = tja_skin::texture::from_file(&resolved).unwrap();
    assert_eq!((atlas.width, atlas.height), (8640, 288));
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n3000,\n#END\n",
        "notes_pack=1",
        None,
        None,
        None,
        0.0,
        Some(&root),
        false,
    )
    .unwrap();
    assert!(game.tap(true).is_some());
    game.report_played(240 * 48);
    let snapshot = game.render_snapshot(1280, 720);
    assert_eq!(snapshot.scene.firework_flights.len(), 1);
    let mut commands = vec![0.0; NOTE_SPRITE_STRIDE * 8192];
    let count = game
        .write_hardware_sprites(&snapshot, &mut commands, false, false)
        .unwrap();
    let fireworks: Vec<_> = commands[..count * NOTE_SPRITE_STRIDE]
        .as_chunks::<NOTE_SPRITE_STRIDE>()
        .0
        .iter()
        .filter(|c| c[0] == GameplaySpriteTexture::Fireworks as u16 as f32)
        .collect();
    assert!(!fireworks.is_empty());
    for command in fireworks {
        assert_eq!((command[5], command[6]), (288.0, 288.0));
        assert_eq!(command[3] % 288.0, 0.0);
        assert!(command[3] + command[5] <= atlas.width as f32);
        assert_eq!(command[4], 0.0);
    }
}
