use super::*;
use tja_render::SceneState;
use std::path::{Path,PathBuf};
fn image(root:&Path,name:&str,w:u32,h:u32,color:[u8;4]) {
    let path=root.join(name);std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut out=std::fs::File::create(path).unwrap();let mut encoder=png::Encoder::new(&mut out,w,h);
    encoder.set_color(png::ColorType::Rgba);encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&color.repeat((w*h) as usize)).unwrap();
}
fn root(name:&str)->PathBuf {
    let root=std::env::temp_dir().join(format!("tja-compat-{name}-{}",std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("SkinConfig.ini"),"Resolution=1280,720\nGame_Notes_Size=130,130\nGame_Gauge_Rect=0,0,100,10\nGame_Gauge_X=200,200\nGame_Gauge_Y=20,20\nGame_Taiko_LevelChange_X=311,311\nGame_Taiko_LevelChange_Y=154,154\n").unwrap();
    image(&root,"Graphics/5_Game/Notes.png",1690,130,[0,0,0,0]);root
}
#[test]
fn result_mod_strip_uses_all_configured_menu_offsets() {
    let root=root("result-mods");
    for name in ["Auto","Doron","HS/0"] {
        image(&root,&format!("Graphics/5_Game/21_ModIcons/{name}.png"),2,2,[255,0,0,255]);
    }
    std::fs::write(root.join("SkinConfig.ini"),"ModIcons_OffsetX_Menu=1,5,9,13,17,21,25,29\nModIcons_OffsetY_Menu=2,2,2,2,2,2,2,2\n").unwrap();
    let mut icons=crate::mod_icons::ModIcons::load(&root,&SkinConfig::load(&root).unwrap());
    let mut options=crate::play_options::PlayOptions::new(false);
    options.values[0]=2;options.values[1]=1;
    icons.configure(&options);
    let mut pixels=vec![0;64*16];
    icons.draw_result(&mut Frame::new(&mut pixels,64,16),(10.,3.),1.,true);
    for x in [11,15,39] {assert_eq!(pixels[5*64+x],0xFFFF0000);}
    assert_eq!(pixels.iter().filter(|&&p|p!=0).count(),12);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn branch_popups_bars_bomb_and_extreme_zone_share_cpu_gpu_commands(){
    let root=root("sprites");
    for name in ["LevelUp","LevelDown"] {image(&root,&format!("Graphics/5_Game/6_Taiko/{name}.png"),20,10,[250,20,30,255]);}
    image(&root,"Graphics/5_Game/Bar.png",2,130,[255,255,255,255]);
    image(&root,"Graphics/5_Game/Bar_Branch.png",4,130,[30,240,30,255]);
    image(&root,"Graphics/5_Game/Judge.png",100,100,[255,255,255,255]);
    image(&root,"Graphics/5_Game/10_Effects/Hit/Bomb.png",70,40,[200,0,100,255]);
    for name in ["1P_Base","1P","Norma_Base","Killzone"]{image(&root,&format!("Graphics/5_Game/7_Gauge/{name}.png"),100,10,[255,200,30,255]);}
    let mut skin=GameSkin::load(&root).unwrap();
    assert!(skin.level_change_sprite(Some((1,1,0.)),1.).is_none());
    let up=skin.level_change_sprite(Some((0,2,60.)),1.).unwrap();
    assert_eq!(up.texture,GameplaySpriteTexture::LevelUp);
    assert!((up.destination.0+up.destination.2/2.-311.).abs()<0.001);
    assert!(skin.level_change_sprite(Some((2,0,1000.)),1.).is_none());
    assert_eq!(skin.bar_sprite_with_branch(400.,190.,1.,0.,(0.,0.),true).unwrap().texture,GameplaySpriteTexture::BarBranch);
    let mut scene=SceneState::empty();scene.judge_popups.push(tja_render::JudgePopupDraw{row:4,elapsed_ms:50.});
    let mut draws=Vec::new();assert!(skin.visit_judgement_sprites(&scene,None,1.,|d|{draws.push(d);true}));
    let bomb=draws.iter().find(|d|d.texture==GameplaySpriteTexture::HitBomb).unwrap();assert_eq!(bomb.source,(20,0,10,10));
    let song=tja_core::parse_with("BPM:120\nCOURSE:Oni\nLEVEL:10\n#START\n1111,\n#END",tja_core::ParseOptions::new("test.tja")).unwrap();
    let mut course=song.courses[0].clone();course.gauge_type=tja_core::GaugeType::Extreme;skin.configure_course(&course);
    draws.clear();assert!(skin.visit_gauge_with_perfect(100.,0.,1.,2,|d|{draws.push(d);true}));
    assert!(!draws.iter().any(|d|matches!(d.texture,GameplaySpriteTexture::GaugeRainbow|GameplaySpriteTexture::GaugeNormaBase)));
    assert_eq!(draws.iter().find(|d|d.texture==GameplaySpriteTexture::GaugeKillzone).unwrap().source.2,40);
    for draw in draws {
        let mut a=vec![0;1280*720];let mut b=a.clone();
        assert!(skin.draw_gameplay_sprite(&mut Frame::new(&mut a,1280,720),draw));
        let texture=match draw.texture { GameplaySpriteTexture::GaugeBase=>skin.gauge_base.as_ref(), GameplaySpriteTexture::GaugeFill=>skin.gauge.as_ref(), GameplaySpriteTexture::GaugeKillzone=>skin.gauge_killzone.as_ref(),_=>panic!("unexpected gauge layer") }.unwrap();
        assert!(draw_texture_gameplay_sprite(&mut Frame::new(&mut b,1280,720),texture,draw));assert_eq!(a,b);
    }
    drop(skin);std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn modern_dancer_uses_set_config_and_in_loop_out_sequences(){
    let root=root("dancer");let base="Graphics/5_Game/2_Dancer/Test";
    image(&root,&format!("{base}/1/0.png"),2,2,[255,0,0,255]);
    image(&root,&format!("{base}/1/1.png"),2,2,[0,255,0,255]);
    image(&root,&format!("{base}/1_In/0.png"),2,2,[0,0,255,255]);
    image(&root,&format!("{base}/1_Out/0.png"),2,2,[255,255,0,255]);
    std::fs::write(root.join(base).join("DancerConfig.txt"),"Game_Dancer_Count=1\nGame_Dancer_X=20\nGame_Dancer_Y=20\nGame_Dancer_Motion=0,1\nGame_Dancer_Beat=1\nGame_Dancer_Gauge=50\nGame_Dancer_In_Interval=120\nGame_Dancer_Out_Interval=120\n").unwrap();
    let scene=scene::SkinScene{has_preset:true,dancer:Some("Test".into()),..Default::default()};
    let mut skin=GameSkin::load_with_scene(&root,&scene).unwrap();
    let mut pixels=vec![0;40*40];skin.draw_game_dancer(&mut Frame::new(&mut pixels,40,40),1.,0.,50.,120.);
    assert_eq!(pixels[19*40+19],0xff0000ff);assert_eq!(skin.dancer.as_ref().unwrap().states,[1]);
    skin.draw_game_dancer(&mut Frame::new(&mut pixels,40,40),1.,1000.,50.,120.);
    assert_eq!(skin.dancer.as_ref().unwrap().states,[DANCER_LOOP]);
    pixels.fill(0);skin.draw_game_dancer(&mut Frame::new(&mut pixels,40,40),1.,1001.,0.,120.);
    assert_eq!(pixels[19*40+19],0xffffff00);assert_eq!(skin.dancer.as_ref().unwrap().states,[2]);
    drop(skin);std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn runner_reads_optional_set_and_uses_miss_and_success_rows(){
    let root=root("runner");let base="Graphics/5_Game/16_Runner/Test";
    image(&root,&format!("{base}/Runner.png"),40,30,[20,180,60,255]);
    std::fs::write(root.join(base).join("RunnerConfig.txt"),"Game_Runner_Size=10,10\nGame_Runner_Ptn=4\nGame_Runner_Type=2\nGame_Runner_Timer=16\nGame_Runner_StartPoint_X=175,175\nGame_Runner_StartPoint_Y=40,560").unwrap();
    let scene=scene::SkinScene{has_preset:true,runner:Some("Test".into()),..Default::default()};
    let skin=GameSkin::load_with_scene(&root,&scene).unwrap();let mut draws=Vec::new();
    skin.visit_runner_sprites(&[tja_render::RunnerDraw{x:640.,elapsed_ms:100.,miss:false,seed:3},
        tja_render::RunnerDraw{x:0.,elapsed_ms:0.,miss:true,seed:3}],1.,|d|{draws.push(d);true});
    assert_eq!(draws.len(),2);assert_eq!(draws[0].source,(20,20,10,10));assert_eq!(draws[0].destination,(815.,40.,10.,10.));
    assert_eq!(draws[1].source,(0,0,10,10));
    drop(skin);std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn localized_image_metadata_and_pixels_resolve_the_same_optional_file(){
    let root=root("localized");let locale=texture::asset_locale();
    image(&root,"Graphics/3_SongSelect/Bar.png",4,4,[255,0,0,255]);
    image(&root,&format!("Graphics/3_SongSelect/Bar_{locale}.png"),6,8,[0,255,0,255]);
    let path=root.join("Graphics/3_SongSelect/Bar.png");
    assert_eq!(texture::dimensions(&path).unwrap(),(6,8));
    let loaded=texture::from_file(&path).unwrap();assert_eq!((loaded.width,loaded.height),(6,8));assert_eq!(loaded.pixels[0],0xff00ff00);
    assert_eq!(texture::localized_path(&path).file_name().unwrap().to_str().unwrap(),format!("Bar_{locale}.png"));
    drop(loaded);std::fs::remove_dir_all(root).unwrap();
}
