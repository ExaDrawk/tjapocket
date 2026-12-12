use super::*;

impl GameSkin {
    /// Load from a skin directory (SkinConfig.ini + includes + textures).
    pub fn load(dir: &std::path::Path) -> Result<GameSkin, String> {
        let scene = scene::SkinScene::load(dir, &[], 0)?;
        Self::load_with_scene(dir, &scene)
    }

    pub fn load_with_scene(
        dir: &std::path::Path,
        scene: &scene::SkinScene,
    ) -> Result<GameSkin, String> {
        Self::load_with_scene_packs(dir, scene, None, None)
    }

    pub fn load_with_scene_packs(
        dir: &std::path::Path,
        scene: &scene::SkinScene,
        notes_pack: Option<u32>,
        judges_pack: Option<u32>,
    ) -> Result<GameSkin, String> {
        let config = SkinConfig::load(dir)?;
        let (cw, ch) = config.size2("Game_Notes_Size", (195, 195));
        let notes_packs =
            PackFiles::for_pack(&dir.join("Graphics/5_Game/Notes Skin (Taiko)"), notes_pack);
        let has_notes_pack = notes_packs.selected.is_some();
        let notes_animated = !has_notes_pack && config.int2("Game_Notes_Anime", 1) != 0;
        let (notes, pack_swap, pack_adlib, pack_kusu, pack_fuse) = if has_notes_pack {
            modern_taiko_atlas(&notes_packs, (cw, ch))?
        } else {
            (
                texture::from_file(&dir.join("Graphics/5_Game/Notes.png"))
                    .map_err(|e| e.to_string())?,
                None,
                None,
                None,
                None,
            )
        };
        let flying_notes_frame = notes_packs
            .file("Definition.json")
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|json| {
                json.get("FlyingNotesFrame")
                    .and_then(|value| value.as_u64())
            })
            .map_or(3, |value| value.min(usize::MAX as u64) as usize);
        let mine = texture::from_file(&dir.join("Graphics/5_Game/Mine.png")).ok();
        let swap =
            pack_swap.or_else(|| texture::from_file(&dir.join("Graphics/5_Game/Swap.png")).ok());
        let adlib =
            pack_adlib.or_else(|| texture::from_file(&dir.join("Graphics/5_Game/Adlib.png")).ok());
        let kusu =
            pack_kusu.or_else(|| texture::from_file(&dir.join("Graphics/5_Game/Kusu.png")).ok());
        let fuse_roll = if has_notes_pack {
            pack_fuse
        } else {
            texture::from_file(&dir.join("Graphics/5_Game/FuseRoll.png")).ok()
        };
        let judge_packs =
            PackFiles::for_pack(&dir.join("Graphics/5_Game/Judges Skin"), judges_pack);
        let judge = if judge_packs.selected.is_some() {
            judge_packs.texture("Judge.png")
        } else {
            texture::from_file(&dir.join("Graphics/5_Game/Judge.png")).ok()
        };
        let judge_rows = judge_packs
            .file("Definition.json")
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|json| json.get("JudgeFrames").and_then(|v| v.as_u64()))
            .unwrap_or(5)
            .clamp(1, 64) as usize;
        let lane =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Main.png")).ok();
        let lane_gogo =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_GoGo.png")).ok();
        let lane_sub =
            texture::from_file(&dir.join("Graphics/5_Game/12_Lane/Background_Sub.png")).ok();
        let bar = texture::from_file(&dir.join("Graphics/5_Game/Bar.png")).ok();
        let senotes = texture::from_file(&dir.join("Graphics/5_Game/SENotes.png")).ok();
        let senotes_extension =
            texture::from_file(&dir.join("Graphics/5_Game/SENotes_Extension.png")).ok();
        let (senote_w, senote_h) = config.size2("Game_SENote_Size", (204, 45));
        let senote_offset = {
            let get = |key: &str| -> f32 {
                config
                    .get(key)
                    .and_then(|v| v.split(',').next())
                    .and_then(|v| v.trim().parse().ok())
                    .unwrap_or(0.0)
            };
            (get("Game_SENotes_Offset_X"), get("Game_SENotes_Offset_Y"))
        };
        let notes_flash_cell = config.size2("Game_Effect_NotesFlash", (270, 270));
        let notes_flash_frames = config
            .get("Game_Effect_NotesFlash")
            .and_then(|value| value.split(',').nth(2))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(16)
            .max(1);
        let config_single = |key: &str, default: f32| -> f32 {
            config
                .get(key)
                .and_then(|v| v.split(',').next())
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(default)
        };
        let config_point = |x_key: &str, y_key: &str, default: (f32, f32)| -> (f32, f32) {
            (
                config_single(x_key, default.0),
                config_single(y_key, default.1),
            )
        };
        let hit_blend = |key: &str| configured_blend_mode(config.get(key));
        let flying_notes_start = config_point(
            "Game_Effect_FlyingNotes_StartPoint_X",
            "Game_Effect_FlyingNotes_StartPoint_Y",
            (621.0, 390.0),
        );
        let config_pair = |key: &str, default: (f32, f32)| -> (f32, f32) {
            let values: Vec<f32> = config
                .get(key)
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            (
                values.first().copied().unwrap_or(default.0),
                values.get(1).copied().unwrap_or(default.1),
            )
        };
        let result_number_interval = config_pair("Result_Number_Interval", (33.0, 0.0));
        let result_number = texture::from_file(&dir.join("Graphics/6_Result/Number.png")).ok();
        let result_number_large_row = result_number.as_ref().is_some_and(|t| {
            t.pixels[t.width * (t.height / 2)..]
                .iter()
                .any(|pixel| pixel >> 24 != 0)
        });
        let SkinFonts {
            main: title_font,
            boxed: genre_font,
        } = SkinFonts::load(dir, &config);
        // Returns the script and whether it is the app-owned legacy fallback.
        let background_script = |section: &str, legacy_source: &str| -> (Option<LuaScript>, bool) {
            let set = if section == "Up" {
                scene.up.as_deref()
            } else {
                scene.down.as_deref()
            };
            let authored = scene.asset(
                dir,
                &format!("5_Background/Normal/{section}"),
                set,
                "Script.lua",
            );
            if authored.is_file() {
                return (LuaScript::load(&authored).ok(), false);
            }
            let legacy = dir.join("Graphics/5_Game/5_Background/0");
            let required: &[&str] = if section == "Up" {
                &[
                    "1P_Up_1st.png",
                    "1P_Up_2nd.png",
                    "1P_Up_3rd.png",
                    "Clear_Up_1st.png",
                    "Clear_Up_2nd.png",
                    "Clear_Up_3rd.png",
                ]
            } else {
                &["Down.png", "Down_Clear.png", "Down_Scroll.png"]
            };
            let script = (config.format() == crate::config::SkinFormat::OpenTaiko05
                && config.resolution() == (1280.0, 720.0)
                && required.iter().all(|name| legacy.join(name).is_file()))
            .then(|| LuaScript::from_source(&legacy.join("Script.lua"), legacy_source).ok())
            .flatten();
            (script, true)
        };
        // OpenTaiko 0.5 animated this legacy layout in engine code, so those
        // skins have no script.  The fallback source is app-owned and keyed
        // only by folder structure; it never reads another skin's files.
        let (background_up_script, _) =
            background_script("Up", include_str!("legacy_background_up.lua"));
        let (background_down_script, background_down_legacy) =
            background_script("Down", include_str!("legacy_background_down.lua"));
        let dan_script = |section: &str, selected: Option<&str>| {
            let root = dir.join("Graphics/5_Game/5_Background/Dan").join(section);
            if let Some(path) = selected
                .map(|name| root.join(name).join("Script.lua"))
                .filter(|path| path.is_file())
            {
                return Some(path);
            }
            let mut scripts = std::fs::read_dir(root)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| entry.path().join("Script.lua"))
                .filter(|path| path.is_file())
                .collect::<Vec<_>>();
            scripts.sort();
            if scripts.is_empty() {
                None
            } else {
                let salt = if section == "Up" { 0 } else { 1 };
                let index = (scene.seed.wrapping_add(salt) % scripts.len() as u64) as usize;
                Some(scripts.swap_remove(index))
            }
        };
        let dan_background_up_path = dan_script("Up", scene.dan_up.as_deref());
        let dan_background_down_path = dan_script("Down", scene.dan_down.as_deref());
        // OpenTaiko 0.5 skins keep these textures together in 5_Background/0.
        let background_texture = |section: &str, name: &str| {
            texture::from_file(&game_background_texture_path(dir, section, name)).ok()
        };
        // An empty/null MOB set disables the optional actor.
        let mob_script = if scene.has_preset && scene.mob.is_none() {
            None
        } else {
            LuaScript::load(&scene.asset(dir, "3_Mob", scene.mob.as_deref(), "Script.lua")).ok()
        };
        // CActImplFooter loads `8_Footer/{n}.png`; OpenTaiko picks randomly,
        // this takes the first name deterministically ("0.png" in real skins).
        let footer = if scene.has_preset && scene.footer.is_none() {
            None
        } else if let Some(set) = scene.footer.as_deref() {
            texture::from_file(
                &dir.join("Graphics/5_Game/8_Footer")
                    .join(format!("{set}.png")),
            )
            .ok()
        } else {
            let footer_dir = dir.join("Graphics/5_Game/8_Footer");
            let first_png = std::fs::read_dir(&footer_dir).ok().and_then(|entries| {
                let mut names: Vec<_> = entries
                    .flatten()
                    .filter(|entry| {
                        entry
                            .path()
                            .extension()
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
                    })
                    .map(|entry| entry.file_name())
                    .collect();
                names.sort();
                names.first().map(|name| footer_dir.join(name))
            });
            first_png.and_then(|path| texture::from_file(&path).ok())
        };
        // CActImplDancer: legacy `2_Dancer/{1..}/{p}.png` strips with the
        // SkinConfig `Game_Dancer_*` keys. The OpenTaiko 0.6
        // `{set}/DancerConfig.txt` sets are absent from both bundled skins
        // (SimpleStyle's `2_Dancer/0` only holds an EMPTY marker), which
        // keeps the actor absent exactly like OpenTaiko's missing preset.
        let dancer = if scene.has_preset && scene.dancer.is_none() {
            None
        } else {
            load_dancer_actor_with_scene(dir, &config, scene.dancer.as_deref())
        };
        // Resolve the original legacy tree or current character set once,
        // shared with balloon, kusudama and result loaders.
        let chara = load_chara_actor(dir, &config);
        let lane_pos = (
            config_single("Game_Lane_X", 499.0),
            config_single("Game_Lane_Y", 287.0),
        );
        let lane_sub_pos = config_point(
            "Game_Lane_Sub_X",
            "Game_Lane_Sub_Y",
            (lane_pos.0, lane_pos.1 + 201.0),
        );
        let judge_move = {
            let raw = config.get("Game_Judge_Move");
            let parts: Vec<f32> = raw
                .map(|v| {
                    v.split(',')
                        .map(|s| s.trim().parse().unwrap_or(0.0))
                        .collect()
                })
                .unwrap_or_default();
            (
                parts.first().copied().unwrap_or(0.0),
                parts.get(1).copied().unwrap_or(20.0),
            )
        };
        let judge_pos = (
            config_single("Game_Judge_X", 554.0),
            config_single("Game_Judge_Y", 234.0),
        );
        let combo_pos = (
            config_single("Game_Taiko_Combo_X", 401.0),
            config_single("Game_Taiko_Combo_Y", 401.0),
        );
        let combo_padding = {
            let values: Vec<f32> = config
                .get("Game_Taiko_Combo_Padding")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            (
                values.first().copied().unwrap_or(60.0),
                values.get(1).copied().unwrap_or(60.0),
                values.get(2).copied().unwrap_or(60.0),
            )
        };
        let combo_scale = {
            let values: Vec<f32> = config
                .get("Game_Taiko_Combo_Scale")
                .map(|value| {
                    value
                        .split(',')
                        .filter_map(|part| part.trim().parse().ok())
                        .collect()
                })
                .unwrap_or_default();
            [
                values.first().copied().unwrap_or(1.0),
                values.get(1).copied().unwrap_or(1.0),
                values.get(2).copied().unwrap_or(0.9),
            ]
        };
        let combo_ex_pos = (
            config_single("Game_Taiko_Combo_Ex_X", combo_pos.0),
            config_single("Game_Taiko_Combo_Ex_Y", combo_pos.1),
        );
        let combo_ex4_pos = (
            config_single("Game_Taiko_Combo_Ex4_X", combo_ex_pos.0),
            config_single("Game_Taiko_Combo_Ex4_Y", combo_ex_pos.1),
        );
        let combo_text_pos = (
            config_single("Game_Taiko_Combo_Text_X", combo_pos.0),
            config_single("Game_Taiko_Combo_Text_Y", combo_pos.1),
        );
        if config_single("Game_Gauge_Rainbow_Timer", 50.0) <= 1.0 {
            return Err("Game_Gauge_Rainbow_Timer must be greater than 1".into());
        }
        let mut skin = GameSkin {
            runner: runner::Runner::load(dir, scene.runner.as_deref(), config.resolution().0),
            format: config.format(),
            notes,
            mine,
            swap,
            adlib,
            kusu,
            fuse_roll,
            judge,
            judge_rows,
            lane,
            lane_background_opacity: 255,
            lane_gogo,
            gogo_effects: gogo::GogoEffects::load(dir, &config),
            score_rank_popup: score_rank::ScoreRankPopup::load(dir, &config),
            lane_flashes: ["Red.png", "Blue.png", "Yellow.png"].map(|name| {
                texture::from_file(&dir.join("Graphics/5_Game/12_Lane").join(name)).ok()
            }),
            branch_bases: ["Normal", "Expert", "Master"].map(|name| {
                texture::from_file(&dir.join(format!("Graphics/5_Game/12_Lane/Base_{name}.png")))
                    .ok()
            }),
            branch_texts: ["Normal", "Expert", "Master"].map(|name| {
                texture::from_file(&dir.join(format!("Graphics/5_Game/12_Lane/Text_{name}.png")))
                    .ok()
            }),
            lane_sub,
            bar_branch: texture::from_file(&dir.join("Graphics/5_Game/Bar_Branch.png")).ok(),
            level_change: ["LevelUp", "LevelDown"].map(|name| {
                texture::from_file(&dir.join(format!("Graphics/5_Game/6_Taiko/{name}.png"))).ok()
            }),
            level_change_pos: (
                parse_f32_single(config.get("Game_Taiko_LevelChange_X"), 311.),
                parse_f32_single(config.get("Game_Taiko_LevelChange_Y"), 154.),
            ),
            bar,
            senotes,
            senotes_extension,
            senote_cell: (senote_w, senote_h),
            senote_offset,
            chip_effect: notes_packs
                .texture("ChipEffect.png")
                .or_else(|| texture::from_file(&dir.join("Graphics/5_Game/ChipEffect.png")).ok()),
            soul_explosion: texture::from_file(
                &dir.join("Graphics/5_Game/7_Gauge/1P_Explosion.png"),
            )
            .ok(),
            notes_flash_cell,
            hit_bomb: notes_packs.texture("Hit/Bomb.png").or_else(|| {
                texture::from_file(&dir.join("Graphics/5_Game/10_Effects/Hit/Bomb.png")).ok()
            }),
            hit_explosion: notes_packs
                .hit_effect_path(dir, HitEffectTexture::Explosion)
                .and_then(|path| texture::from_file(&path).ok()),
            hit_explosion_big: notes_packs
                .hit_effect_path(dir, HitEffectTexture::ExplosionBig)
                .and_then(|path| texture::from_file(&path).ok()),
            hit_faces: ["Great", "Great_Big", "Good", "Good_Big"]
                .into_iter()
                .flat_map(|kind| {
                    let packs = notes_packs.clone();
                    (0..15).map(move |tick| {
                        packs
                            .texture(&format!("Hit/{kind}/{tick}.png"))
                            .or_else(|| {
                                texture::from_file(
                                    &dir.join("Graphics/5_Game/10_Effects/Hit")
                                        .join(format!("{kind}/{tick}.png")),
                                )
                                .ok()
                            })
                    })
                })
                .collect(),
            hit_face_center: (
                config_single("Game_ScrollField_X", 523.0) + cw as f32 / 2.0,
                config_single("Game_ScrollField_Y", 287.0) + ch as f32 / 2.0,
            ),
            hit_explosion_pos: config_point(
                "Game_Effects_Hit_Explosion_X",
                "Game_Effects_Hit_Explosion_Y",
                (426.0, 189.0),
            ),
            hit_explosion_blend: hit_blend("Game_Effect_HitExplosion_AddBlend"),
            hit_explosion_big_blend: hit_blend("Game_Effect_HitExplosionBig_AddBlend"),
            notes_flash_frames,
            notes_flash_timer_ms: config_single("Game_Effect_NotesFlash_Timer", 20.0).max(1.0),
            flying_notes_start,
            flying_notes_endpoint: config_point(
                "Game_Effect_FlyingNotes_EndPoint_X",
                "Game_Effect_FlyingNotes_EndPoint_Y",
                (1833.0, 246.0),
            ),
            flying_notes_sine: config_single("Game_Effect_FlyingNotes_Sine", 330.0),
            flying_notes_timer_ms: config_single("Game_Effect_FlyingNotes_Timer", 4.0).max(1.0),
            lane_pos,
            lane_sub_pos,
            judge_move,
            judge_pos,
            notes_cell_w: cw,
            notes_cell_h: ch,
            judge_frame_blend: hit_blend("Game_JudgeFrame_AddBlend"),
            roll_color_mode: config.int2("Game_RollColorMode", 2),
            notes_animated,
            modern_notes_pack: has_notes_pack,
            flying_notes_frame,
            resolution: config.resolution(),
            combo: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo.png")).ok(),
            combo_big: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Big.png")).ok(),
            combo_midium: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Midium.png"))
                .ok(),
            combo_huge: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Huge.png"))
                .ok(),
            combo_cell: config.size2("Game_Taiko_Combo_Size", (60, 72)),
            combo_cell_ex: config.size2("Game_Taiko_Combo_Size_Ex", (40, 48)),
            combo_padding,
            combo_scale,
            combo_pos,
            combo_ex_pos,
            combo_ex4_pos,
            combo_text: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Text.png"))
                .ok(),
            combo_guides: [
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide0.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide1.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Guide2.png")).ok(),
            ],
            combo_effect: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Combo_Effect.png"))
                .ok(),
            combo_text_pos,
            taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/1P_Background.png"),
            )
            .ok(),
            tower_taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Tower_Background.png"),
            )
            .ok(),
            dan_taiko_background: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Dan_Background.png"),
            )
            .ok(),
            legacy_format: config.format() == crate::config::SkinFormat::OpenTaiko05,
            dan_legacy_up: if config.format() == crate::config::SkinFormat::OpenTaiko05 {
                (0..6)
                    .filter_map(|i| {
                        texture::from_file(
                            &dir.join(format!("Graphics/5_Game/5_Background/1/{i}.png")),
                        )
                        .ok()
                    })
                    .collect()
            } else {
                Vec::new()
            },
            dan_certificate_background: texture::from_file(
                &dir.join("Graphics/5_Game/17_DanC/Background.png"),
            )
            .ok(),
            dan_certificate_screen: texture::from_file(
                &dir.join("Graphics/5_Game/17_DanC/Screen.png"),
            )
            .ok(),
            dan_certificate_exams: DanCertificateExams::load(dir, &config),
            taiko_base: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Base.png")).ok(),
            taiko_don: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Don.png")).ok(),
            taiko_ka: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Ka.png")).ok(),
            taiko_frame: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/1P_Frame.png")).ok(),
            tower_taiko_frame: texture::from_file(
                &dir.join("Graphics/5_Game/6_Taiko/Tower_Frame.png"),
            )
            .ok(),
            gauge_rainbow: load_numbered_frames(&dir.join("Graphics/5_Game/7_Gauge/Rainbow")),
            gauge_flash: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Flash.png")).ok(),
            gauge_rainbow_timer: config_single("Game_Gauge_Rainbow_Timer", 50.0) as f64,
            gauge_line: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P_Line.png")).ok(),
            gauge_norma_base: texture::from_file(
                &dir.join("Graphics/5_Game/7_Gauge/Norma_Base.png"),
            )
            .ok(),
            dan_gauge: ["1P_Dan_Base", "1P_Dan", "1P_Dan_Clear_Base", "1P_Dan_Clear"].map(|name| {
                texture::from_file(&dir.join(format!("Graphics/5_Game/7_Gauge/{name}.png"))).ok()
            }),
            dan_gauge_active: false,
            gauge_killzone: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Killzone.png"))
                .ok(),
            gauge_type: tja_core::GaugeType::Normal,
            gauge_norma: 80.,
            gauge_base: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P_Base.png")).ok(),
            gauge: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/1P.png")).ok(),
            score: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Score.png")).ok(),
            judge_meter: texture::from_file(&dir.join("Graphics/5_Game/Judge_Meter.png")).ok(),
            result_number,
            result_number_large_row,
            judge_meter_pos: config_pair("Game_Judge_Meter", (0.0, 540.0)),
            judge_count_pos: [
                config_pair("Game_Judge_Meter_Perfect", (153.0, 741.0)),
                config_pair("Game_Judge_Meter_Good", (153.0, 798.0)),
                config_pair("Game_Judge_Meter_Miss", (153.0, 855.0)),
                config_pair("Game_Judge_Meter_Roll", (153.0, 951.0)),
            ],
            judge_rate_pos: [
                config_pair("Game_Judge_Meter_HitRate", (309.0, 654.0)),
                config_pair("Game_Judge_Meter_PerfectRate", (309.0, 741.0)),
                config_pair("Game_Judge_Meter_GoodRate", (309.0, 798.0)),
                config_pair("Game_Judge_Meter_MissRate", (309.0, 855.0)),
            ],
            result_number_interval,
            mod_icons: mod_icons::ModIcons::load(dir, &config),
            auto_icon: texture::from_file(&dir.join("Graphics/5_Game/21_ModIcons/Auto.png")).ok(),
            // OpenTaiko reads Game_Taiko_ModIcons_X/Y as per-player arrays
            // (CSkin.cs defaults 80,80 / 236,426).
            auto_icon_pos: config_point(
                "Game_Taiko_ModIcons_X",
                "Game_Taiko_ModIcons_Y",
                (120.0, 354.0),
            ),
            score_add: texture::from_file(&dir.join("Graphics/5_Game/6_Taiko/Score_1P.png")).ok(),
            score_add_pos: config_point("Game_Score_Add_X", "Game_Score_Add_Y", (20.0, 186.0)),
            score_add_plus: config.int2("Game_Score_Add_Plus", 0) != 0,
            judge_overlap: config.int2("Game_Judge_Overlap", 1) != 0,
            course_symbols: [
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Easy.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Normal.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Hard.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Oni.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Edit.png")).ok(),
                // CActImplMtaiko draws Couse_Symbol[course] for Dan/Tower too.
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Dan.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Tower.png")).ok(),
            ],
            course_symbol_pos: (
                config_single("Game_CourseSymbol_X", -6.0),
                config_single("Game_CourseSymbol_Y", 350.0),
            ),
            course_symbol_backs: [
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Easy_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Normal_Back.png"))
                    .ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Hard_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Oni_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Edit_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Dan_Back.png")).ok(),
                texture::from_file(&dir.join("Graphics/5_Game/4_CourseSymbol/Tower_Back.png")).ok(),
            ],
            course_symbol_back_pos: (
                config_single("Game_CourseSymbol_Back_X", 420.0),
                config_single("Game_CourseSymbol_Back_Y", -165.0),
            ),
            genre_template: texture::from_file(&dir.join("Graphics/5_Game/13_GENRE/Template.png"))
                .ok(),
            genre_songs: texture::from_file(&dir.join("Graphics/5_Game/13_GENRE/Songs.png")).ok(),
            title_font,
            genre_font,
            music_name_pos: config_point("Game_MusicName_X", "Game_MusicName_Y", (1890.0, 36.0)),
            music_name_max_width: config_single("Game_MusicName_MaxWidth", 990.0),
            music_name_font_size: config_single("Game_MusicName_FontSize", 41.0),
            panel_text_colors: {
                let defaults = config.text_colors((0xFFFFFFFF, 0xFF000000));
                (
                    config
                        .get("Game_MusicName_ForeColor")
                        .and_then(tja_render::ini::parse_hex_color)
                        .unwrap_or(defaults.0),
                    config
                        .get("Game_MusicName_BackColor")
                        .and_then(tja_render::ini::parse_hex_color)
                        .unwrap_or(defaults.1),
                )
            },
            chara_bounds: config
                .get("Game_Chara_Bounds")
                .map(|_| config.rect4("Game_Chara_Bounds", (0, 0, 0, 0)))
                .filter(|r| r.2 > 0 && r.3 > 0),
            genre_pos: config_point("Game_Genre_X", "Game_Genre_Y", (1523.0, 105.0)),
            genre_text_offset: {
                let values: Vec<f32> = config
                    .get("Game_GenreText_Offset")
                    .map(|value| {
                        value
                            .split(',')
                            .filter_map(|part| part.trim().parse().ok())
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    values.first().copied().unwrap_or(218.0),
                    values.get(1).copied().unwrap_or(35.0),
                )
            },
            genre_text_font_size: config_single("Game_GenreText_FontSize", 18.0),
            clear: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Clear.png")).ok(),
            clear_text_pos: config_point(
                "Game_Gauge_ClearText_X",
                "Game_Gauge_ClearText_Y",
                (1557.0, 216.0),
            ),
            clear_text_rect: config.rect4("Game_Gauge_ClearText_Rect", (0, 66, 87, 36)),
            clear_text_clear_rect: config
                .rect4("Game_Gauge_ClearText_Clear_Rect", (87, 66, 87, 36)),
            soul: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Soul.png")).ok(),
            soul_pos: config_point("Gauge_Soul_X", "Gauge_Soul_Y", (1776.0, 188.0)),
            soul_fire: texture::from_file(&dir.join("Graphics/5_Game/7_Gauge/Fire.png")).ok(),
            soul_fire_pos: config_point("Gauge_Soul_Fire_X", "Gauge_Soul_Fire_Y", (1668.0, 78.0)),
            nameplate: NameplateSkin::load(dir, &config),
            background_up_1st: background_texture("Up", "1P_Up_1st.png"),
            background_up_2nd: background_texture("Up", "1P_Up_2nd.png"),
            background_up_3rd: background_texture("Up", "1P_Up_3rd.png"),
            background_down: background_texture("Down", "Down.png"),
            background_down_scroll: background_texture("Down", "Down_Scroll.png"),
            taiko_background_pos: config_point(
                "Game_Taiko_Background_X",
                "Game_Taiko_Background_Y",
                (0.0, 276.0),
            ),
            taiko_pos: config_point("Game_Taiko_X", "Game_Taiko_Y", (308.0, 309.0)),
            taiko_frame_pos: config_point(
                "Game_Taiko_Frame_X",
                "Game_Taiko_Frame_Y",
                (494.0, 204.0),
            ),
            gauge_pos: config_point("Game_Gauge_X", "Game_Gauge_Y", (738.0, 216.0)),
            gauge_rect: config.rect4("Game_Gauge_Rect", (0, 0, 1050, 66)),
            score_pos: config_point("Game_Score_X", "Game_Score_Y", (38.0, 344.0)),
            score_cell: config.size2("Game_Score_Size", (39, 51)),
            score_padding: config_single("Game_Score_Padding", 32.0),
            background_up_script,
            background_down_script,
            background_down_legacy,
            course_is_dan: false,
            dan_background_up_path,
            dan_background_down_path,
            dan_background_active: false,
            mob_script,
            background_up_commands: Vec::new(),
            background_down_commands: Vec::new(),
            mob_commands: Vec::new(),
            background_up_script_textures: HashMap::new(),
            background_down_script_textures: HashMap::new(),
            mob_script_textures: HashMap::new(),
            background_up_sprite_slots: HashMap::new(),
            background_down_sprite_slots: HashMap::new(),
            mob_sprite_slots: HashMap::new(),
            kusudama_sprite_slots: HashMap::new(),
            background_sprite_assets: Vec::new(),
            static_background_sprite_slots: [None; 5],
            static_background_sprite_stream_enabled: false,
            training_background: None,
            training_background_ms: None,
            background_up_script_last_ms: None,
            background_down_script_last_ms: None,
            mob_script_last_ms: None,
            background_sprite_stream_disabled: false,
            mob_sprite_stream_disabled: false,
            footer,
            dancer,
            chara,
            puchi: puchi::PuchiChara::load(dir, &config),
            roll_skin: roll::RollSkin::load_with_packs(dir, &config, &notes_packs),
            kusudama: kusudama::KusudamaSkin::new_with_pack(dir, &notes_packs),
            tower_gameplay: TowerGameplaySkin::load(dir, &config),
            balloon_actor_active: false,
            balloon_actor: None,
            balloon_actor_offset: (0.0, 0.0),
            gameplay_background_cache: None,
            gameplay_background_overlay_cache: None,
            gameplay_static_cache: None,
            chara_host: None,
            chara_available: CharaAvailability::default(),
        };
        skin.prime_background_sprite_assets(dir);
        Ok(skin)
    }

    /// Training seeks and pauses its chart clock; visual actors keep their own
    /// continuous epoch. Ordinary gameplay retains the chart clock.
    pub(crate) fn animation_time_ms(&self, chart_ms: f64) -> f64 {
        self.training_background_ms.unwrap_or(chart_ms)
    }

    /// Training replaces the normal Lua scene before gameplay background assets are uploaded.
    pub fn activate_training(&mut self, root: &std::path::Path) {
        let config = SkinConfig::load(root).ok();
        let pair = |key: &str, default: (f32, f32)| {
            let mut parts = config
                .as_ref()
                .and_then(|c| c.get(key))
                .unwrap_or("")
                .split(',')
                .map(|v| v.trim().parse::<f32>().ok().filter(|v| v.is_finite()));
            (
                parts.next().flatten().unwrap_or(default.0),
                parts.next().flatten().unwrap_or(default.1),
            )
        };
        self.training_background = Some(TrainingBackgroundLayout {
            width: self.resolution.0,
            up_y: pair("Background_Scroll_Y", (0.0, 0.0)).0,
            down: pair("Game_Training_DownBG", (0.0, self.resolution.1 / 2.0)),
        });
        self.background_up_2nd = None;
        self.background_up_3rd = None;
        self.background_up_script = None;
        self.background_down_script = None;
        self.mob_script = None;
        self.mob_sprite_stream_disabled = true;
        self.footer = None;
        let mut paths = HashMap::new();
        self.static_background_sprite_slots = [None; 5];
        let mut load = |filename: &str, index: usize| {
            let path = root.join("Graphics/5_Game/19_Training").join(filename);
            let texture = texture::from_file(&path).ok()?;
            self.static_background_sprite_slots[index] = register_background_sprite_path(
                &path,
                &texture,
                root,
                &mut self.background_sprite_assets,
                &mut paths,
            );
            Some(texture)
        };
        self.background_up_1st = load("Background_Up.png", 0);
        self.background_down = load("Down.png", 3);
        // BigTaiko.png is a static Play/Pause guide, separate from the enabled
        // Android touch drum. Do not display duplicate transport instructions.
        self.background_down_scroll = None;
        self.static_background_sprite_stream_enabled = self
            .static_background_sprite_slots
            .iter()
            .any(Option::is_some);
        self.background_sprite_stream_disabled = !self.static_background_sprite_stream_enabled;
        if let Ok(t) = texture::from_file(&root.join("Graphics/5_Game/6_Taiko/Tokkun_Frame.png")) {
            self.taiko_frame = Some(t);
        }
        if let Ok(t) =
            texture::from_file(&root.join("Graphics/5_Game/6_Taiko/1P_Background_Tokkun.png"))
        {
            self.taiko_background = Some(t);
        }
        self.gameplay_background_cache = None;
        self.gameplay_background_overlay_cache = None;
        self.gameplay_static_cache = None;
    }

    fn prime_background_sprite_assets(&mut self, skin_root: &std::path::Path) {
        let mut path_slots = HashMap::new();
        if self.background_up_script.is_none() && self.background_down_script.is_none() {
            let static_backgrounds = [
                ("Up", "1P_Up_1st.png", self.background_up_1st.as_ref()),
                ("Up", "1P_Up_2nd.png", self.background_up_2nd.as_ref()),
                ("Up", "1P_Up_3rd.png", self.background_up_3rd.as_ref()),
                ("Down", "Down.png", self.background_down.as_ref()),
                (
                    "Down",
                    "Down_Scroll.png",
                    self.background_down_scroll.as_ref(),
                ),
            ];
            for (index, (section, filename, texture)) in static_backgrounds.into_iter().enumerate()
            {
                let Some(texture) = texture else { continue };
                let path = game_background_texture_path(skin_root, section, filename);
                self.static_background_sprite_slots[index] = register_background_sprite_path(
                    &path,
                    texture,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                );
            }
            self.static_background_sprite_stream_enabled = self
                .static_background_sprite_slots
                .iter()
                .any(Option::is_some);
            if self.static_background_sprite_stream_enabled {
                self.background_sprite_stream_disabled = false;
                self.mob_sprite_stream_disabled = true;
                return;
            }
        }
        let up_ok = if let Some(runtime_script) = &self.background_up_script {
            runtime_script.reload().is_ok_and(|mut probe| {
                prime_lua_background_assets(
                    &mut probe,
                    &mut self.background_up_commands,
                    &mut self.background_up_script_textures,
                    &mut self.background_up_sprite_slots,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                )
                .unwrap_or(false)
            })
        } else {
            false
        };
        let down_ok = up_ok
            && if let Some(runtime_script) = &self.background_down_script {
                runtime_script.reload().is_ok_and(|mut probe| {
                    prime_lua_background_assets(
                        &mut probe,
                        &mut self.background_down_commands,
                        &mut self.background_down_script_textures,
                        &mut self.background_down_sprite_slots,
                        skin_root,
                        &mut self.background_sprite_assets,
                        &mut path_slots,
                    )
                    .unwrap_or(false)
                })
            } else {
                false
            };
        if !down_ok || self.background_sprite_assets.is_empty() {
            self.background_sprite_stream_disabled = true;
            self.background_sprite_assets.clear();
            self.static_background_sprite_slots = [None; 5];
            self.static_background_sprite_stream_enabled = false;
            self.background_up_sprite_slots.clear();
            self.background_down_sprite_slots.clear();
            self.mob_sprite_stream_disabled = true;
            return;
        }
        // The mob rides the same uploaded texture set as the background
        // scripts, but a mob-specific failure must not disable the background
        // sprite stream (and vice versa).
        self.mob_sprite_stream_disabled = !if let Some(runtime_script) = &self.mob_script {
            runtime_script.reload().is_ok_and(|mut probe| {
                prime_lua_background_assets(
                    &mut probe,
                    &mut self.mob_commands,
                    &mut self.mob_script_textures,
                    &mut self.mob_sprite_slots,
                    skin_root,
                    &mut self.background_sprite_assets,
                    &mut path_slots,
                )
                .unwrap_or(false)
            })
        } else {
            false
        };
        if self.mob_sprite_stream_disabled {
            self.mob_sprite_slots.clear();
        }
    }

    pub fn prepare_kusudama_sprite_assets(&mut self, skin_root: &std::path::Path) {
        if !self.kusudama_sprite_slots.is_empty() {
            return;
        }
        let Some(effect) = self.kusudama.as_mut() else {
            return;
        };
        let Ok(assets) = effect.gpu_assets() else {
            return;
        };
        let Ok(root) = std::fs::canonicalize(skin_root) else {
            return;
        };
        if self.background_sprite_assets.len() + assets.len() > MAX_BACKGROUND_SPRITE_TEXTURES
            || assets.iter().any(|(_, path)| !path.starts_with(&root))
        {
            return;
        }
        for (filename, path) in assets {
            let relative = path.strip_prefix(&root).unwrap();
            let slot = self.background_sprite_assets.len() as u16;
            self.background_sprite_assets.push(BackgroundSpriteAsset {
                relative_path: relative.to_string_lossy().replace('\\', "/"),
                source_path: path,
                texture: None,
            });
            self.kusudama_sprite_slots.insert(filename, slot);
        }
    }

    pub fn background_sprite_asset_paths(&self) -> impl Iterator<Item = &str> {
        self.background_sprite_assets
            .iter()
            .map(|asset| asset.relative_path.as_str())
    }

    /// Emit the OpenTaiko gameplay background scripts as indexed GPU sprites.
    /// If a command needs a CPU-only operation, leave this session on the
    /// established pixel renderer rather than silently omitting that layer.
    #[allow(clippy::too_many_arguments)]
    pub fn write_gameplay_background_sprites(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.write_gameplay_background_sprites_impl(
            scale, now_ms, gauge, is_clear, bpm, true, &mut emit,
        )
    }

    /// Android composites Dancer, Footer, Character and Mob in its transparent
    /// actor bitmap above these GPU backdrops.
    pub fn write_gameplay_backdrop_sprites(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        self.write_gameplay_background_sprites_impl(
            scale, now_ms, gauge, is_clear, bpm, false, &mut emit,
        )
    }

    /// Copy the immutable part of the default gameplay background layout for
    /// producers that must not share this mutable skin renderer's lock.
    pub fn static_gameplay_background_sprite_writer(
        &self,
    ) -> Option<StaticGameplayBackgroundSpriteWriter> {
        self.static_background_sprite_stream_enabled.then_some(
            StaticGameplayBackgroundSpriteWriter {
                resolution_y: self.resolution.1,
                training: self.training_background,
                layers: self.static_gameplay_background_layers(),
            },
        )
    }

    pub(crate) fn static_gameplay_background_layers(
        &self,
    ) -> [Option<StaticGameplayBackgroundLayer>; 5] {
        [
            self.background_up_1st
                .as_ref()
                .map(|texture| StaticGameplayBackgroundLayer {
                    texture_slot: self.static_background_sprite_slots[0],
                    width: texture.width,
                    height: texture.height,
                }),
            self.background_up_2nd
                .as_ref()
                .map(|texture| StaticGameplayBackgroundLayer {
                    texture_slot: self.static_background_sprite_slots[1],
                    width: texture.width,
                    height: texture.height,
                }),
            self.background_up_3rd
                .as_ref()
                .map(|texture| StaticGameplayBackgroundLayer {
                    texture_slot: self.static_background_sprite_slots[2],
                    width: texture.width,
                    height: texture.height,
                }),
            self.background_down
                .as_ref()
                .map(|texture| StaticGameplayBackgroundLayer {
                    texture_slot: self.static_background_sprite_slots[3],
                    width: texture.width,
                    height: texture.height,
                }),
            self.background_down_scroll
                .as_ref()
                .map(|texture| StaticGameplayBackgroundLayer {
                    texture_slot: self.static_background_sprite_slots[4],
                    width: texture.width,
                    height: texture.height,
                }),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn write_gameplay_background_sprites_impl(
        &mut self,
        scale: f32,
        now_ms: f64,
        gauge: f32,
        is_clear: bool,
        bpm: f32,
        include_mob: bool,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let now_ms = self.animation_time_ms(now_ms);
        if self.static_background_sprite_stream_enabled {
            let mut emitted = 0;
            let complete = self.visit_static_game_background_sprites(
                scale,
                now_ms,
                &mut |texture, dynamic_texture_index, x, y| {
                    let Some(dynamic_texture_index) = dynamic_texture_index else {
                        return false;
                    };
                    emitted += 1;
                    emit(GameplaySpriteDraw {
                        texture: GameplaySpriteTexture::LuaBackground,
                        dynamic_texture_index: Some(dynamic_texture_index),
                        source: (0, 0, texture.width, texture.height),
                        destination: (
                            x,
                            y,
                            texture.width as f32 * scale,
                            texture.height as f32 * scale,
                        ),
                        opacity: 1.0,
                        tint: 0xFFFF_FFFF,
                        anchor_time_ms: now_ms as f32,
                        velocity: (0.0, 0.0),
                        rotation_degrees: 0.0,
                        flip_x: false,
                        blend_mode: BlendMode::Normal,
                    })
                },
            );
            return complete && emitted > 0;
        }
        if self.background_sprite_stream_disabled {
            return false;
        }

        let clears = [is_clear];
        let gauges = [gauge];
        let bpms = [bpm];
        let up_delta = background_delta_seconds(now_ms, &mut self.background_up_script_last_ms);
        let down_delta = background_delta_seconds(now_ms, &mut self.background_down_script_last_ms);
        let mut emitted = 0;

        let up_ok = if let Some(script) = self.background_up_script.as_mut() {
            write_lua_background_sprites(
                script,
                &mut self.background_up_commands,
                &mut self.background_up_script_textures,
                scale,
                &clears,
                &gauges,
                &bpms,
                &self.background_up_sprite_slots,
                up_delta,
                now_ms,
                &mut emitted,
                &mut emit,
            )
            .unwrap_or(false)
        } else {
            false
        };
        // Same gate as `draw_script_background`: a hidden legacy lower layer emits nothing and is not a failure.
        let down_hidden = self.background_down_script.is_some()
            && self.background_down_legacy
            && !legacy_down_visible(false, self.course_is_dan);
        let down_ok = if up_ok {
            if down_hidden {
                true
            } else if let Some(script) = self.background_down_script.as_mut() {
                write_lua_background_sprites(
                    script,
                    &mut self.background_down_commands,
                    &mut self.background_down_script_textures,
                    scale,
                    &clears,
                    &gauges,
                    &bpms,
                    &self.background_down_sprite_slots,
                    down_delta,
                    now_ms,
                    &mut emitted,
                    &mut emit,
                )
                .unwrap_or(false)
            } else {
                false
            }
        } else {
            false
        };

        if !down_ok || emitted == 0 {
            eprintln!(
                "tja-skin: background Script.lua command set is not hardware-renderable; keeping the CPU background renderer"
            );
            self.background_sprite_stream_disabled = true;
            return false;
        }

        // CActImplMob draws above the background scripts and below the lane,
        // so its sprites join the same background sprite stream after them. A
        // mob the GPU path cannot represent keeps rendering in the CPU
        // background bitmap instead of disabling the whole stream.
        // CAct演奏DrumsMob.cs:53: no mob on a Tower or a Dan song (0.5 format).
        if include_mob && !self.mob_sprite_stream_disabled && !self.legacy_dan_active() {
            let mob_delta = background_delta_seconds(now_ms, &mut self.mob_script_last_ms);
            let mob_ok = if let Some(script) = self.mob_script.as_mut() {
                write_lua_background_sprites(
                    script,
                    &mut self.mob_commands,
                    &mut self.mob_script_textures,
                    scale,
                    &clears,
                    &gauges,
                    &bpms,
                    &self.mob_sprite_slots,
                    mob_delta,
                    now_ms,
                    &mut emitted,
                    &mut emit,
                )
                .unwrap_or(false)
            } else {
                true
            };
            if !mob_ok {
                eprintln!(
                    "tja-skin: mob Script.lua command set is not hardware-renderable; keeping the CPU mob renderer"
                );
                self.mob_sprite_stream_disabled = true;
            }
        }
        true
    }
}
