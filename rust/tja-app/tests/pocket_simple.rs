//! Exercise the same scene/session code used by Android without a device.
use std::{path::Path, time::Instant};
use tja_app::{select_session::SelectEntry, DifficultySession, SelectSession, Session};

fn output(name: &str, pixels: &[u32]) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/pocket-simple");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join(format!("{name}.argb")),
        pixels
            .iter()
            .flat_map(|p| p.to_le_bytes())
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(
        pixels
            .iter()
            .filter(|&&pixel| pixel & 0xFFFFFF != 0)
            .count()
            > pixels.len() / 2
    );
}

#[test]
fn pocket_simple_senotes_cover_normal_big_and_special_notes() {
    use tja_core::NoteType;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    assert_eq!(skin.senote_cell, (136, 30));
    let sub=skin.lane_sub.as_ref().unwrap();
    let score_background=skin.taiko_background.as_ref().unwrap();
    assert_eq!(skin.taiko_background_pos.1+score_background.height as f32,
        skin.lane_sub_pos.1+sub.height as f32, "score background reaches the lower strip's bottom");
    let mut panel=vec![0;score_background.width*score_background.height];
    score_background.blit(&mut tja_render::Frame::new(&mut panel,score_background.width,score_background.height),
        0,0,score_background.width,score_background.height,0.0,0.0,
        score_background.width as f32,score_background.height as f32);
    assert!(panel.iter().all(|&p|p==0xFFCEDFE9),"panel edges must be opaque and the same color as its center");
    let expected_center=skin.lane_sub_pos.1+sub.height as f32/2.0;
    assert_eq!(191.0+skin.senote_offset.1+skin.senote_cell.1 as f32/2.0,expected_center,
        "text cells share the lower strip's center");
    for kind in [NoteType::Don, NoteType::Kat, NoteType::DonBig, NoteType::KatBig,
                 NoteType::Roll, NoteType::RollBig, NoteType::Balloon,
                 NoteType::Kadon, NoteType::Mine, NoteType::FuseRoll, NoteType::Kusudama] {
        let (sheet, row) = skin.senote_sprite_for_note(kind, None).unwrap();
        let texture = match sheet {
            tja_skin::SenoteSheet::Main => skin.senotes.as_ref(),
            tja_skin::SenoteSheet::Extension => skin.senotes_extension.as_ref(),
        }.unwrap();
        let mut pixels = vec![0;136*30];
        texture.blit(&mut tja_render::Frame::new(&mut pixels,136,30),0,row*30,136,30,0.0,0.0,136.0,30.0);
        assert!(pixels.iter().any(|p| p >> 24 != 0), "{kind:?} must have visible text");
    }
}

#[test]
fn pocket_flow_holds_the_end_frame_and_layers_balloon_puchi_above_the_hud() {
    use std::sync::Arc;
    use tja_app::session::NOTE_SPRITE_STRIDE;
    use tja_skin::GameplaySpriteTexture as T;
    fn copy_tree(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for entry in std::fs::read_dir(src).unwrap().map(Result::unwrap) {
            let target=dst.join(entry.file_name());
            if entry.path().is_dir() { copy_tree(&entry.path(), &target); }
            else { std::fs::copy(entry.path(), target).unwrap(); }
        }
    }
    let source=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let temp=std::env::temp_dir().join(format!("pocket-flow-{}",std::process::id()));
    let root=temp.join("System/Pocket");
    copy_tree(&source,&root);
    let puchi=temp.join("Global/PuchiChara/Probe");
    std::fs::create_dir_all(&puchi).unwrap();
    std::fs::write(puchi.join("PuchiConfig.txt"),"").unwrap();
    std::fs::copy(source.join("Graphics/5_Game/Notes.png"),puchi.join("Chara.png")).unwrap();
    std::fs::write(temp.join(".tjapocket-content.ini"),"PuchiChara=Probe\n").unwrap();
    let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game=Session::new_with_skin("TITLE:Flow\nBPM:120\nCOURSE:Oni\nBALLOON:20\n#START\n7008,\n#END\n",
        &layout,None,None,None,0.0,Some(&root),true).unwrap();
    let mut snapshot=game.render_snapshot(1280,720);
    snapshot.t=500.0;
    snapshot.fifo_counter_ms=1000.0;
    let scene=Arc::make_mut(&mut snapshot.scene);
    scene.balloon_actor=Some(tja_render::BalloonActorDraw {kind:tja_core::NoteType::Balloon,
        phase:0,elapsed_ms:500.0,entry_elapsed_ms:500.0,position_offset:(0.0,0.0)});
    scene.roll_hud=Some(tja_render::RollHudDraw {kind:tja_core::NoteType::Balloon,hits:2,total:20,
        frame_elapsed_ms:500.0,hit_elapsed_ms:200.0,position_offset:(0.0,0.0)});
    let mut buffer=vec![0.0; NOTE_SPRITE_STRIDE*4096];
    let count=game.write_hardware_sprites(&snapshot,&mut buffer,false,false).unwrap();
    let slots=buffer[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE).map(|c|c[0] as u16).collect::<Vec<_>>();
    let p=slots.iter().position(|s|*s==T::BalloonPuchi as u16).expect("balloon puchi must be in foreground stream");
    assert!(p>slots.iter().position(|s|*s==T::RollNumber as u16).unwrap());
    assert!(!slots.iter().any(|s|(240..624).contains(s)),
        "both character poses commit in the dedicated actor bitmap, not racing GPU commands");
    let mut pixels=vec![0;1280*720];
    let mut renderer=tja_app::session::GameplayRenderer::new(Some(&root));
    renderer.render(&mut pixels,1280,720,&snapshot);
    output("balloon-puchi-foreground",&pixels);
    snapshot.end_seen=true;
    assert_eq!(game.write_hardware_sprites(&snapshot,&mut buffer,false,false),None);
    assert_eq!(game.write_dynamic_overlay_sprites(&snapshot,&mut buffer),None);
    let mut loading=tja_skin::song_loading::SongLoadingSkin::load(&root).unwrap();
    loading.draw(&mut tja_render::Frame::new(&mut pixels,1280,720),1.0,
        &tja_skin::song_loading::SongLoadingText {title:"Pocket Simple / 曲のはじまり".into(),subtitle:"サブタイトル".into()});
    output("loading-redesign",&pixels);
    let fifo=tja_skin::song_loading::FifoStart::load(&root).unwrap();
    for (i,time) in [0.0,140.0,300.0,600.0,799.0].into_iter().enumerate() {
        fifo.draw_fade_in(&mut tja_render::Frame::new(&mut pixels,1280,720),1.0,time);
        output(&format!("loading-open-{i}"),&pixels);
    }
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn default_skin_play_options_are_visible_editable_and_retained() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let mut session = DifficultySession::new_with_genre(
        &root, "演奏オプション".into(), String::new(), "3\t7", "",
    );
    session.move_cursor(1, 3000.0);
    assert_eq!(session.begin_decision(3000.0), Some(-3));
    assert!(session.play_options_input(6, 3000.0));
    let mut pixels = vec![0; 1280 * 720];
    session.render(&mut pixels, 1280, 720, 3300.0);
    assert_eq!(pixels[350 * 1280 + 20], 0xFF193544, "option panel must render");
    let first_row = pixels[390 * 1280 + 390];
    assert_ne!(first_row, 0xFF193544, "active row must be highlighted");
    output("difficulty-play-options", &pixels);
    assert!(session.play_options_input(1, 3301.0));
    assert!(session.play_options_state(3301.0).starts_with("1;2,"));
    assert!(session.play_options_input(3, 3302.0));
    session.render(&mut pixels, 1280, 720, 3302.0);
    assert_eq!(pixels[390 * 1280 + 390], 0xFF193544);
    assert_eq!(pixels[431 * 1280 + 390], first_row);
    assert!(session.play_options_input(5, 3303.0));
    assert!(session.play_options_state(3603.0).starts_with("0;2,"));
    assert_eq!(session.begin_decision(3603.0), Some(-3));
    assert!(session.play_options_input(6, 3700.0));
    assert!(session.play_options_state(4000.0).starts_with("1;2,"));
}

#[test]
fn pocket_folder_open_close_keeps_stationary_background_and_empty_records() {
    use tja_skin::SongBarKind;
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let entry=SelectEntry {
            metadata: Default::default(), title:"記録なし / No genre".into(),subtitle:String::new(),genre:String::new(),
        level:13,course_index:4,course:"Edit".into(),path:"/songs/box/inside.tja".into(),
        audio:None,preimage:None,levels:[-1,-1,-1,-1,13],bpms:[120;3],rank_ceilings:[0;5],
        maker:String::new(),dan_songs:vec![] };
    let folder=tja_library::BoxRecord { font_color: None,
            box_character: "0".into(),path:"/songs/box".into(),title:"日本語と English folder".into(),
        genre:String::new(),background_type:None,background_color:0xFFEAF3F6,bar_color:0xFFFFFFFF};
    let mut select=SelectSession::new_with_boxes(&root,vec![entry],vec![folder]);
    let mut pixels=vec![0;1280*720];
    let mut now=0.0;
    for _ in 0..10 {
        if select.cursor_kind()==SongBarKind::Box {break;}
        select.move_cursor(1);select.render(&mut pixels,1280,720,now);
        now+=1000.0;select.render(&mut pixels,1280,720,now);now+=1000.0;
    }
    assert_eq!(select.cursor_kind(),SongBarKind::Box);
    for (operation,expected) in [("folder-open",SongBarKind::BackBox),("folder-close",SongBarKind::Box)] {
        assert_eq!(select.decide(),None);
        for (index,offset) in [0.0,300.0,1200.0,2300.0,4000.0,4500.0].into_iter().enumerate() {
            select.render(&mut pixels,1280,720,now+offset);
            assert_eq!(pixels[100*1280+30],0xFFEAF3F6);
            output(&format!("{operation}-{index}"),&pixels);
        }
        assert_eq!(select.cursor_kind(),expected);
        now+=5000.0;
    }
}

#[test]
fn lane_flash_host_frames_use_the_regular_scene_and_original_skin_images() {
    let assets=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins");
    let output=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/build/verification/lane-flash");
    std::fs::create_dir_all(&output).unwrap();
    for name in ["pocket-simple","jpn-nijiiro"] {
        let root=assets.join(name);
        let mut renderer=tja_app::session::GameplayRenderer::new(Some(&root));
        let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap_or_default();
        for (phase,don,delayed,time_ms) in [
            ("idle",None,false,0), ("red",Some(true),true,0),
            ("blue",Some(false),true,0), ("hit",Some(true),false,0),
            ("fade",Some(true),false,75),
        ] {
            let delay=if delayed { "#DELAY 1\n" } else { "" };
            let chart=format!("BPM:120\nCOURSE:Oni\n#START\n{delay}1000,\n0000,\n#END\n");
            let mut game=Session::new_with_skin(&chart,&layout,None,None,None,0.0,Some(&root),false).unwrap();
            if let Some(don)=don { game.tap(don); }
            game.report_played(time_ms*48);
            let mut sample=game.render_snapshot(1280,720);
            // Inspect the gameplay actors after the independent startup curtain.
            sample.fifo_counter_ms=1000.0;
            assert_eq!(sample.scene.lane_flash_opacity,match phase {
                "idle"=>[0,0,0],"red"=>[255,0,0],"blue"=>[0,255,0],
                "hit"=>[255,0,255],"fade"=>[191,0,191],_=>unreachable!(),
            });
            let mut pixels=vec![0;1280*720];
            renderer.render(&mut pixels,1280,720,&sample);
            std::fs::write(output.join(format!("{name}-{phase}.argb")),
                pixels.iter().flat_map(|pixel|pixel.to_le_bytes()).collect::<Vec<_>>()).unwrap();
        }
    }
}

#[test]
fn bundled_pocket_simple_loads_and_draws_regular_scenes() {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    tja_skin::GameSkin::load(&root).unwrap();
    tja_skin::SelectSkin::load(&root).unwrap();
    tja_skin::DifficultySkin::load(&root).unwrap();
    tja_skin::ResultSkin::load(&root).unwrap();
    let entry = SelectEntry {
            metadata: Default::default(),
        title: "太鼓の練習".into(),
        subtitle: "ドンとカッ".into(),
        genre: "練習曲".into(),
        level: 3,
        course_index: 3,
        course: "Oni".into(),
        path: "/songs/practice.tja".into(),
        audio: None,
        preimage: None,
        levels: [1, 2, 3, 3, -1],
        bpms: [120; 3],
            rank_ceilings: [0; 5],
        maker: String::new(),
        dan_songs: vec![],
    };
    let mut select = SelectSession::new(&root, vec![entry]);
    let mut pixels = vec![0; 1280 * 720];
    select.render(&mut pixels, 1280, 720, 10000.0);
    select.render(&mut pixels, 1280, 720, 14000.0);
    let config = tja_skin::SkinConfig::load(&root).unwrap();
    let positions = |key| config.get(key).unwrap().split(',').map(|v|v.parse::<usize>().unwrap()).collect::<Vec<_>>();
    let card_x = positions("SongSelect_Frame_Score_X");
    let card_y = positions("SongSelect_Frame_Score_Y");
    for (course, color) in [0xFFDC6949u32, 0xFF6C9D4C, 0xFF398CAF, 0xFFAD508E].into_iter().enumerate() {
        let actual = pixels[(card_y[course]+12) * 1280 + card_x[course]+8];
        assert!([0,8,16,24].into_iter().all(|shift|
            ((actual >> shift & 255) as i32-(color >> shift & 255) as i32).abs()<=1),
            "course {course} must draw its card in the selected song bar");
    }
    output("select", &pixels);
    let mut difficulty = DifficultySession::new_with_genre(
        &root,
        "太鼓の練習".into(),
        "ドンとカッ".into(),
        "0\t1\n1\t2\n2\t3\n3\t13\n4\t12\n",
        "練習曲",
    );
    let mut store = tja_library::score_store::ScoreStore::default();
    store.record_result("/songs/practice.tja", 3, 13, 1_000_000, 100, 0, 0, 0, true, false, 1_000_000);
    difficulty.attach_save(std::sync::Arc::new(std::sync::Mutex::new(store)), "/songs/practice.tja");
    difficulty.render(&mut pixels, 1280, 720, 2000.0);
    output("difficulty", &pixels);
    assert!(difficulty.attach_select_stage(std::sync::Arc::new(std::sync::Mutex::new(select)),14_000.0));
    difficulty.render(&mut pixels,1280,720,2000.0);
    assert_eq!(pixels[300*1280+1100],0xFFEAF3F6,
        "retained select foreground must respect the difficulty table visibility");
    assert!((240..460).all(|y|(1010..1200).all(|x|pixels[y*1280+x]==0xFFEAF3F6)),
        "hidden difficulty table must not leave floating BPM numbers");
    output("difficulty-retained",&pixels);
    let chart =
        "TITLE:太鼓の練習\nBPM:120\nCOURSE:Oni\nLEVEL:3\n#START\n11112222,\n11112222,\n#END\n";
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game =
        Session::new_with_skin(chart, &layout, None, None, None, 0.0, Some(&root), true).unwrap();
    assert!(game.skin_loaded(), "{:?}", game.skin_error());
    game.report_played(48000);
    game.render(&mut pixels, 1280, 720);
    output("game", &pixels);
    let mut times = Vec::new();
    for _ in 0..128 {
        let start = Instant::now();
        game.render(&mut pixels, 1280, 720);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "Pocket Simple host game: meanMs={} p95Ms={} (not device FPS)",
        times.iter().sum::<f64>() / 128.0,
        times[121]
    );
}

#[test]
fn pocket_redesign_covers_gogo_max_results_and_long_titles() {
    use std::sync::Arc;
    use tja_app::session::{GameplayRenderer, NOTE_SPRITE_STRIDE};
    let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let layout=std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let chart="TITLE:表示検証\nBPM:120\nCOURSE:Oni\n#START\n#GOGOSTART\n1234,\n#GOGOEND\n5008,\n#END\n";
    let mut session=Session::new_with_skin(chart,&layout,None,None,None,0.0,Some(&root),true).unwrap();
    let mut renderer=GameplayRenderer::new(Some(&root));
    let mut pixels=vec![0;1280*720];
    let mut stream=vec![0.0;NOTE_SPRITE_STRIDE*4096];
    for (phase,ms) in [("gogo-start",0),("gogo-entry",100),("gogo-mid",500),("gogo-last",1999),("gogo-out",2000),("roll",2500)] {
        session.report_played(ms*48);
        let mut snapshot=session.render_snapshot(1280,720);
        snapshot.fifo_counter_ms=1000.0;
        if phase=="gogo-mid" {Arc::make_mut(&mut snapshot.scene).gauge=100.0;}
        let count=session.write_hardware_sprites(&snapshot,&mut stream,false,false).unwrap();
        assert!(count>0);
        assert!(stream[..count*NOTE_SPRITE_STRIDE].iter().all(|x|x.is_finite()));
        assert!(renderer.write_background_hardware_sprites(&snapshot,&mut stream).unwrap()>0,
            "Pocket Lua must stay on the GPU background command path");
        renderer.render(&mut pixels,1280,720,&snapshot);
        assert_eq!(pixels[200*1280+20],0xFFCEDFE9,"mini drum region must have its distinct authored background");
        output(phase,&pixels);
    }
    let mut result=session.result();
    for (name,bad,good,gauge) in [("failed",100,0,40.0),("clear",1,4,85.0),("fc",0,1,100.0),("ap",0,0,100.0)] {
        result.bad=bad;result.good=good;result.perfect=100-bad-good;result.total_notes=100;
        result.gauge=gauge;result.cleared=gauge>=80.0;result.full_combo=bad==0;result.all_perfect=bad==0 && good==0;
        result.score=1_000_000;result.rank_ceiling=1_000_000;result.max_combo=100;
        let mut skin=tja_skin::ResultSkin::load(&root).unwrap();
        skin.draw(&mut tja_render::Frame::new(&mut pixels,1280,720),1.0,&result,
            "長い日本語曲名と English Long Song Title / Pocket Simple 表示検証",3,13,16000.0,false,None,0,0);
        output(&format!("result-{name}"),&pixels);
    }
    let mut difficulty=DifficultySession::new_with_genre(&root,
        "長い日本語曲名と English Long Song Title / Pocket Simple 表示検証".repeat(3),
        "長いサブタイトルの表示検証".repeat(5),"0\t1\n1\t2\n2\t3\n3\t13\n4\t12\n", "");
    difficulty.render(&mut pixels,1280,720,2000.0);
    output("difficulty-long",&pixels);
    result.score=99_999_999;result.perfect=99_999;result.good=99_999;
    result.bad=99_999;result.roll_hits=999_999;result.max_combo=99_999;
    let mut skin=tja_skin::ResultSkin::load(&root).unwrap();
    skin.draw(&mut tja_render::Frame::new(&mut pixels,1280,720),1.0,&result,
        "Maximum game counters",4,13,16000.0,false,None,0,0);
    output("result-max-counters",&pixels);
}

#[test]
fn combo_display_threshold_agrees_in_the_cpu_scene_and_hardware_stream() {
    use std::sync::Arc;
    use tja_app::session::{GameplayRenderer, NOTE_SPRITE_STRIDE};
    use tja_skin::GameplaySpriteTexture;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut session = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n11112222,\n11112222,\n#END\n",
        &layout, None, None, None, 0.0, Some(&root), false).unwrap();
    session.report_played(48000);
    let mut snapshot = session.render_snapshot(1280, 720);
    let mut renderer = GameplayRenderer::new(Some(&root));
    let mut baseline = vec![0; 1280 * 720];
    let mut pixels = vec![0; baseline.len()];
    Arc::make_mut(&mut snapshot.scene).combo = 0;
    renderer.render(&mut baseline, 1280, 720, &snapshot);
    let mut stream = vec![0.0; NOTE_SPRITE_STRIDE * 1024];
    for (combo, minimum, visible) in [(9,10,false),(10,10,true),(1,1,true)] {
        snapshot.layout.min_displayed_combo = minimum;
        Arc::make_mut(&mut snapshot.scene).combo = combo;
        renderer.render(&mut pixels, 1280, 720, &snapshot);
        assert_eq!(pixels != baseline, visible, "CPU combo {combo}, minimum {minimum}");
        let count = session.write_hardware_sprites(&snapshot, &mut stream, false, false).unwrap();
        assert_eq!(stream[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .any(|draw| draw[0] as u8 == GameplaySpriteTexture::Combo as u8), visible);
        assert_eq!(snapshot.scene.combo, combo, "display gating must not alter game state");
        output(&format!("combo-{combo}-minimum-{minimum}"), &pixels);
    }
}

#[test]
fn pocket_simple_gameplay_keeps_score_and_combo_on_the_hardware_sprite_path() {
    use std::sync::Arc;
    use tja_app::session::NOTE_SPRITE_STRIDE;
    use tja_skin::{GameSkin, GameplaySpriteTexture};
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let skin = GameSkin::load(&root).unwrap();
    assert!(skin.hardware_gameplay_hud_sprites_supported(),
        "required score/combo assets must not force Pocket Simple onto the CPU note path");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    let mut game = Session::new_with_skin(
        "BPM:120\nCOURSE:Oni\n#START\n11112222,\n11112222,\n#END\n",
        &layout, None, None, None, 0.0, Some(&root), true).unwrap();
    game.report_played(48000);
    let snapshot = game.render_snapshot(1280, 720);
    let mut stream = vec![0.0; NOTE_SPRITE_STRIDE * 1024];
    for combo in [1, 49, 50, 99, 100, 999, 1000] {
        let mut sample = snapshot.clone();
        let scene = Arc::make_mut(&mut sample.scene);
        scene.combo = combo;
        scene.score_add = 1000;
        scene.score_add_elapsed_ms = 120.0;
        let count = game.write_hardware_sprites(&sample, &mut stream, false, false)
            .unwrap_or_else(|| panic!("hardware sprite stream unavailable for combo {combo}"));
        let slots = stream[..count * NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .map(|draw| draw[0] as u8).collect::<Vec<_>>();
        let expected = if combo < 100 { GameplaySpriteTexture::Combo } else { GameplaySpriteTexture::ComboBig };
        assert_eq!(slots.contains(&(expected as u8)), combo >= sample.layout.min_displayed_combo,
            "combo {combo} must follow the display threshold");
        assert!(slots.contains(&(GameplaySpriteTexture::ScoreAdd as u8)));
        let mut cpu = vec![0; 1280 * 720];
        let mut sprites = vec![0; cpu.len()];
        let animation = tja_render::ComboAnimationFrame { bounce_tick: 10, effect_tick: 7 };
        assert!(skin.draw_combo(&mut tja_render::Frame::new(&mut cpu, 1280, 720), combo, 1.0, animation, 2));
        assert!(skin.visit_combo_sprites(combo, 1.0, animation, 2, |draw| {
            skin.draw_gameplay_sprite(&mut tja_render::Frame::new(&mut sprites, 1280, 720), draw)
        }));
        assert_eq!(cpu, sprites, "combo sprite pixels differ for {combo}");
        assert!(cpu.iter().any(|pixel| *pixel != 0));
    }
}

#[test]
fn pocket_simple_special_notes_have_visible_sprites() {
    use tja_core::NoteType;
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    for kind in [
        NoteType::Roll,
        NoteType::RollBig,
        NoteType::RollKat,
        NoteType::RollClap,
        NoteType::Balloon,
        NoteType::Kusudama,
        NoteType::FuseRoll,
        NoteType::Mine,
        NoteType::Kadon,
        NoteType::Adlib,
    ] {
        let mut pixels = vec![0; 960 * 240];
        let commands = skin
            .note_sprite_commands(
                kind,
                0,
                (100.0, 55.0),
                kind.is_roll().then_some((700.0, 55.0)),
                65.0,
                true,
                None,
                true,
                0.0,
                (0.0, 0.0),
            )
            .unwrap_or_else(|| panic!("missing sprite for {kind:?}"));
        for command in commands.into_iter().flatten() {
            assert!(skin
                .draw_gameplay_sprite(&mut tja_render::Frame::new(&mut pixels, 960, 240), command));
        }
        assert!(pixels.iter().any(|pixel| *pixel != 0), "invisible {kind:?}");
        let mut software = vec![0; 960 * 240];
        let mut frame = tja_render::Frame::new(&mut software, 960, 240);
        if !kind.is_roll()
            || !skin.draw_roll_note(
                &mut frame,
                kind,
                0,
                (100.0, 55.0),
                (700.0, 55.0),
                65.0,
                true,
            )
        {
            skin.draw_note(
                &mut frame,
                kind,
                tja_skin::note_column(kind),
                0,
                100.0,
                55.0,
                65.0,
                true,
            );
        }
        assert_eq!(
            pixels, software,
            "CPU and sprite command pixels differ: {kind:?}"
        );
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/build/verification/pocket-simple");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join(format!("special-{kind:?}.argb")),
            pixels
                .iter()
                .flat_map(|p| p.to_le_bytes())
                .collect::<Vec<_>>(),
        )
        .unwrap();
    }
}

#[test]
fn pocket_simple_roll_and_balloon_counters_are_visible_and_agree() {
    use tja_core::NoteType;
    use tja_skin::GameplaySpriteTexture;
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
    let skin = tja_skin::GameSkin::load(&root).unwrap();
    for kind in [NoteType::Roll, NoteType::Balloon, NoteType::FuseRoll, NoteType::Kusudama] {
        let hud = tja_render::RollHudDraw {
            kind,
            hits: 3,
            total: 15,
            frame_elapsed_ms: 500.0,
            hit_elapsed_ms: 140.0,
            position_offset: (0.0, 0.0),
        };
        let background = 0xFFEAF3F6;
        let mut software = vec![background; 1280 * 720];
        skin.draw_roll_hud(
            &mut tja_render::Frame::new(&mut software, 1280, 720),
            hud,
            1.0,
        );
        let mut hardware = vec![background; 1280 * 720];
        let mut frame = tja_render::Frame::new(&mut hardware, 1280, 720);
        let mut numbers = 0;
        let slot = match kind {
            NoteType::FuseRoll => GameplaySpriteTexture::FuseBalloonNumber,
            NoteType::Kusudama => GameplaySpriteTexture::KusudamaNumber,
            _ => GameplaySpriteTexture::RollNumber,
        };
        assert!(skin.visit_roll_hud(hud, 1.0, &mut |command| {
            numbers += usize::from(command.texture == slot);
            skin.draw_gameplay_sprite(&mut frame, command)
        }));
        assert_eq!(numbers, if kind.is_balloon() { 2 } else { 1 }, "counter digits missing: {kind:?}");
        assert!(software.iter().any(|pixel| *pixel != background));
        assert_eq!(software, hardware, "roll HUD differs: {kind:?}");
        output(&format!("hud-{kind:?}"), &software);
    }
}

#[test]
fn balloon_hud_keeps_note_type_and_exports_dedicated_slots_without_truncation() {
    use tja_core::NoteType;
    use tja_app::session::NOTE_SPRITE_STRIDE;
    use tja_skin::GameplaySpriteTexture;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple");
    let layout = std::fs::read_to_string(root.join("TjaPocketGameplay.ini")).unwrap();
    for (token,kind,slot) in [('7',NoteType::Balloon,GameplaySpriteTexture::RollNumber),
        ('D',NoteType::FuseRoll,GameplaySpriteTexture::FuseBalloonNumber),
        ('9',NoteType::Kusudama,GameplaySpriteTexture::KusudamaNumber)] {
        let chart=format!("BPM:120\nCOURSE:Oni\nBALLOON:15\n#START\n#JPOSSCROLL 2 120+60i 1\n{token}0000080,\n#END\n");
        let mut session=Session::new_with_skin(&chart,&layout,None,None,None,0.0,Some(&root),false).unwrap();
        session.report_played(48000);
        session.input_event_at_millis(tja_input::InputKind::DonLeft,1000);
        let snapshot=session.render_snapshot(1280,720);
        let hud=snapshot.scene.roll_hud.expect("active balloon HUD missing");
        assert_eq!(hud.kind,kind);
        assert!((hud.position_offset.0-60.0).abs()<0.001);
        assert!((hud.position_offset.1-30.0).abs()<0.001);
        let mut stream=vec![0.0;NOTE_SPRITE_STRIDE*1024];
        let count=session.write_hardware_sprites(&snapshot,&mut stream,false,false).unwrap();
        assert!(stream[..count*NOTE_SPRITE_STRIDE].chunks_exact(NOTE_SPRITE_STRIDE)
            .any(|draw|draw[0] as u16==slot as u16),"dedicated slot truncated: {kind:?}");
    }
}
