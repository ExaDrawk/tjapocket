use std::path::Path;
use tja_render::font::GlyphFont;
use tja_render::{Frame, Texture};

use crate::config::SkinConfig;
use crate::texture;

pub const DEFAULT_PLAYER_PROFILE: [&str; 3] = ["初心者", "新人", "ぽけっと"];
static PLAYER_PROFILE: std::sync::OnceLock<std::sync::RwLock<[String; 3]>> = std::sync::OnceLock::new();

fn player_profile() -> &'static std::sync::RwLock<[String; 3]> {
    PLAYER_PROFILE.get_or_init(|| std::sync::RwLock::new(DEFAULT_PLAYER_PROFILE.map(str::to_owned)))
}

pub fn set_player_profile(values: [String; 3]) {
    *player_profile().write().unwrap_or_else(|error| error.into_inner()) = values;
}

/// The small SimpleStyle module shared by song select, difficulty, and game.
/// Loading it separately avoids decoding every gameplay texture for menus.
pub(crate) struct NameplateSkin {
    legacy_sheet: Option<Texture>,
    legacy_title: Option<Texture>,
    base: Option<Texture>,
    player: Option<Texture>,
    title_plate: Option<Texture>,
    dan_base: Option<Texture>,
    dan_title: [Option<Texture>; 2],
    module_scale: f32,
    position: (f32, f32),
    title_offset: (f32, f32),
    dan_offset: (f32, f32),
    name_offset: (f32, f32),
    title_font_size: f32,
    dan_font_size: f32,
    name_font_size: f32,
    name_normal: ((f32, f32), f32, f32),
    name_with_title: ((f32, f32), f32, f32),
    text_widths: [f32; 3],
    title_plate_offset: (f32, f32),
    text_colors: Option<(u32,u32)>,
    text_outline_scale: f32,
}

impl NameplateSkin {
    pub(crate) fn base_width(&self) -> Option<f32> {
        self.legacy_sheet
            .as_ref()
            .map(|texture| texture.width as f32)
            .or_else(|| {
                self.base
                    .as_ref()
                    .map(|texture| texture.width as f32 * self.module_scale)
            })
    }

    pub(crate) fn load(dir: &Path, config: &SkinConfig) -> Self {
        let local_module = dir.join("Modules/NamePlate/Textures");
        // Missing skin art remains missing. Shared characters/fonts/sounds
        // have their own explicit selectors; nameplate images do not.
        let module_scale = 1.0;
        let value = |key: &str| config.get(key).map(|value| (value, 1.0));
        let pair = |key: &str, default: (f32, f32)| {
            let (raw, scale) = value(key).unwrap_or(("", module_scale));
            let mut parts = raw
                .split(',')
                .filter_map(|value| value.trim().parse::<f32>().ok());
            (
                parts.next().unwrap_or(default.0) * scale,
                parts.next().unwrap_or(default.1) * scale,
            )
        };
        let single = |key: &str, default: f32| {
            value(key)
                .and_then(|(value, scale)| {
                    value
                        .split(',')
                        .next()
                        .and_then(|value| value.trim().parse::<f32>().ok())
                        .map(|value| value * scale)
                })
                .unwrap_or(default * module_scale)
        };
        let module_texture = |name: &str| texture::from_file(&local_module.join(name)).ok();
        let local_sheet = texture::from_file(&dir.join("Graphics/NamePlate.png")).ok();
        // Nameplate layout is independent of the character/game skin version.
        let legacy = config.format() == crate::config::SkinFormat::OpenTaiko05 ||
            (local_sheet.is_some() && !local_module.join("Base.png").is_file());
        // Current OpenTaiko's Lua nameplate reads its own Config.json, not
        // the legacy NamePlate_* INI keys. Use the config belonging to the
        // same module as the textures, including its resolution conversion.
        let json_root = dir;
        let json = (!legacy).then(|| {
            let path = json_root.join("Modules/NamePlate/Config.json");
            let bytes = std::fs::read(&path).ok()?;
            serde_json::from_slice::<serde_json::Value>(bytes.strip_prefix(&[0xef,0xbb,0xbf]).unwrap_or(&bytes))
                .map_err(|error| eprintln!("Nameplate config {}: {error}",path.display())).ok()
        }).flatten();
        let number = |section: &str, key: &str, fallback: f32| {
            json.as_ref().and_then(|v|v.get(section)?.get(key)?.as_f64())
                .filter(|v|v.is_finite()).map_or(fallback,|v|v as f32*module_scale)
        };
        let offset = |section: &str, fallback: (f32,f32)| (
            number(section,"offset_x",fallback.0),number(section,"offset_y",fallback.1));
        let base = module_texture("Base.png");
        let plate_scale = if legacy { local_sheet.as_ref().map_or(220.0/330.0,|t|t.width as f32/330.0) } else {
            base.as_ref().map_or(module_scale,|t|t.width as f32*module_scale/330.0)
        };
        let text_width = |key: &str, fallback: f32| value(key)
            .and_then(|(raw, scale)|raw.parse::<f32>().ok().map(|v|v*scale))
            .unwrap_or(fallback*plate_scale);
        Self {
            legacy_sheet: if legacy { local_sheet } else { None },
            legacy_title: legacy
                .then(|| {
                    texture::from_file(&dir.join("Graphics/9_NamePlateEffect/Title/0/0.png")).ok()
                })
                .flatten(),
            base,
            player: module_texture("1P.png"),
            title_plate: module_texture("Title/0/0.png"),
            dan_base: module_texture("Dan_Base.png"),
            dan_title: [module_texture("Title_Dan/0.png"), module_texture("Title_Dan/Clear.png")],
            module_scale,
            position: (
                single("Game_Taiko_NamePlate_X", 0.0),
                single("Game_Taiko_NamePlate_Y", 445.0),
            ),
            title_offset: offset("text_title",pair("NamePlate_Title_Offset", (186.0, 33.0))),
            dan_offset: offset("text_dan",pair("NamePlate_Dan_Offset", (103.0, 66.0))),
            name_offset: offset("text_name_full",pair("NamePlate_Name_Offset_Full", (216.0, 66.0))),
            title_font_size: number("font_title","size",single("NamePlate_Font_Title_Size", 16.0)),
            dan_font_size: number("font_dan","size",single("NamePlate_Font_Dan_Size", 18.0)),
            name_font_size: number("font_name_full","size",single("NamePlate_Font_Name_Size_WithTitle", 18.0)),
            name_normal: (offset("text_name_normal",pair("NamePlate_Name_Offset_Normal", (181.0,54.0))),
                number("font_name_normal","size",single("NamePlate_Font_Name_Size_Normal",22.0)),
                number("font_name_normal","maxsize",text_width("NamePlate_Name_Width_Normal",if legacy {330.0}else{240.0}))),
            name_with_title: (offset("text_name_withtitle",pair("NamePlate_Name_Offset_WithTitle", (181.0,66.0))),
                number("font_name_withtitle","size",single("NamePlate_Font_Name_Size_WithTitle",18.0)),
                number("font_name_withtitle","maxsize",text_width("NamePlate_Name_Width_Normal",if legacy {330.0}else{240.0}))),
            text_widths: [number("font_title","maxsize",text_width("NamePlate_Title_Width",240.0)),
                number("font_dan","maxsize",text_width("NamePlate_Dan_Width",100.0)),number("font_name_full","maxsize",text_width("NamePlate_Name_Width_Full",180.0))],
            title_plate_offset: offset("title_plate",(-3.0*module_scale,-3.0*module_scale)),
            text_colors: config.get("Text_ForeColor").map(|_|config.text_colors((0xFFFFFFFF,0xFF000000))),
            text_outline_scale: config.text_outline_scale(),
        }
    }

    pub(crate) fn draw(
        &self,
        frame: &mut Frame,
        gs: f32,
        x: f32,
        y: f32,
        font: Option<&mut GlyphFont>,
    ) {
        let profile = player_profile().read().unwrap_or_else(|error|error.into_inner());
        self.draw_profile(frame,gs,x,y,font,&profile);
    }

    fn draw_profile(&self, frame: &mut Frame, gs: f32, x: f32, y: f32,
        font: Option<&mut GlyphFont>, profile: &[String;3]) {
        let has_title = !profile[0].is_empty();
        let has_dan = !profile[1].is_empty();
        if self.legacy_sheet.is_none() {
            let texture_gs = gs * self.module_scale;
            let mut blit = |texture: &Texture, x: f32, y: f32| {
                texture.blit(
                    frame,
                    0,
                    0,
                    texture.width,
                    texture.height,
                    x * gs,
                    y * gs,
                    texture.width as f32 * texture_gs,
                    texture.height as f32 * texture_gs,
                );
            };
            if let Some(base) = &self.base {
                blit(base, x, y);
            }
            let upper: &[Option<Texture>] = if has_title { std::slice::from_ref(&self.title_plate) }
                else if has_dan { &self.dan_title } else { &[] };
            for title_plate in upper.iter().flatten() {
                blit(
                    title_plate,
                    x + self.title_plate_offset.0,
                    y + self.title_plate_offset.1,
                );
            }
            for texture in [self.dan_base.as_ref().filter(|_|has_title && has_dan), self.player.as_ref()].into_iter().flatten() {
                blit(texture, x, y);
            }
            if let Some(font) = font {
                self.draw_profile_titles(frame, gs, x, y, font, profile);
            }
            return;
        }
        if let Some(sheet) = &self.legacy_sheet {
            // CNamePlate.tNamePlateDraw, normal 1P TitleType/DanType zero.
            let cell_width = sheet.width;
            let cell_height = sheet.height / 12;
            if cell_height == 0 { return; }
            let cell = |frame: &mut Frame, source_y| {
                sheet.blit(
                    frame,
                    0,
                    source_y,
                    cell_width,
                    cell_height,
                    x * gs,
                    y * gs,
                    cell_width as f32 * gs,
                    cell_height as f32 * gs,
                )
            };
            cell(frame, 3 * cell_height);
            if let Some(title) = self.legacy_title.as_ref().filter(|_|has_title || has_dan) {
                title.blit(
                    frame,
                    0,
                    0,
                    title.width,
                    title.height,
                    (x - 2.0) * gs,
                    (y - 2.0) * gs,
                    title.width as f32 * gs,
                    title.height as f32 * gs,
                );
            }
            if has_title && has_dan {
                cell(frame, 7 * cell_height);
                cell(frame, 8 * cell_height);
            }
            cell(frame, 0);
            if let Some(font) = font {
                self.draw_profile_titles(frame, gs, x, y, font, profile);
            }
            cell(frame, 4 * cell_height + (3.0 * cell_height as f32 / 54.0).round() as usize);
            return;
        }
    }

    #[cfg(test)]
    fn draw_titles(&self, frame: &mut Frame, gs: f32, x: f32, y: f32, font: &mut GlyphFont) {
        let profile = player_profile().read().unwrap_or_else(|error| error.into_inner());
        self.draw_profile_titles(frame,gs,x,y,font,&profile);
    }

    fn draw_profile_titles(&self, frame: &mut Frame, gs: f32, x: f32, y: f32,
        font: &mut GlyphFont, profile: &[String;3]) {
        let has_title = !profile[0].is_empty();
        let has_dan = !profile[1].is_empty();
        // Script.lua uses the full font when a title exists, even without dan.
        let (name_offset, name_size, name_width) = match (has_title,has_dan) {
            (true,true) => (self.name_offset,self.name_font_size,self.text_widths[2]),
            (true,false) => (self.name_with_title.0,self.name_font_size,self.name_with_title.2),
            (false,true) => self.name_with_title,
            (false,false) => self.name_normal,
        };
        let upper = if has_title {profile[0].as_str()} else {profile[1].as_str()};
        for (text, offset, points, fill, edged, max_width) in [
            (upper, self.title_offset, self.title_font_size, if has_title {0xFF000000} else {0xFFFFFFFF}, !has_title,
                if has_title {self.text_widths[0]} else {self.name_normal.2}),
            (if has_title && has_dan {profile[1].as_str()} else {""}, self.dan_offset, self.dan_font_size, 0xFFFFFFFF, true, self.text_widths[1]),
            (profile[2].as_str(), name_offset, name_size, 0xFFFFFFFF, true, name_width),
        ] {
            let fill = self.text_colors.map_or(fill, |colors|colors.0);
            crate::fonts::draw_panel_text(font,frame,text,(x+offset.0,y+offset.1),(0.5,0.5),
                points,max_width,(fill,self.text_colors.map_or(0xFF000000,|colors|colors.1)),
                if edged {self.text_outline_scale} else {0.0},gs);
        }
    }

    pub(crate) fn position(&self) -> (f32, f32) {
        self.position
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pocket_simple_keeps_its_plate_background_in_all_four_profile_states() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/pocket-simple");
        let skin=NameplateSkin::load(&root,&SkinConfig::load(&root).unwrap());
        for (title,dan) in [("H","H"),("H",""),("","H"),("","")] {
            let mut pixels=vec![0;250*80];
            skin.draw_profile(&mut Frame::new(&mut pixels,250,80),1.0,5.0,5.0,None,&[title.into(),dan.into(),"H".into()]);
            assert!(pixels.iter().filter(|p|**p==0xFFFFFFFF).count()>5000,
                "plate base must not disappear with title={title:?} dan={dan:?}");
        }
    }
    #[test]
    fn optional_title_and_dan_select_the_source_text_and_plate_layouts() {
        let root=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko");
        let mut skin=NameplateSkin::load(&root,&SkinConfig::load(&root).unwrap());
        skin.title_offset=(50.0,80.0);skin.dan_offset=(150.0,80.0);skin.name_offset=(250.0,80.0);
        skin.name_with_title=((350.0,80.0),18.0,120.0);
        skin.name_normal=((450.0,130.0),22.0,160.0);
        let mut font=GlyphFont::from_file(&root.join("Fonts/NotoSansJP-Medium.ttf")).unwrap();
        for (title,dan,expected) in [("H","H",[true,true,true,false,false]),
            ("H","",[true,false,false,true,false]),("","H",[true,false,false,true,false]),
            ("","",[false,false,false,false,true])] {
            let profile=[title.into(),dan.into(),"H".into()];
            for gs in [1.0,0.75] {
                let mut pixels=vec![0;500*180];
                skin.draw_profile_titles(&mut Frame::new(&mut pixels,500,180),gs,0.0,0.0,&mut font,&profile);
                for (i,(x,y)) in [(50,80),(150,80),(250,80),(350,80),(450,130)].into_iter().enumerate(){
                    let top=((y-40) as f32*gs) as usize;
                    let bottom=(y as f32*gs) as usize;
                    let left=((x-30) as f32*gs) as usize;let right=((x+30) as f32*gs) as usize;
                    assert_eq!((top..bottom).any(|y|pixels[y*500+left..y*500+right].iter().any(|p|p>>24!=0)),expected[i],
                        "title={title:?} dan={dan:?} gs={gs} region={i}");
                }
            }
        }
        // With text disabled, assert the upper plate and lower dan base independently.
        skin.legacy_sheet=None;skin.base=Some(Texture::solid(1,1,0xFF0000FF));skin.player=None;
        skin.title_plate=Some(Texture::solid(1,1,0xFFFFFFFF));skin.title_plate_offset=(7.0,0.0);
        skin.dan_title=[Some(Texture::solid(1,1,0xFFFF0000)),None];
        skin.dan_base=Some(Texture::solid(1,1,0xFF00FF00));
        for (title,dan,base,upper) in [("H","H",0xFF00FF00,0xFFFFFFFF),("H","",0xFF0000FF,0xFFFFFFFF),
            ("","H",0xFF0000FF,0xFFFF0000),("","",0xFF0000FF,0)] {
            let mut pixels=vec![0;20];
            skin.draw_profile(&mut Frame::new(&mut pixels,20,1),1.0,0.0,0.0,None,&[title.into(),dan.into(),"H".into()]);
            assert_eq!(pixels[0],base);assert_eq!(pixels[7],upper);
        }
    }

    #[test]
    fn current_module_uses_its_own_json_layout_without_foreign_resolution() {
        let root = std::env::temp_dir().join(format!("tja-nameplate-json-{}-{}",std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let skin = root.join("skin");
        let module = skin.clone();
        std::fs::create_dir_all(module.join("Modules/NamePlate/Textures")).unwrap();
        std::fs::create_dir_all(&skin).unwrap();
        std::fs::write(module.join("SkinConfig.ini"),"Resolution=1920,1080\n").unwrap();
        std::fs::write(skin.join("SkinConfig.ini"),"Resolution=1280,720\nNamePlate_Name_Offset_Full=1,2\n").unwrap();
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/open-taiko/Modules/NamePlate/Textures/Base.png");
        std::fs::copy(source,module.join("Modules/NamePlate/Textures/Base.png")).unwrap();
        // Open-World Memories' Lua module layout (Config.json).
        let json = r#"{"font_name_full":{"size":18,"maxsize":180},
            "font_name_normal":{"size":22,"maxsize":240},"font_name_withtitle":{"size":18,"maxsize":240},
            "text_name_normal":{"offset_x":195,"offset_y":53},"text_name_withtitle":{"offset_x":199,"offset_y":68},
            "font_title":{"size":16,"maxsize":240},"font_dan":{"size":18,"maxsize":100},
            "text_name_full":{"offset_x":226,"offset_y":68},
            "text_title":{"offset_x":186,"offset_y":35},"text_dan":{"offset_x":103,"offset_y":68},
            "title_plate":{"offset_x":-3,"offset_y":-3}}"#;
        std::fs::write(module.join("Modules/NamePlate/Config.json"),json).unwrap();
        for resolution in ["1920,1080","1280,720"] {
            std::fs::write(skin.join("SkinConfig.ini"),format!("Resolution={resolution}\nNamePlate_Name_Offset_Full=1,2\n")).unwrap();
            let scale = 1.0;
            let config = SkinConfig::load(&skin).unwrap();
            let plate = NameplateSkin::load(&skin,&config);
            assert_eq!(plate.name_offset,(226.0*scale,68.0*scale),"Lua Config.json is authoritative over legacy INI offsets");
            assert_eq!(plate.title_offset,(186.0*scale,35.0*scale));
            assert_eq!(plate.dan_offset,(103.0*scale,68.0*scale));
            assert_eq!(plate.name_font_size,18.0*scale);
            assert_eq!(plate.name_normal,((195.0*scale,53.0*scale),22.0*scale,240.0*scale));
            assert_eq!(plate.name_with_title,((199.0*scale,68.0*scale),18.0*scale,240.0*scale));
            assert_eq!(plate.text_widths,[240.0*scale,100.0*scale,180.0*scale]);
            assert_eq!(plate.title_plate_offset,(-3.0*scale,-3.0*scale));
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nameplate_text_matches_source_point_conversion_outline_and_horizontal_fit() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let skin = NameplateSkin::load(&root, &config);
        let path = root.join("Fonts/DF-MaruGothic-Pro-5.otf");
        let mut font = GlyphFont::from_file(&path).unwrap();
        let mut actual = vec![0; 400 * 100];
        skin.draw_titles(&mut Frame::new(&mut actual, 400, 100), 1.0, 0.0, 0.0, &mut font);
        let mut expected = vec![0; 400 * 100];
        let mut frame = Frame::new(&mut expected, 400, 100);
        let mut font = GlyphFont::from_file(&path).unwrap();
        // Source 720p INI sizes 11/12/12; Skia pt*1.3 and stroke width 8/30
        // (half of that stroke extends outside the glyph); fit only horizontally.
        for (text, x, y, size, width, fill, radius) in [
            ("初心者", 124.0, 22.0, 14.3, 160.0, 0xFF000000, 0.0),
            ("新人", 69.0, 44.0, 15.6, 100.0 * 220.0 / 330.0, 0xFFFFFFFF, 2.08),
            ("ぽけっと", 144.0, 44.0, 15.6, 120.0, 0xFFFFFFFF, 2.08),
        ] {
            let top = y - (font.body_height(size).ceil() + 25.0) / 2.0;
            let measured = font.measure_text(text, size);
            let scale_x = ((width / (measured.ceil() + 50.0)).min(1.0) * 1024.0).floor() / 1024.0;
            font.draw_outlined_text_scaled(&mut frame, text, x - measured * scale_x / 2.0, top, size, scale_x, fill, 0xFF000000, radius);
        }
        assert!(actual.iter().any(|&pixel| pixel == 0xFFFFFFFF));
        assert_eq!(actual, expected);
    }

    #[test]
    fn legacy_nameplate_uses_original_sheet_cells_instead_of_floating_text() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/jpn-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let mut skin = NameplateSkin::load(&root, &config);
        let sheet = skin.legacy_sheet.as_ref().expect("original NamePlate.png");
        assert_eq!(sheet.width, 220);
        assert!(sheet.height >= 12 * 54);
        assert!(skin.legacy_title.is_some());
        assert_eq!(skin.base_width(), Some(220.0));
        // Android's installed shared module can have a different resolution.
        // A present legacy sheet must remain authoritative even then.
        skin.base = Some(Texture::solid(330,81,0xFFFF00FF));
        skin.module_scale = 1.0;
        let mut pixels = vec![0; 1280 * 720];
        skin.draw(
            &mut Frame::new(&mut pixels, 1280, 720),
            1.0,
            36.0,
            615.0,
            None,
        );
        assert!(pixels.iter().filter(|pixel| **pixel != 0).count() > 5000);
        assert_eq!(pixels[700 * 1280 + 36], 0);
        assert!(pixels.chunks_exact(1280).all(|row| row[260..].iter().all(|&pixel| pixel == 0)),
            "legacy sheet must win over the wider fallback module");
    }

    #[test]
    fn current_skin_can_use_its_own_330_by_972_nameplate_sheet() {
        let root=std::env::temp_dir().join(format!("tja-own-sheet-{}",std::process::id()));
        std::fs::create_dir_all(root.join("Graphics")).unwrap();
        std::fs::write(root.join("SkinConfig.ini"),"Resolution=1920,1080\n").unwrap();
        let mut pixels=vec![0u8;330*972*4];
        for y in 0..81 {for x in 0..330 {let i=(y*330+x)*4;pixels[i]=255;pixels[i+3]=255;}}
        let mut encoder=png::Encoder::new(std::fs::File::create(root.join("Graphics/NamePlate.png")).unwrap(),330,972);
        encoder.set_color(png::ColorType::Rgba);encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
        let config=SkinConfig::load(&root).unwrap();
        assert_eq!(config.format(),crate::config::SkinFormat::Current);
        let skin=NameplateSkin::load(&root,&config);
        assert_eq!(skin.base_width(),Some(330.0));
        let mut out=vec![0;400*100];
        skin.draw_profile(&mut Frame::new(&mut out,400,100),1.0,0.0,0.0,None,&[String::new(),String::new(),String::new()]);
        assert_eq!(out[80*400+329],0xFFFF0000);
        assert_eq!(out[81*400+329],0);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn missing_nameplate_images_are_not_borrowed_from_another_skin() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../app/src/main/assets/skins/akira-nijiiro");
        let config = SkinConfig::load(&root).unwrap();
        let skin = NameplateSkin::load(&root, &config);
        assert!(skin.base.is_none(), "the neighboring OpenTaiko module must not supply missing art");
        assert!(skin.player.is_none());
        assert!(skin.dan_base.is_none());
    }
}
