use super::*;

#[test]
fn modern_background_receives_time_context_and_clear_transitions() {
    let source = r#"
        local tex, x, clear = nil, 0, 0
        function onStart() tex = TEXTURE:CreateTextureSync('bg.png') end
        function clearIn(player) clear = clear + 1 end
        function clearOut(player) clear = clear - 1 end
        function update(timestamp, state) x = x + fps.deltaTime * 10 + state.gauge[0]; if state.gogo[0] then x=x+100 end end
        function draw(state) tex:SetOpacity(0.5); tex:Draw(x, clear) end
    "#;
    let mut script = LuaScript::from_source(Path::new("./Script.lua"), source).unwrap();
    script
        .set_game_context(1, false, &[false], &[2.0], &[120.0])
        .unwrap();
    assert!(matches!(
        script.init().unwrap().as_slice(),
        [LuaDrawCommand::AddGraph { .. }]
    ));
    script.update(0.5).unwrap();
    let commands = script.draw().unwrap();
    assert!(commands
        .iter()
        .any(|c| matches!(c, LuaDrawCommand::SetOpacity { opacity, .. } if *opacity == 127.5)));
    assert!(commands
        .iter()
        .any(|c| matches!(c, LuaDrawCommand::DrawGraph { x, y, .. } if *x == 7.0 && *y == 0.0)));
    script
        .set_game_context(1, false, &[true], &[2.0], &[120.0])
        .unwrap();
    script.set_gogo_state(true).unwrap();
    script
        .set_game_context(1, false, &[true], &[2.0], &[120.0])
        .unwrap();
    script.update(0.0).unwrap();
    assert!(script
        .draw()
        .unwrap()
        .iter()
        .any(|c| matches!(c, LuaDrawCommand::DrawGraph { x, y, .. } if *x == 109.0 && *y == 1.0)));
    script
        .set_game_context(1, false, &[false], &[2.0], &[120.0])
        .unwrap();
    script.update(0.0).unwrap();
    assert!(script
        .draw()
        .unwrap()
        .iter()
        .any(|c| matches!(c, LuaDrawCommand::DrawGraph { y, .. } if *y == 0.0)));
}

#[test]
fn bundled_open_taiko_scripts_execute_without_unsafe_libraries() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko/Graphics/3_SongSelect");
    if !root.is_dir() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    let scripts = [
        root.join("AIBattle/Script.lua"),
        root.join("Difficulty_Select/ExToExtra/0/Script.lua"),
        root.join("Difficulty_Select/ExtraToEx/0/Script.lua"),
    ];
    for path in scripts {
        let mut script = LuaScript::load(&path).expect("bundled script loads");
        script.init().expect("init");
        script.update(1.0 / 60.0).expect("update");
        let commands = script.draw().expect("draw");
        assert!(
            !commands.is_empty(),
            "{} emitted no commands",
            path.display()
        );
    }
}

#[test]
fn open_taiko_game_script_context_matches_table_globals() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../OpenTaiko/OpenTaiko/System/Open-World Memories/Graphics/5_Game/3_Mob/0/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let mut script = LuaScript::load(&path).expect("bundled mob script loads");
    script
        .set_game_context(1, false, &[false], &[42.0], &[120.0])
        .expect("game context");
    script.init().expect("init calls GetTextureHeight");
    script.update(1.0 / 60.0).expect("update uses bpm[0]");
    script.draw().expect("draw");
}

#[test]
fn legacy_lower_background_waits_for_clear_and_preserves_200ms_fade() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/5_Game/5_Background/Normal/Down/0/Script.lua");
    if !path.is_file() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        if !path.is_file() {
            eprintln!("skip: the Open-World Memories script is not present");
            return;
        }
        return;
    }
    let mut script = LuaScript::load(&path).unwrap();
    script
        .set_game_context(1, false, &[false], &[79.0], &[120.0])
        .unwrap();
    script.init().unwrap();
    script.update(0.5).unwrap();
    let before = script.draw().unwrap();
    assert!(!before.iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Down_Scroll.png")));
    script
        .set_game_context(1, false, &[true], &[80.0], &[120.0])
        .unwrap();
    script.update(0.0).unwrap();
    let entry = script.draw().unwrap();
    assert!(entry.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 0.0 && filename == "Down_Scroll.png")));
    script.update(0.1).unwrap();
    let half = script.draw().unwrap();
    assert!(half.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 127.0 && filename == "Down_Scroll.png")));
    script.update(0.1).unwrap();
    let end = script.draw().unwrap();
    assert!(end.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 255.0 && filename == "Down_Scroll.png")));
    script
        .set_game_context(1, false, &[false], &[60.0], &[120.0])
        .unwrap();
    script.update(0.1).unwrap();
    assert!(script.draw().unwrap().iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Down_Scroll.png")));
}

#[test]
fn legacy_opentaiko05_clear_layers_hide_below_80_and_refade_from_zero() {
    // CStage演奏画面共通.cs:1641-1652 and 1666-1668 set and clear bIsAlreadyCleared;
    // CAct演奏Drums背景.cs:465-467 draws the upper clear layer at opacity 0 when not cleared.
    let cases = [
        (
            "Up",
            include_str!("../legacy_background_up.lua"),
            "Clear_Up_1st.png",
        ),
        (
            "Down",
            include_str!("../legacy_background_down.lua"),
            "Down_Clear.png",
        ),
    ];
    for (name, source, clear) in cases {
        let mut script = LuaScript::from_source(Path::new("./Script.lua"), source).unwrap();
        script.init().unwrap();
        // The clear layer's opacity in this frame, or None when it is not drawn.
        let clear_opacity = |script: &mut LuaScript, gauge: f32, delta: f32| -> Option<f32> {
            script
                .set_game_context(1, false, &[false], &[gauge], &[120.0])
                .unwrap();
            script.update(delta).unwrap();
            script
                .draw()
                .unwrap()
                .iter()
                .find_map(|command| match command {
                    LuaDrawCommand::SetOpacity { opacity, filename } if filename == clear => {
                        Some(*opacity)
                    }
                    _ => None,
                })
        };
        assert_eq!(
            clear_opacity(&mut script, 79.0, 0.5),
            None,
            "{name}: cleared below 80"
        );
        assert_eq!(
            clear_opacity(&mut script, 80.0, 0.0),
            Some(0.0),
            "{name}: clear fade starts at 80"
        );
        assert_eq!(
            clear_opacity(&mut script, 80.0, 0.1),
            Some(127.0),
            "{name}: clear fade midpoint"
        );
        assert_eq!(
            clear_opacity(&mut script, 79.0, 0.0),
            None,
            "{name}: clear must end below 80"
        );
        assert_eq!(
            clear_opacity(&mut script, 80.0, 0.0),
            Some(0.0),
            "{name}: re-clear fades from 0"
        );
        assert_eq!(
            clear_opacity(&mut script, 80.0, 0.1),
            Some(127.0),
            "{name}: re-clear midpoint"
        );
    }
}

#[test]
fn missing_script_graphs_are_cached_noops_like_opentaiko() {
    let dir = std::env::temp_dir().join(format!(
        "tjaskin_lua_missing_graph_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let png = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/open-taiko/Graphics/5_Game/6_Taiko/Don.png");
    if !png.is_file() {
        eprintln!("skip: the open-taiko asset is not present");
        return;
    }
    std::fs::copy(png, dir.join("present.png")).unwrap();
    let script_path = dir.join("Script.lua");
    std::fs::write(
        &script_path,
        "function init() func:AddGraph('present.png'); func:AddGraph('optional.png') end\n\
         function draw() func:DrawGraph(0, 0, 'present.png'); func:SetOpacity(128, 'optional.png'); func:DrawGraph(1, 0, 'optional.png') end\n",
    )
    .unwrap();
    let mut script = LuaScript::load(&script_path).unwrap();
    script.init().unwrap();
    let commands = script.draw().unwrap();
    let mut textures = std::collections::HashMap::new();
    let mut visible_graphs = Vec::new();
    script
        .visit_resolved_draws(&commands, 1.0, &mut textures, |draw| {
            if let ResolvedLuaDraw::Sprite { filename, .. } = draw {
                visible_graphs.push(filename.to_owned());
            }
        })
        .unwrap();
    assert_eq!(visible_graphs, ["present.png"]);
    assert!(script
        .missing_textures
        .lock()
        .unwrap()
        .contains("optional.png"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nijiiro_result_mountain_and_clouds_use_original_assets_and_skip_clock() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/jpn-nijiiro/Graphics/6_Result/Script.lua");
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    if !path.is_file() {
        eprintln!("skip: the jpn-nijiiro asset is not present");
        return;
    }
    let mut script = LuaScript::load(&path).unwrap();
    script
        .set_result_context(1, false, &[false], &[40.0])
        .unwrap();
    script.init().unwrap();
    script.update(2.0).unwrap();
    let commands = script.draw().unwrap();
    assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::DrawGraph { filename, .. } if filename == "Background_Mountain_0.png")));
    assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 0.0 && filename == "Background_1.png")));
    script
        .set_result_context(1, false, &[true], &[100.0])
        .unwrap();
    script.skip_anime().unwrap();
    script.update(0.1).unwrap();
    let commands = script.draw().unwrap();
    assert!(commands.iter().any(|command| matches!(command, LuaDrawCommand::SetOpacity { opacity, filename } if *opacity == 255.0 && filename == "Background_1.png")));
    let mut textures = std::collections::HashMap::new();
    let mut pixels = vec![0; 1280 * 720];
    let mut frame = tja_render::Frame::new(&mut pixels, 1280, 720);
    script
        .draw_commands(&mut frame, &commands, 1.0, &mut textures)
        .unwrap();
    assert!(frame.pixels.iter().any(|pixel| *pixel != 0));
}

#[test]
fn open_taiko_set_blend_mode_is_captured() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../OpenTaiko/OpenTaiko/System/Open-World Memories/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let mut script = LuaScript::load(&path).expect("bundled kusudama script loads");
    let init = script.init().expect("init");
    assert!(init.iter().any(|command| {
        matches!(
            command,
            LuaDrawCommand::SetBlendMode { mode, filename }
                if mode == "Add" && filename == "Effect_0.png"
        )
    }));
    script.update(1.0 / 60.0).expect("update");
    script.draw().expect("draw");
}

#[test]
fn sandbox_rejects_filesystem_and_path_escape() {
    let dir = std::env::temp_dir().join(format!("tjaskin_lua_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Script.lua");
    std::fs::write(&path, "func:AddGraph('../outside.png')").unwrap();
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let error = match LuaScript::load(&path) {
        Ok(_) => panic!("path escape was accepted"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("asset path rejected"));

    std::fs::write(&path, "dofile('outside.lua')").unwrap();
    let error = match LuaScript::load(&path) {
        Ok(_) => panic!("dofile was accepted"),
        Err(error) => error,
    };
    assert!(error.to_string().contains("attempt to call a nil value"));
}

#[test]
fn skin_require_is_cached_and_confined_to_the_selected_skin() {
    let dir = std::env::temp_dir().join(format!("tjaskin_modules_{}", std::process::id()));
    let script_dir = dir.join("Graphics/background");
    std::fs::create_dir_all(&script_dir).unwrap();
    std::fs::create_dir_all(dir.join("Modules/Lib/Core")).unwrap();
    std::fs::write(dir.join("SkinConfig.ini"), "Resolution=1280,720\n").unwrap();
    std::fs::write(script_dir.join("local.lua"), "return { value = 7 }").unwrap();
    std::fs::write(dir.join("Modules/Lib/local.lua"), "return { value = 99 }").unwrap();
    std::fs::write(
        dir.join("Modules/Lib/Core/value.lua"),
        "return { value = 11 }",
    )
    .unwrap();
    let path = script_dir.join("Script.lua");
    std::fs::write(
        &path,
        r#"
        local a, b = require('local'), require('local')
        assert(a == b and a.value == 7 and require('Core.value').value == 11)
        assert(load == nil and dofile == nil and package == nil)
        for _, name in ipairs({'../outside', 'Core/value', 'C:outside', 'Core..value'}) do
            assert(not pcall(require, name))
        end
        function draw() func:DrawNum(0, 0, a.value) end
    "#,
    )
    .unwrap();
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let mut script = LuaScript::load(&path).unwrap();
    assert!(script
        .draw()
        .unwrap()
        .iter()
        .any(|c| matches!(c, LuaDrawCommand::DrawNum { value, .. } if *value == 7.0)));
    std::fs::write(script_dir.join("cycle.lua"), "return require('cycle')").unwrap();
    std::fs::write(&path, "require('cycle')").unwrap();
    assert!(
        matches!(LuaScript::load(&path), Err(LuaScriptError::Runtime(message)) if message.contains("cyclic skin module"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn portable_asset_paths_accept_legacy_separators_without_relaxing_the_sandbox() {
    let dir = std::env::temp_dir().join(format!("lua-portable-path-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("folder")).unwrap();
    std::fs::write(dir.join("folder/asset.png"), b"path fixture").unwrap();
    assert_eq!(
        resolve_asset_path(&dir, "folder/asset.png").unwrap(),
        resolve_asset_path(&dir, r"folder\asset.png").unwrap()
    );
    for name in [
        r"..\asset.png",
        r"folder\..\asset.png",
        r"\asset.png",
        "../asset.png",
        "/asset.png",
        "C:asset.png",
    ] {
        assert!(
            matches!(
                resolve_optional_asset_path(&dir, name),
                Err(LuaScriptError::InvalidAssetName(_))
            ),
            "{name}"
        );
    }
}

#[test]
fn instruction_budget_stops_infinite_scripts() {
    let dir = std::env::temp_dir().join(format!("tjaskin_lua_loop_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Script.lua");
    std::fs::write(&path, "function update() while true do end end").unwrap();
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let mut script = LuaScript::load(&path).unwrap();
    script.init().unwrap();
    let error = script.update(0.016).unwrap_err();
    assert!(error.to_string().contains("instruction budget"));
}

#[test]
fn lua_colors_accept_normalized_and_byte_values() {
    assert_eq!(rgb_tint(1.0, 0.5, 0.0), 0xFFFF_8000);
    assert_eq!(rgb_tint(255.0, 128.0, 0.0), 0xFFFF_8000);
}

#[test]
fn background_rectangles_repeat_source_pixels_instead_of_disappearing() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let script = LuaScript::load(&path).unwrap();
    let colours = vec![0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF];
    let mut cache = std::collections::HashMap::from([(
        "a.png".into(),
        Texture::from_argb(2, 2, colours.clone()),
    )]);
    let commands = [LuaDrawCommand::DrawRectGraph {
        x: 0.0,
        y: 0.0,
        rect_x: 1.0,
        rect_y: 1.0,
        width: 5.0,
        height: 3.0,
        filename: "a.png".into(),
    }];
    let mut pixels = vec![0; 15];
    script
        .draw_commands(
            &mut Frame::new(&mut pixels, 5, 3),
            &commands,
            1.0,
            &mut cache,
        )
        .unwrap();
    for y in 0..3 {
        for x in 0..5 {
            assert_eq!(pixels[y * 5 + x], colours[((y + 1) % 2) * 2 + (x + 1) % 2]);
        }
    }
    let mut cache =
        std::collections::HashMap::from([("a.png".into(), Texture::solid(16, 16, 0xFFFF7898))]);
    let commands = [LuaDrawCommand::DrawRectGraph {
        x: 0.0,
        y: 0.0,
        rect_x: 0.0,
        rect_y: 0.0,
        width: 1920.0,
        height: 288.0,
        filename: "a.png".into(),
    }];
    let mut count = 0;
    script
        .visit_resolved_draws(&commands, 1.0, &mut cache, |resolved| {
            if let ResolvedLuaDraw::Sprite { draw, .. } = resolved {
                count += 1;
                assert_eq!(draw.destination, (0.0, 0.0, 1920.0, 288.0));
                assert_eq!(draw.source, (0, 0, 16, 16));
            }
        })
        .unwrap();
    assert_eq!(
        count, 1,
        "solid OpenTaiko upper background fits in one hardware command"
    );
}

#[test]
fn scaled_center_anchors_and_script_integer_coordinates_match_ctexture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let script = LuaScript::load(&path).unwrap();
    let mut cache =
        std::collections::HashMap::from([("a.png".to_owned(), Texture::solid(5, 3, 0xFFFFFFFF))]);
    let commands = [
        LuaDrawCommand::SetScale {
            x: 2.0,
            y: 3.0,
            filename: "a.png".into(),
        },
        LuaDrawCommand::DrawGraphCenter {
            x: 10.9,
            y: 13.9,
            filename: "a.png".into(),
        },
        LuaDrawCommand::DrawGraphRectCenter {
            x: 10.9,
            y: 13.9,
            rect_x: 1.0,
            rect_y: 1.0,
            width: 3.0,
            height: 1.0,
            filename: "a.png".into(),
        },
        LuaDrawCommand::DrawGraph {
            x: -3.9,
            y: -4.9,
            filename: "a.png".into(),
        },
        LuaDrawCommand::DrawRectGraph {
            x: 3.9,
            y: 4.9,
            rect_x: 1.0,
            rect_y: 1.0,
            width: 3.0,
            height: 1.0,
            filename: "a.png".into(),
        },
    ];
    let mut draws = Vec::new();
    script
        .visit_resolved_draws(&commands, 1.5, &mut cache, |command| {
            if let ResolvedLuaDraw::Sprite { draw, .. } = command {
                draws.push(draw);
            }
        })
        .unwrap();
    assert_eq!(
        draws[0].destination,
        (9.0, 15.0, 15.0, 13.5),
        "whole-image integer half then scale"
    );
    assert_eq!(
        draws[1].destination,
        (10.5, 17.25, 9.0, 4.5),
        "rect uses floating half then scale"
    );
    assert_eq!(draws[1].source, (1, 1, 3, 1));
    assert_eq!(
        draws[2].destination,
        (-4.5, -6.0, 15.0, 13.5),
        "truncate negative coordinates toward zero"
    );
    assert_eq!(draws[3].destination, (4.5, 6.0, 9.0, 4.5));
    let mut metadata = std::collections::HashMap::from([(
        "a.png".to_owned(),
        TextureMetadata {
            width: 5,
            height: 3,
            solid: true,
        },
    )]);
    let mut gpu_draws = Vec::new();
    script
        .visit_metadata_draws(&commands, 1.5, &mut metadata, |command| {
            if let ResolvedLuaDraw::Sprite { draw, .. } = command {
                gpu_draws.push(draw);
            }
        })
        .unwrap();
    assert_eq!(
        gpu_draws, draws,
        "GPU metadata and CPU pixels must share every transform"
    );
    let mut pixels = vec![0; 32 * 32];
    script
        .draw_commands(
            &mut Frame::new(&mut pixels, 32, 32),
            &commands[..2],
            1.0,
            &mut cache,
        )
        .unwrap();
    assert_eq!(pixels[10 * 32 + 6], 0xFFFFFFFF);
    assert_eq!(pixels[9 * 32 + 6], 0);
    assert_eq!(pixels[10 * 32 + 5], 0);
}

#[test]
fn lua_rotation_matches_ctexture_screen_direction_in_cpu_and_gpu_commands() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let script = LuaScript::load(&path).unwrap();
    // A different colour in each corner makes the rotation direction observable.
    let texture = Texture::from_argb(2, 2, vec![0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF]);
    let mut cache = std::collections::HashMap::from([("a.png".to_owned(), texture)]);
    let mut metadata = std::collections::HashMap::from([(
        "a.png".to_owned(),
        TextureMetadata {
            width: 2,
            height: 2,
            solid: true,
        },
    )]);
    for (angle, corners) in [
        (90.0, [0xFF00FF00, 0xFFFFFFFF, 0xFFFF0000, 0xFF0000FF]),
        (-90.0, [0xFF0000FF, 0xFFFF0000, 0xFFFFFFFF, 0xFF00FF00]),
    ] {
        let commands = [
            LuaDrawCommand::SetRotation {
                angle,
                filename: "a.png".into(),
            },
            LuaDrawCommand::DrawGraph {
                x: 3.0,
                y: 3.0,
                filename: "a.png".into(),
            },
        ];
        let mut cpu = Vec::new();
        script
            .visit_resolved_draws(&commands, 1.0, &mut cache, |command| {
                if let ResolvedLuaDraw::Sprite { draw, .. } = command {
                    cpu.push(draw);
                }
            })
            .unwrap();
        let mut gpu = Vec::new();
        script
            .visit_metadata_draws(&commands, 1.0, &mut metadata, |command| {
                if let ResolvedLuaDraw::Sprite { draw, .. } = command {
                    gpu.push(draw);
                }
            })
            .unwrap();
        assert_eq!(cpu, gpu);
        assert_eq!(gpu[0].rotation_degrees, -angle);
        let mut pixels = vec![0; 8 * 8];
        script
            .draw_commands(
                &mut Frame::new(&mut pixels, 8, 8),
                &commands,
                1.0,
                &mut cache,
            )
            .unwrap();
        assert_eq!(
            [
                pixels[3 * 8 + 3],
                pixels[3 * 8 + 4],
                pixels[4 * 8 + 3],
                pixels[4 * 8 + 4]
            ],
            corners,
            "Lua angle {angle}"
        );
    }
}

#[test]
fn signed_lua_scales_match_the_source_quad_for_all_draw_anchors_and_rotation() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let script = LuaScript::load(&path).unwrap();
    let texture = Texture::from_argb(
        3,
        3,
        (1..=9)
            .map(|value| 0xFF000000 | (value * 0x00170B05))
            .collect(),
    );
    let mut cache = std::collections::HashMap::from([("a.png".to_owned(), texture.clone())]);
    let mut metadata = std::collections::HashMap::from([(
        "a.png".to_owned(),
        TextureMetadata {
            width: 3,
            height: 3,
            solid: true,
        },
    )]);
    for (scale_x, scale_y) in [(2.0, 4.0), (-2.0, 4.0), (2.0, -4.0), (-2.0, -4.0)] {
        for angle in [0.0f32, 90.0, 37.0] {
            for api in 0..4 {
                let crop = api >= 2;
                let centered = api % 2 == 1;
                let draw = match api {
                    0 => LuaDrawCommand::DrawGraph {
                        x: 16.9,
                        y: 16.9,
                        filename: "a.png".into(),
                    },
                    1 => LuaDrawCommand::DrawGraphCenter {
                        x: 16.9,
                        y: 16.9,
                        filename: "a.png".into(),
                    },
                    2 => LuaDrawCommand::DrawRectGraph {
                        x: 16.9,
                        y: 16.9,
                        rect_x: 1.0,
                        rect_y: 1.0,
                        width: 2.0,
                        height: 2.0,
                        filename: "a.png".into(),
                    },
                    _ => LuaDrawCommand::DrawGraphRectCenter {
                        x: 16.9,
                        y: 16.9,
                        rect_x: 1.0,
                        rect_y: 1.0,
                        width: 2.0,
                        height: 2.0,
                        filename: "a.png".into(),
                    },
                };
                let commands = [
                    LuaDrawCommand::SetScale {
                        x: scale_x,
                        y: scale_y,
                        filename: "a.png".into(),
                    },
                    LuaDrawCommand::SetRotation {
                        angle,
                        filename: "a.png".into(),
                    },
                    draw,
                ];
                let mut cpu = Vec::new();
                let mut gpu = Vec::new();
                script
                    .visit_resolved_draws(&commands, 1.0, &mut cache, |resolved| {
                        if let ResolvedLuaDraw::Sprite { draw, .. } = resolved {
                            cpu.push(draw);
                        }
                    })
                    .unwrap();
                script
                    .visit_metadata_draws(&commands, 1.0, &mut metadata, |resolved| {
                        if let ResolvedLuaDraw::Sprite { draw, .. } = resolved {
                            gpu.push(draw);
                        }
                    })
                    .unwrap();
                assert_eq!(cpu, gpu);
                assert!(gpu[0].destination.2 > 0.0 && gpu[0].destination.3 > 0.0);
                let mut actual = vec![0; 32 * 32];
                script
                    .draw_commands(
                        &mut Frame::new(&mut actual, 32, 32),
                        &commands,
                        1.0,
                        &mut cache,
                    )
                    .unwrap();
                // Independent inverse of CTexture's signed S * R matrix,
                // after converting upward-positive GL Y to screen Y.
                let side = if crop { 2 } else { 3 };
                let start = if crop { 1 } else { 0 };
                let half = if centered { 1.0 } else { 0.0 };
                let signed_w = side as f32 * scale_x;
                let signed_h = side as f32 * scale_y;
                let center_x = 16.0 - half * scale_x + signed_w / 2.0;
                let center_y = 16.0 - half * scale_y + signed_h / 2.0;
                let (sin, cos) = angle.to_radians().sin_cos();
                let mut expected = vec![0; 32 * 32];
                for y in 0..32 {
                    for x in 0..32 {
                        let dx = x as f32 + 0.5 - center_x;
                        let dy = y as f32 + 0.5 - center_y;
                        let u = (cos * dx - sin * dy) / signed_w + 0.5;
                        let v = (sin * dx + cos * dy) / signed_h + 0.5;
                        if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                            // OpenTaiko samples every sprite with GL_LINEAR.
                            let tx = (start as f32 + u * side as f32 - 0.5)
                                .clamp(0.0, texture.width as f32 - 1.0);
                            let ty = (start as f32 + v * side as f32 - 0.5)
                                .clamp(0.0, texture.height as f32 - 1.0);
                            let (x0, y0) = (tx as usize, ty as usize);
                            let (x1, y1) = (
                                (x0 + 1).min(texture.width - 1),
                                (y0 + 1).min(texture.height - 1),
                            );
                            let (fx, fy) = (tx - x0 as f32, ty - y0 as f32);
                            let samples = [
                                texture.pixels[y0 * texture.width + x0],
                                texture.pixels[y0 * texture.width + x1],
                                texture.pixels[y1 * texture.width + x0],
                                texture.pixels[y1 * texture.width + x1],
                            ];
                            let channel = |shift: u32| {
                                let [a, b, c, d] = samples.map(|s| ((s >> shift) & 255) as f32);
                                let upper = a + (b - a) * fx;
                                let lower = c + (d - c) * fx;
                                (upper + (lower - upper) * fy + 0.5) as u32
                            };
                            expected[y * 32 + x] = channel(24) << 24
                                | channel(16) << 16
                                | channel(8) << 8
                                | channel(0);
                        }
                    }
                }
                assert!(
                    actual == expected,
                    "scale=({scale_x},{scale_y}) angle={angle} API={api}"
                );
            }
        }
    }
}

#[test]
fn zero_and_nonfinite_lua_transforms_emit_no_pixels_or_gpu_commands() {
    for (x, y, angle) in [
        (0.0, 1.0, 0.0),
        (1.0, 0.0, 0.0),
        (f32::NAN, 1.0, 0.0),
        (1.0, f32::INFINITY, 0.0),
        (1.0, 1.0, f32::NAN),
    ] {
        let state = super::SpriteState {
            scale: (x, y),
            rotation: angle,
            ..Default::default()
        };
        assert!(
            super::resolve_sprite((2, 2), state, 0.0, 0.0, 0, 0, 2, 2, 1.0, (0.0, 0.0)).is_none()
        );
    }
}

#[test]
fn texture_size_queries_read_headers_once_without_decoding_pixels() {
    let dir = std::env::temp_dir().join(format!("lua-header-query-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../app/src/main/assets/skins/pocket-simple/Graphics/5_Game/11_Balloon/Kusudama/Kusudama_Number.png");
    let bytes = std::fs::read(source).unwrap();
    let idat = bytes.windows(4).position(|value| value == b"IDAT").unwrap();
    let path = dir.join("header.png");
    // A valid IHDR followed by an incomplete IDAT cannot decode pixels.
    std::fs::write(&path, &bytes[..idat + 4]).unwrap();
    assert!(crate::texture::from_file(&path).is_err());
    let size = crate::texture::dimensions(&path).unwrap();
    std::fs::write(
        dir.join("Script.lua"),
        format!(
            r#"
function init() assert(func:GetTextureWidth('header.png') == {}) end
function draw() assert(func:GetTextureHeight('header.png') == {}) end
"#,
            size.0, size.1
        ),
    )
    .unwrap();
    let mut script = LuaScript::load(&dir.join("Script.lua")).unwrap();
    script.init().unwrap();
    std::fs::remove_file(path).unwrap();
    script.draw().unwrap(); // height shares width's cached geometry.
}

#[test]
fn script_state_changes_do_not_decode_pixels_before_the_first_draw() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../app/src/main/assets/open-taiko/Graphics/5_Game/11_Balloon/Kusudama/Script.lua",
    );
    if !path.is_file() {
        eprintln!("skip: the Open-World Memories script is not present");
        return;
    }
    let mut script = LuaScript::load(&path).unwrap();
    let mut commands = Vec::new();
    script.init_into(&mut commands).unwrap();
    let mut cache = std::collections::HashMap::new();
    script.apply_state_commands(&commands, &mut cache).unwrap();
    assert!(
        cache.is_empty(),
        "init's three SetBlendMode calls must not decode full-screen effects"
    );
    assert_eq!(
        script.sprite_states.lock().unwrap()["Effect_0.png"].blend_mode,
        BlendMode::Add
    );
    script.kusudama_event(None).unwrap();
    script.frame_into(0.2, &mut commands).unwrap();
    script.apply_state_commands(&commands, &mut cache).unwrap();
    assert!(
        cache.is_empty(),
        "simulation should preserve state without decoding its draw calls"
    );
    assert!(script.has_visible_draws(&commands));
}

#[test]
fn lua_opacity_uses_open_taiko_byte_range() {
    assert_eq!(normalize_opacity(255.0), 1.0);
    assert!((normalize_opacity(128.0) - 128.0 / 255.0).abs() < f32::EPSILON);
    assert_eq!(normalize_opacity(-1.0), 0.0);
    assert_eq!(
        normalize_opacity(127.9),
        127.0 / 255.0,
        "ScriptBG casts opacity to int"
    );
}
