use super::*;

/// `CActImplDancer` states. Hidden(0) and Loop(3) are the normal states;
/// In(1)/Out(2) play the `{n}_In`/`{n}_Out` strips configured by
/// `Game_Dancer_In_*`/`Game_Dancer_Out_*` before settling on its target.
pub(crate) const DANCER_HIDDEN: u8 = 0;
pub(crate) const DANCER_LOOP: u8 = 3;

/// `CActImplDancer`: the legacy Nijiiro strip `2_Dancer/{1..}/{p}.png` read
/// with the SkinConfig `Game_Dancer_*` keys (both bundled skins lack the
/// OpenTaiko 0.6 `DancerConfig.txt` set format). Legacy strips also accept
/// optional `{n}_In`/`{n}_Out` directories next to each strip.
pub(crate) struct DancerActor {
    pub(crate) format: crate::config::SkinFormat,
    /// Loaded through the direct `{1..}` strip layout rather than a
    /// `DancerConfig.txt` set. Only this layout falls back to an immediate
    /// loop when entrance/exit strips are absent.
    pub(crate) legacy_strips: bool,
    /// Per-dancer frame strips, 1P order left-to-right.
    pub(crate) frames: Vec<Vec<Texture>>,
    /// `Game_Dancer_X/Y` center positions in skin-resolution coordinates.
    pub(crate) x: Vec<f32>,
    pub(crate) y: Vec<f32>,
    /// `Game_Dancer_Motion` frame enumeration.
    pub(crate) motion: Vec<usize>,
    /// `Game_Dancer_Beat`: beats per full motion loop.
    pub(crate) beat: f32,
    /// `Game_Dancer_Gauge` appearance thresholds, one per dancer.
    pub(crate) gauge: Vec<f32>,
    /// Current per-dancer state (`DANCER_HIDDEN`/In/Out/`DANCER_LOOP`).
    pub(crate) states: Vec<u8>,
    pub(crate) entrances: Vec<Vec<Texture>>,
    pub(crate) exits: Vec<Vec<Texture>>,
    pub(crate) in_motion: Vec<usize>,
    pub(crate) out_motion: Vec<usize>,
    pub(crate) in_interval: f32,
    pub(crate) out_interval: f32,
    pub(crate) transition: Vec<f32>,
    /// BPM-synced loop counter; OpenTaiko resets it to 0 at >= 1 before
    /// picking the frame, so the last motion entry is never displayed.
    pub(crate) counter: f32,
    pub(crate) last_ms: Option<f64>,
}

/// `CActImplCharacter` set 0 (`11_Characters/0`): Normal/GoGo/Clear strips
/// plus the legacy `Game_Chara_*` keys of its `CharaConfig.txt`.
pub(crate) struct CharaActor {
    pub(crate) format: crate::config::SkinFormat,
    pub(crate) normal: Vec<Texture>,
    pub(crate) gogo: Vec<Texture>,
    pub(crate) clear: Vec<Texture>,
    pub(crate) gogo_max: Vec<Texture>,
    pub(crate) clear_max: Vec<Texture>,
    pub(crate) motion_normal: Vec<usize>,
    pub(crate) motion_gogo: Vec<usize>,
    pub(crate) motion_clear: Vec<usize>,
    pub(crate) motion_gogo_max: Vec<usize>,
    pub(crate) motion_clear_max: Vec<usize>,
    pub(crate) beat_normal: f32,
    pub(crate) beat_gogo: f32,
    pub(crate) beat_clear: f32,
    pub(crate) beat_gogo_max: f32,
    pub(crate) beat_clear_max: f32,
    /// `Game_Chara_X/Y` (1P) in the character sheet's own resolution.
    pub(crate) pos: (f32, f32),
    /// `Chara_Resolution` (OpenTaiko default 1280x720) that `pos` refers to.
    pub(crate) resolution: (f32, f32),
    /// Shared loop counter. `ReturnDefaultAnime` re-enters with
    /// `resetCounter: false`, so the phase carries across Normal/GoGo/Clear.
    pub(crate) counter: f32,
    pub(crate) legacy_counters: [f32; 3],
    pub(crate) gogo_start: Vec<Texture>,
    pub(crate) gogo_start_max: Vec<Texture>,
    pub(crate) gogo_start_clear: Vec<Texture>,
    pub(crate) motion_gogo_start: Vec<usize>,
    pub(crate) motion_gogo_start_max: Vec<usize>,
    pub(crate) motion_gogo_start_clear: Vec<usize>,
    pub(crate) beat_gogo_start_max: f32,
    pub(crate) beat_gogo_start_clear: f32,
    pub(crate) beat_gogo_start: f32,
    pub(crate) previous_gogo: bool,
    pub(crate) gogo_intro: Option<(f32, bool, bool)>,
    pub(crate) actions: [CharacterAnimation; 9],
    pub(crate) miss_loops: [CharacterAnimation; 2],
    pub(crate) action: Option<(f32, usize)>,
    pub(crate) previous_clear: bool,
    pub(crate) previous_max: bool,
    pub(crate) combo: u32,
    pub(crate) previous_combo: u32,
    pub(crate) misses: u32,
    pub(crate) previous_misses: u32,
    pub(crate) last_ms: Option<f64>,
    /// `SongPlaybackSpeed` (CTja.cs:4779-4780): the chart time per real time the beat length is divided by.
    pub(crate) chart_speed: f64,
    /// The scripted route's flags and animation state, driven by the engine's cues (`CharaFlags`).
    pub(crate) flags: CharaFlags,
}

pub(crate) struct CharacterAnimation {
    pub(crate) frames: Vec<Texture>,
    pub(crate) motion: Vec<usize>,
    pub(crate) beat: f32,
}

impl CharacterAnimation {
    pub(crate) fn sample(&self, counter: f32, legacy: bool) -> (Option<&Texture>, bool) {
        let count = if legacy {
            self.frames.len()
        } else {
            self.motion.len()
        };
        if count == 0 {
            return (None, true);
        }
        let index = ((counter.max(0.0) * count as f32) as usize).min(count - 1);
        let source = if legacy { index } else { self.motion[index] };
        (
            self.frames.get(source),
            if legacy {
                index == count - 1
            } else {
                counter >= 1.0
            },
        )
    }
}

pub(crate) fn roll_cell_rect(
    texture: &Texture,
    column: usize,
    row: usize,
    cell_w: usize,
    cell_h: usize,
    width_cells: usize,
) -> Option<(usize, usize, usize, usize)> {
    let sx = column.checked_mul(cell_w)?;
    let sy = row.checked_mul(cell_h)?;
    let sw = width_cells.checked_mul(cell_w)?;
    if sw == 0
        || cell_h == 0
        || sx.checked_add(sw)? > texture.width
        || sy.checked_add(cell_h)? > texture.height
    {
        return None;
    }
    Some((sx, sy, sw, cell_h))
}

/// One cell of a roll/balloon sprite sheet and where it blits to.
#[cfg(test)]
pub(crate) struct RollCell<'a, 'p> {
    pub frame: &'a mut Frame<'p>,
    pub texture: &'a Texture,
    pub column: usize,
    pub row: usize,
    pub cell_w: usize,
    pub cell_h: usize,
}

#[cfg(test)]
pub(crate) fn draw_roll_cell<'a, 'p>(
    cell: RollCell<'a, 'p>,
    width_cells: usize,
    x: f32,
    y: f32,
    scale: f32,
) -> bool {
    let RollCell {
        frame,
        texture,
        column,
        row,
        cell_w,
        cell_h,
    } = cell;
    let Some((sx, sy, sw, sh)) = roll_cell_rect(texture, column, row, cell_w, cell_h, width_cells)
    else {
        return false;
    };
    texture.blit_with_opacity_tint_blend(
        frame,
        sx,
        sy,
        sw,
        sh,
        x,
        y,
        sw as f32 * scale,
        sh as f32 * scale,
        1.0,
        None,
        BlendMode::Normal,
    );
    true
}

#[cfg(test)]
pub(crate) fn draw_roll_cell_rotated<'a, 'p>(
    cell: RollCell<'a, 'p>,
    center: (f32, f32),
    size: (f32, f32),
    angle_degrees: f32,
    flip_x: bool,
) -> bool {
    let RollCell {
        frame,
        texture,
        column,
        row,
        cell_w,
        cell_h,
    } = cell;
    let Some((sx, sy, sw, sh)) = roll_cell_rect(texture, column, row, cell_w, cell_h, 1) else {
        return false;
    };
    texture.blit_rotated_with_opacity_and_tint_flip(
        frame,
        sx,
        sy,
        sw,
        sh,
        center.0,
        center.1,
        size.0,
        size.1,
        angle_degrees,
        1.0,
        None,
        flip_x,
    );
    true
}

pub(crate) fn opentaiko_roll_body_center(
    head: (f32, f32),
    tail: (f32, f32),
    cell: (f32, f32),
) -> (f32, f32) {
    let midpoint = (
        ((head.0 as i64 + tail.0 as i64) / 2) as f32,
        ((head.1 as i64 + tail.1 as i64) / 2) as f32,
    );
    (
        (midpoint.0 + cell.0 / 2.0).trunc(),
        (midpoint.1 + cell.1 / 2.0).trunc(),
    )
}

pub(crate) fn opentaiko_roll_tail_center(
    tail: (f32, f32),
    cell: (f32, f32),
    angle_degrees: f32,
) -> (f32, f32) {
    let radians = angle_degrees.to_radians();
    let (sin, cos) = radians.sin_cos();
    let anchor = (tail.0 + cell.0 / 2.0, tail.1 + cell.1 / 2.0);
    let origin_x = cos * (-cell.0 / 2.0) + cell.0 / 2.0;
    let origin_y = -sin * (-cell.0 / 2.0) + cell.1 / 2.0;
    let top_left = ((anchor.0 - origin_x).trunc(), (anchor.1 - origin_y).trunc());
    (top_left.0 + cell.0 / 2.0, top_left.1 + cell.1 / 2.0)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn roll_sprite_commands(
    texture: &Texture,
    texture_slot: GameplaySpriteTexture,
    columns: RollColumns,
    cell_w: usize,
    cell_h: usize,
    anim_row: usize,
    head: (f32, f32),
    tail: (f32, f32),
    scale: f32,
    anchor_time_ms: f32,
    velocity: (f32, f32),
    show_body_tail: bool,
) -> Option<[Option<GameplaySpriteDraw>; 3]> {
    let mut commands = [None; 3];
    let rows = texture.height.checked_div(cell_h)?;
    if rows == 0 || cell_w == 0 || cell_h == 0 || !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    let anim_row = anim_row.min(rows - 1);
    let (head_x, head_y) = (head.0.trunc(), head.1.trunc());
    let (tail_x, tail_y) = (tail.0.trunc(), tail.1.trunc());
    if !show_body_tail {
        let (sx, sy, sw, sh) = roll_cell_rect(texture, columns.head, anim_row, cell_w, cell_h, 1)?;
        commands[0] = Some(animated_gameplay_sprite(
            texture_slot,
            (sx, sy, sw, sh),
            (head_x, head_y, sw as f32 * scale, sh as f32 * scale),
            1.0,
            anchor_time_ms,
            velocity,
            0.0,
            false,
        ));
        return Some(commands);
    }

    let head_size = (cell_w as f32 * scale, cell_h as f32 * scale);
    let dx = tail_x - head_x;
    let dy = tail_y - head_y;
    let distance = dx.hypot(dy);
    let angle = -dy.atan2(dx).to_degrees();
    let body_size = (distance + 2.0 * scale, head_size.1);
    let body_center = opentaiko_roll_body_center((head_x, head_y), (tail_x, tail_y), head_size);
    let (body_sx, body_sy, body_sw, body_sh) =
        roll_cell_rect(texture, columns.body, 0, cell_w, cell_h, 1)?;
    commands[0] = Some(animated_gameplay_sprite(
        texture_slot,
        (body_sx, body_sy, body_sw, body_sh),
        (
            body_center.0 - body_size.0 / 2.0,
            body_center.1 - body_size.1 / 2.0,
            body_size.0,
            body_size.1,
        ),
        1.0,
        anchor_time_ms,
        velocity,
        angle,
        true,
    ));

    let tail_center = opentaiko_roll_tail_center((tail_x, tail_y), head_size, angle);
    let (tail_sx, tail_sy, tail_sw, tail_sh) =
        roll_cell_rect(texture, columns.tail, anim_row, cell_w, cell_h, 1)?;
    commands[1] = Some(animated_gameplay_sprite(
        texture_slot,
        (tail_sx, tail_sy, tail_sw, tail_sh),
        (
            tail_center.0 - head_size.0 / 2.0,
            tail_center.1 - head_size.1 / 2.0,
            head_size.0,
            head_size.1,
        ),
        1.0,
        anchor_time_ms,
        velocity,
        angle,
        false,
    ));

    let (head_sx, head_sy, head_sw, head_sh) =
        roll_cell_rect(texture, columns.head, anim_row, cell_w, cell_h, 1)?;
    commands[2] = Some(animated_gameplay_sprite(
        texture_slot,
        (head_sx, head_sy, head_sw, head_sh),
        (head_x, head_y, head_size.0, head_size.1),
        1.0,
        anchor_time_ms,
        velocity,
        0.0,
        false,
    ));
    Some(commands)
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_roll_sprites(
    frame: &mut Frame,
    texture: &Texture,
    columns: RollColumns,
    cell_w: usize,
    cell_h: usize,
    anim_row: usize,
    head: (f32, f32),
    tail: (f32, f32),
    scale: f32,
) -> bool {
    let slot = match columns.texture {
        RollTextureKind::Notes => GameplaySpriteTexture::Notes,
        RollTextureKind::FuseRoll => GameplaySpriteTexture::FuseRoll,
    };
    let Some(commands) = roll_sprite_commands(
        texture,
        slot,
        columns,
        cell_w,
        cell_h,
        anim_row,
        head,
        tail,
        scale,
        0.0,
        (0.0, 0.0),
        true,
    ) else {
        return false;
    };
    commands
        .into_iter()
        .flatten()
        .all(|command| draw_texture_gameplay_sprite(frame, texture, command))
}

/// Run one background script frame without constructing a temporary command
/// stream. Each Lua phase is drawn before the next phase reuses the same
/// caller-owned buffer, preserving command order while keeping the steady
/// state allocation-free.
#[allow(clippy::too_many_arguments)]
/// The legacy lower background is drawn only when CAct演奏Drums背景.cs:704
/// does: `!bDoublePlay && difficulty != Dan`.
pub(crate) fn legacy_down_visible(double_play: bool, dan: bool) -> bool {
    !double_play && !dan
}

// Many parameters: the signature mirrors the existing host/skin call sites; grouping them would be a wider refactor.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_lua_background(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    frame: &mut Frame,
    scale: f32,
    clears: &[bool],
    gauges: &[f32],
    bpms: &[f32],
    delta_seconds: f32,
) -> Result<(), LuaScriptError> {
    script.set_game_context(1, false, clears, gauges, bpms)?;

    script.init_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.update_into(delta_seconds, commands)?;
    script.draw_commands(frame, commands, scale, textures)?;

    script.draw_into(commands)?;
    script.draw_commands(frame, commands, scale, textures)?;
    Ok(())
}

pub(crate) fn game_background_texture_path(
    skin_root: &std::path::Path,
    section: &str,
    filename: &str,
) -> std::path::PathBuf {
    let scripted = skin_root.join(format!(
        "Graphics/5_Game/5_Background/Normal/{section}/0/{filename}"
    ));
    if scripted.is_file() {
        scripted
    } else {
        skin_root.join(format!("Graphics/5_Game/5_Background/0/{filename}"))
    }
}

pub(crate) fn register_background_sprite_path(
    path: &std::path::Path,
    texture: &Texture,
    skin_root: &std::path::Path,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> Option<u16> {
    let relative = path.strip_prefix(skin_root).ok()?;
    let relative = relative.to_string_lossy().replace('\\', "/");
    if let Some(&slot) = path_slots.get(&relative) {
        return Some(slot);
    }
    if assets.len() >= MAX_BACKGROUND_SPRITE_TEXTURES {
        return None;
    }
    let slot = assets.len() as u16;
    assets.push(BackgroundSpriteAsset {
        relative_path: relative.clone(),
        source_path: path.to_path_buf(),
        texture: Some(texture.clone()),
    });
    path_slots.insert(relative, slot);
    Some(slot)
}

fn register_background_sprite_asset(
    filename: &str,
    texture: &Texture,
    script_dir: &std::path::Path,
    skin_root: &std::path::Path,
    script_slots: &mut HashMap<String, u16>,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> bool {
    if script_slots.contains_key(filename) {
        return true;
    }
    let path = script_dir.join(filename);
    let Some(slot) = register_background_sprite_path(&path, texture, skin_root, assets, path_slots)
    else {
        return false;
    };
    script_slots.insert(filename.to_owned(), slot);
    true
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prime_lua_background_assets(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    script_slots: &mut HashMap<String, u16>,
    skin_root: &std::path::Path,
    assets: &mut Vec<BackgroundSpriteAsset>,
    path_slots: &mut HashMap<String, u16>,
) -> Result<bool, LuaScriptError> {
    let clears = [false];
    let gauges = [0.0];
    let bpms = [120.0];
    let script_dir = script.script_dir().to_path_buf();
    script.set_game_context(1, false, &clears, &gauges, &bpms)?;
    for phase in 0..3 {
        match phase {
            0 => script.init_into(commands)?,
            1 => script.update_into(0.0, commands)?,
            _ => script.draw_into(commands)?,
        }
        let mut supported = true;
        script.visit_resolved_draws(commands, 1.0, textures, |resolved| match resolved {
            ResolvedLuaDraw::Sprite {
                filename,
                texture,
                draw,
            } => {
                if !draw.opacity.is_finite()
                    || !draw.rotation_degrees.is_finite()
                    || draw.blend_mode == BlendMode::Sub
                {
                    supported = false;
                    return;
                }
                supported &= register_background_sprite_asset(
                    filename,
                    texture,
                    &script_dir,
                    skin_root,
                    script_slots,
                    assets,
                    path_slots,
                );
            }
            ResolvedLuaDraw::Text { .. } | ResolvedLuaDraw::Number { .. } => {
                supported = false;
            }
        })?;
        if !supported {
            return Ok(false);
        }
        for command in commands.iter() {
            if let LuaDrawCommand::AddGraph { filename } = command {
                // OpenTaiko stores missing optional Script.lua graphs as null
                // textures; they remain no-op draws and must not disable the
                // other background sprites in the same script.
                let Some(texture) = textures.get(filename) else {
                    continue;
                };
                if !register_background_sprite_asset(
                    filename,
                    texture,
                    &script_dir,
                    skin_root,
                    script_slots,
                    assets,
                    path_slots,
                ) {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn write_lua_background_sprites(
    script: &mut LuaScript,
    commands: &mut Vec<LuaDrawCommand>,
    textures: &mut HashMap<String, Texture>,
    scale: f32,
    clears: &[bool],
    gauges: &[f32],
    bpms: &[f32],
    sprite_slots: &HashMap<String, u16>,
    delta_seconds: f32,
    now_ms: f64,
    emitted: &mut usize,
    emit: &mut impl FnMut(GameplaySpriteDraw) -> bool,
) -> Result<bool, LuaScriptError> {
    script.set_game_context(1, false, clears, gauges, bpms)?;
    for phase in 0..3 {
        match phase {
            0 => script.init_into(commands)?,
            1 => script.update_into(delta_seconds, commands)?,
            _ => script.draw_into(commands)?,
        }
        let mut supported = true;
        script.visit_resolved_draws(commands, scale, textures, |resolved| match resolved {
            ResolvedLuaDraw::Sprite {
                filename,
                texture: _,
                draw,
            } => {
                let Some(&dynamic_texture_index) = sprite_slots.get(filename) else {
                    supported = false;
                    return;
                };
                if !draw.opacity.is_finite()
                    || !draw.rotation_degrees.is_finite()
                    || draw.blend_mode == BlendMode::Sub
                {
                    supported = false;
                    return;
                }
                if *emitted >= MAX_BACKGROUND_SPRITES {
                    supported = false;
                    return;
                }
                // ScriptBG draws sampled positions directly. Lua may wrap tiles,
                // teleport sprites or reorder commands; a position difference is
                // not a motion contract. Extrapolating it flashes whole layers
                // offscreen at each wrap. Notes keep their authored velocities.
                let command = GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::LuaBackground,
                    dynamic_texture_index: Some(dynamic_texture_index),
                    source: draw.source,
                    destination: draw.destination,
                    opacity: draw.opacity,
                    tint: draw.tint.unwrap_or(0xFFFF_FFFF),
                    anchor_time_ms: now_ms as f32,
                    velocity: (0.0, 0.0),
                    rotation_degrees: draw.rotation_degrees,
                    flip_x: draw.flip_x,
                    blend_mode: draw.blend_mode,
                };
                if emit(command) {
                    *emitted += 1;
                } else {
                    supported = false;
                }
            }
            ResolvedLuaDraw::Text { .. } | ResolvedLuaDraw::Number { .. } => {
                supported = false;
            }
        })?;
        if !supported {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn background_delta_seconds(now_ms: f64, last_ms: &mut Option<f64>) -> f32 {
    if !now_ms.is_finite() {
        return 0.0;
    }
    let now_ms = last_ms.map_or(now_ms, |previous| now_ms.max(previous));
    let value = last_ms
        .map(|previous| ((now_ms - previous) / 1000.0) as f32)
        .unwrap_or(0.0);
    *last_ms = Some(now_ms);
    value
}

/// `0.png`, `1.png`, ... frame strip ending at the first missing file.
pub(crate) fn load_numbered_frames(dir: &std::path::Path) -> Vec<Texture> {
    let mut frames = Vec::new();
    let mut index = 0usize;
    while let Ok(texture) = texture::from_file(&dir.join(format!("{index}.png"))) {
        frames.push(texture);
        index += 1;
    }
    frames
}

/// Flat `key=value` ini with `;` comments (CharaConfig.txt dialect).
pub(crate) fn read_kv_ini(path: &std::path::Path) -> HashMap<String, String> {
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let mut values = HashMap::new();
    for line in tja_core::decode(&bytes).lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(eq) = line.find('=') {
            values.insert(
                line[..eq].trim().to_string(),
                line[eq + 1..].trim().to_string(),
            );
        }
    }
    values
}

pub(crate) fn parse_f32_list(raw: Option<&str>, default: &[f32]) -> Vec<f32> {
    let values: Vec<f32> = raw
        .map(|raw| {
            raw.split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        default.to_vec()
    } else {
        values
    }
}

fn parse_usize_list(raw: Option<&str>, default: &[usize]) -> Vec<usize> {
    let values: Vec<usize> = raw
        .map(|raw| {
            raw.split(',')
                .filter_map(|part| part.trim().parse().ok())
                .collect()
        })
        .unwrap_or_default();
    if values.is_empty() {
        default.to_vec()
    } else {
        values
    }
}

pub(crate) fn parse_f32_single(raw: Option<&str>, default: f32) -> f32 {
    parse_f32_list(raw, &[default])
        .first()
        .copied()
        .unwrap_or(default)
}

pub(crate) fn load_dancer_actor(dir: &std::path::Path, config: &SkinConfig) -> Option<DancerActor> {
    let root = dir.join("Graphics/5_Game/2_Dancer");
    let mut frames = Vec::new();
    for set in 1usize.. {
        let strip = load_numbered_frames(&root.join(set.to_string()));
        if strip.is_empty() {
            break;
        }
        frames.push(strip);
    }
    if frames.is_empty() {
        return None;
    }
    // v0.5.2.1 already uses 1280x720 coordinates. Honor the skin's own
    // centre positions and thresholds, rather than scaled SimpleStyle defaults.
    let get = |key: &str| config.get(key);
    let count = frames.len();
    let x = parse_f32_list(get("Game_Dancer_X"), &[640.0, 430.0, 856.0, 215.0, 1070.0]);
    let y = parse_f32_list(get("Game_Dancer_Y"), &[500.0; 5]);
    let gauge = parse_f32_list(get("Game_Dancer_Gauge"), &[0.0, 0.0, 0.0, 40.0, 80.0]);
    // jpn-nijiiro compatibility default: its 15-frame strip loops once every
    // 15 beats (bundled SkinConfig.ini Game_Dancer_Beat=15).
    let beat = parse_f32_single(get("Game_Dancer_Beat"), 15.0);
    Some(DancerActor {
        format: config.format(),
        legacy_strips: true,
        states: vec![DANCER_HIDDEN; count],
        entrances: (1..=count)
            .map(|n| load_numbered_frames(&root.join(format!("{n}_In"))))
            .collect(),
        exits: (1..=count)
            .map(|n| load_numbered_frames(&root.join(format!("{n}_Out"))))
            .collect(),
        in_motion: parse_usize_list(get("Game_Dancer_In_Motion"), &[0]),
        out_motion: parse_usize_list(get("Game_Dancer_Out_Motion"), &[0]),
        in_interval: parse_f32_single(get("Game_Dancer_In_Interval"), 0.0),
        out_interval: parse_f32_single(get("Game_Dancer_Out_Interval"), 0.0),
        transition: vec![0.0; count],
        x,
        y,
        motion: parse_usize_list(get("Game_Dancer_Motion"), &[0]),
        beat,
        gauge,
        frames,
        counter: 0.0,
        last_ms: None,
    })
}

/// Current OpenTaiko dancer sets define their own actor count and sequences.
pub(crate) fn load_dancer_actor_with_scene(
    dir: &std::path::Path,
    config: &SkinConfig,
    set: Option<&str>,
) -> Option<DancerActor> {
    let root = dir
        .join("Graphics/5_Game/2_Dancer")
        .join(set.unwrap_or("0"));
    let path = root.join("DancerConfig.txt");
    if !path.is_file() {
        return load_dancer_actor(dir, config);
    }
    let bytes = std::fs::read(path).ok()?;
    let text = tja_core::decode(&bytes);
    let values: std::collections::HashMap<_, _> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .filter(|line| !line.trim_start().starts_with(';'))
        .filter_map(|line| line.split_once('='))
        .map(|(key, value)| (key.trim(), value.trim()))
        .collect();
    let get = |key: &str| values.get(key).copied();
    let count = get("Game_Dancer_Count")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(5)
        .min(128);
    let frames: Vec<_> = (1..=count)
        .map(|n| load_numbered_frames(&root.join(n.to_string())))
        .collect();
    if frames.iter().all(Vec::is_empty) {
        return None;
    }
    Some(DancerActor {
        format: crate::config::SkinFormat::Current,
        legacy_strips: false,
        frames,
        entrances: (1..=count)
            .map(|n| load_numbered_frames(&root.join(format!("{n}_In"))))
            .collect(),
        exits: (1..=count)
            .map(|n| load_numbered_frames(&root.join(format!("{n}_Out"))))
            .collect(),
        x: parse_f32_list(get("Game_Dancer_X"), &[640., 430., 856., 215., 1070.]),
        y: parse_f32_list(get("Game_Dancer_Y"), &[500.; 5]),
        gauge: parse_f32_list(get("Game_Dancer_Gauge"), &[0., 0., 0., 40., 80.]),
        motion: parse_usize_list(get("Game_Dancer_Motion"), &[0]),
        in_motion: parse_usize_list(get("Game_Dancer_In_Motion"), &[0]),
        out_motion: parse_usize_list(get("Game_Dancer_Out_Motion"), &[0]),
        beat: parse_f32_single(get("Game_Dancer_Beat"), 1.),
        in_interval: parse_f32_single(get("Game_Dancer_In_Interval"), 0.),
        out_interval: parse_f32_single(get("Game_Dancer_Out_Interval"), 0.),
        states: vec![DANCER_HIDDEN; count],
        transition: vec![0.; count],
        counter: 0.,
        last_ms: None,
    })
}

pub(crate) fn load_chara_actor(
    dir: &std::path::Path,
    skin_config: &SkinConfig,
) -> Option<CharaActor> {
    let format = skin_config.character_format(dir);
    let root = skin_config.character_directory(dir);
    let normal = load_numbered_frames(&root.join("Normal"));
    let gogo = load_numbered_frames(&root.join("GoGo"));
    let clear = load_numbered_frames(&root.join("Clear"));
    let config = skin_config.character_values(dir);
    let gogo_start = load_numbered_frames(&root.join("GoGoStart"));
    let gogo_start_max = load_numbered_frames(&root.join("GoGoStart_Max"));
    let gogo_start_clear = load_numbered_frames(&root.join("GoGoStart_Clear"));
    let get = |key: &str| config.get(key).map(String::as_str);
    let gogo_max = load_numbered_frames(&root.join("GoGo_Max"));
    let clear_max = load_numbered_frames(&root.join("Clear_Max"));
    let legacy = format == crate::config::SkinFormat::OpenTaiko05;
    let actions = [
        ("Clearin", "ClearIn", "ClearIn"),
        ("Soulin", "SoulIn", "SoulIn"),
        ("Soulout", "SoulOut", "SoulOut"),
        ("Clearout", "ClearOut", "ClearOut"),
        ("10combo", "10Combo", "10Combo"),
        ("10combo_Max", "10Combo_Max", "10ComboMax"),
        ("MissIn", "MissIn", "MissIn"),
        ("MissDownIn", "MissDownIn", "MissDownIn"),
        ("Return", "Return", "Return"),
    ]
    .map(|(folder, key, beat_key)| {
        let frames = load_numbered_frames(&root.join(folder));
        let motion = parse_usize_list(
            get(&format!("Game_Chara_Motion_{key}")),
            &(0..frames.len()).collect::<Vec<_>>(),
        );
        let beat = parse_f32_single(get(&format!("Game_Chara_Beat_{beat_key}")), 1.5);
        CharacterAnimation {
            frames,
            motion,
            beat,
        }
    });
    let miss_loops = ["Miss", "MissDown"].map(|key| {
        let frames = load_numbered_frames(&root.join(key));
        let motion = parse_usize_list(
            get(&format!("Game_Chara_Motion_{key}")),
            &(0..frames.len()).collect::<Vec<_>>(),
        );
        let beat = parse_f32_single(get(&format!("Game_Chara_Beat_{key}")), 1.0);
        CharacterAnimation {
            frames,
            motion,
            beat,
        }
    });
    if [
        &normal,
        &gogo,
        &clear,
        &gogo_max,
        &clear_max,
        &gogo_start,
        &gogo_start_max,
        &gogo_start_clear,
    ]
    .iter()
    .all(|frames| frames.is_empty())
        && actions
            .iter()
            .chain(miss_loops.iter())
            .all(|action| action.frames.is_empty())
    {
        return None;
    }
    Some(CharaActor {
        format,
        motion_gogo_max: parse_usize_list(
            get("Game_Chara_Motion_GoGo_Max"),
            &(0..gogo_max.len()).collect::<Vec<_>>(),
        ),
        motion_clear_max: parse_usize_list(
            get("Game_Chara_Motion_ClearMax"),
            &(0..clear_max.len()).collect::<Vec<_>>(),
        ),
        beat_gogo_max: parse_f32_single(get("Game_Chara_Beat_GoGoMax"), 2.0),
        beat_clear_max: parse_f32_single(get("Game_Chara_Beat_ClearMax"), 1.5),
        gogo_max,
        clear_max,
        pos: (
            parse_f32_list(get("Game_Chara_X"), &[0.0, 0.0])
                .first()
                .copied()
                .unwrap_or(0.0),
            parse_f32_list(get("Game_Chara_Y"), &[0.0, 537.0])
                .first()
                .copied()
                .unwrap_or(0.0),
        ),
        resolution: {
            let resolution = parse_f32_list(get("Chara_Resolution"), &[1280.0, 720.0]);
            (
                resolution.first().copied().unwrap_or(1280.0),
                resolution.get(1).copied().unwrap_or(720.0),
            )
        },
        motion_normal: parse_usize_list(
            get("Game_Chara_Motion_Normal"),
            &(0..normal.len()).collect::<Vec<_>>(),
        ),
        motion_gogo: parse_usize_list(
            get("Game_Chara_Motion_GoGo"),
            &(0..gogo.len()).collect::<Vec<_>>(),
        ),
        motion_clear: parse_usize_list(
            get("Game_Chara_Motion_Clear"),
            &(0..clear.len()).collect::<Vec<_>>(),
        ),
        beat_normal: parse_f32_single(get("Game_Chara_Beat_Normal"), 1.0),
        beat_gogo: parse_f32_single(get("Game_Chara_Beat_GoGo"), 2.0),
        beat_clear: parse_f32_single(get("Game_Chara_Beat_Clear"), 2.0),
        normal,
        gogo,
        clear,
        counter: 0.0,
        legacy_counters: [0.0; 3],
        motion_gogo_start: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart"),
            &(0..gogo_start.len()).collect::<Vec<_>>(),
        ),
        beat_gogo_start: parse_f32_single(
            get("Game_Chara_Beat_GoGoStart"),
            if legacy { 2.0 } else { 1.5 },
        ),
        gogo_start,
        motion_gogo_start_max: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart_Max"),
            &(0..gogo_start_max.len()).collect::<Vec<_>>(),
        ),
        motion_gogo_start_clear: parse_usize_list(
            get("Game_Chara_Motion_GoGoStart_Clear"),
            &(0..gogo_start_clear.len()).collect::<Vec<_>>(),
        ),
        beat_gogo_start_max: parse_f32_single(
            get("Game_Chara_Beat_GoGoStartMax").or_else(|| get("Game_Chara_Beat_GoGoStart_Max")),
            if legacy { 2.0 } else { 1.5 },
        ),
        beat_gogo_start_clear: parse_f32_single(
            get("Game_Chara_Beat_GoGoStartClear")
                .or_else(|| get("Game_Chara_Beat_GoGoStart_Clear")),
            if legacy { 2.0 } else { 1.5 },
        ),
        gogo_start_max,
        gogo_start_clear,
        previous_gogo: false,
        gogo_intro: None,
        actions,
        miss_loops,
        action: None,
        chart_speed: 1.0,
        flags: CharaFlags::default(),
        previous_clear: false,
        previous_max: false,
        combo: 0,
        previous_combo: 0,
        misses: 0,
        previous_misses: 0,
        last_ms: None,
    })
}

/// `CActImplDancer` beat counter: `|BPM|/60 * dt / beat`. A non-positive beat
/// freezes the counter instead of infinities.
pub(crate) fn advance_beat_counter(counter: f32, bpm: f32, delta_seconds: f32, beat: f32) -> f32 {
    if beat <= 0.0 {
        return counter;
    }
    counter + (bpm.abs() / 60.0) * delta_seconds / beat
}

/// `CActImplDancer` frame pick: the counter wraps at 1 *before* the frame is
/// chosen, so `floor(counter * (len - 1))` never reaches the last entry.
pub(crate) fn dancer_loop_frame(counter: f32, motion_len: usize) -> usize {
    if motion_len < 2 {
        return 0;
    }
    ((counter.max(0.0) * (motion_len - 1) as f32) as usize).min(motion_len - 2)
}

/// Strip selected for one dancer on the current frame. The `usize` indexes
/// that strip (`entrances`, `exits`, or `frames`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DancerFrameSource {
    In(usize),
    Out(usize),
    Loop(usize),
}

impl DancerActor {
    pub(crate) fn has_entrance(&self, index: usize) -> bool {
        self.in_interval > 0.0
            && !self.in_motion.is_empty()
            && self
                .entrances
                .get(index)
                .is_some_and(|strip| !strip.is_empty())
    }

    pub(crate) fn has_exit(&self, index: usize) -> bool {
        self.out_interval > 0.0
            && !self.out_motion.is_empty()
            && self.exits.get(index).is_some_and(|strip| !strip.is_empty())
    }
}

/// Advance one dancer's `CActImplDancer` state and pick its current frame.
///
/// New-format sets always enter In/Out exactly like OpenTaiko, even when a
/// strip is missing. Legacy `{1..}` strips only do so when entrance/exit art
/// and an interval are configured; otherwise they keep their historical
/// hidden<->loop pop, so skins without `_In`/`_Out` render unchanged.
pub(crate) fn advance_dancer_state(
    dancer: &mut DancerActor,
    index: usize,
    gauge: f32,
    bpm: f32,
    delta: f32,
    motion_frame: usize,
) -> Option<DancerFrameSource> {
    let threshold = dancer.gauge.get(index).copied().unwrap_or(0.0);
    let mut state = dancer.states[index];
    if gauge >= threshold && state == DANCER_HIDDEN {
        let enter = !dancer.legacy_strips || dancer.has_entrance(index);
        state = if enter { 1 } else { DANCER_LOOP };
        dancer.transition[index] = 0.;
    } else if gauge < threshold && state == DANCER_LOOP {
        let exit = !dancer.legacy_strips || dancer.has_exit(index);
        state = if exit { 2 } else { DANCER_HIDDEN };
        dancer.transition[index] = 0.;
    }
    let frame = match state {
        1 | 2 => {
            let entering = state == 1;
            let interval = if entering {
                dancer.in_interval
            } else {
                dancer.out_interval
            };
            let target = if entering { DANCER_LOOP } else { DANCER_HIDDEN };
            if interval == 0.0 {
                state = target;
                None
            } else {
                dancer.transition[index] =
                    (dancer.transition[index] + (bpm / interval).abs() * delta).min(1.0);
                if dancer.transition[index] >= 1.0 {
                    state = target;
                }
                let (motion, frames) = if entering {
                    (&dancer.in_motion, &dancer.entrances)
                } else {
                    (&dancer.out_motion, &dancer.exits)
                };
                let n = (dancer.transition[index] * motion.len().saturating_sub(1) as f32) as usize;
                motion
                    .get(n)
                    .copied()
                    .filter(|frame| {
                        frames
                            .get(index)
                            .is_some_and(|strip| strip.get(*frame).is_some())
                    })
                    .map(|frame| {
                        if entering {
                            DancerFrameSource::In(frame)
                        } else {
                            DancerFrameSource::Out(frame)
                        }
                    })
            }
        }
        DANCER_LOOP => Some(DancerFrameSource::Loop(motion_frame)),
        _ => None,
    };
    dancer.states[index] = state;
    frame
}

/// The C# animation keys of the 1P gameplay character (CCharacter.cs:12-32) for the legacy action indices, in order:
/// Clear_In, Max_In, Max_Out, Clear_Out, 10combo, 10combo_Max, Miss_In, Miss_Down_In, Return.
pub const CHARA_ACTION_ANIMATIONS: [&str; 9] = [
    "Game/Clear_In",
    "Game/Max_In",
    "Game/Max_Out",
    "Game/Clear_Out",
    "Game/10combo",
    "Game/10combo_Max",
    "Game/Miss_In",
    "Game/Miss_Down_In",
    "Game/Return",
];

/// Where the 1P gameplay character is drawn (CActImplCharacter.Draw, OnDraw_Balloon).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CharaPlace {
    /// `Game_Chara_X/Y` and `Game_Chara_Scale` (CActImplCharacter.cs:430-433).
    Stage,
    /// `Game_Chara_Balloon_X/Y` and `Game_Chara_Balloon_Scale` (CActImplCharacter.cs:485-496).
    Balloon,
    /// `Game_Chara_Kusudama_X/Y` and `Game_Chara_Kusudama_Scale`, moved by `offset` in the skin's logical pixels
    /// (CActImplCharacter.cs:507-528).
    Kusudama { offset: (f32, f32) },
}

/// One frame of the 1P gameplay character for its CharaScript host.
#[derive(Clone, Copy, Debug)]
pub struct CharaPlay {
    pub animation: &'static str,
    /// `!bPlayingAction && bLooping` (CCharacterController.cs:47).
    pub looping: bool,
    /// `bPlayingAction` (CCharacterController.cs:17): an action's end is not drawn, its loop is (CCharacterController.cs:49-53).
    pub action: bool,
    /// The animation's counter starts again (an action's start, or the loop after one).
    pub reset_counter: bool,
    /// `dbDuration` = `msPerGameBeatAbs` (CActImplCharacter.cs:138).
    pub beat_ms: f64,
    /// The frame time in ms (CCharacterLua.cs:35).
    pub delta_ms: f64,
    /// The frame's scale (`gs`) over the skin's logical resolution.
    pub gs: f32,
    pub place: CharaPlace,
}

/// The 1P gameplay character as CCharacterController drives it: a host owns the character's script and world,
/// the skin decides which animation plays.
pub trait GameplayCharaHost: Send {
    /// `AvailableAnimation` (CCharacterController.cs:26).
    fn available(&self, animation: &str) -> bool;
    /// Plays one frame and draws it into `frame` at the skin's position; returns whether a non-looping animation ended.
    fn play(&mut self, frame: &mut Frame, play: CharaPlay) -> bool;
}

/// The actions and gogo intros a character has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharaAvailability {
    /// By legacy action index (see `CHARA_ACTION_ANIMATIONS`).
    pub actions: [bool; 9],
    /// GoGoStart, GoGoStart_Max, GoGoStart_Clear.
    pub gogo_start: [bool; 3],
}

/// The flags CStagePlayScreenCommon and CActImplCharacter keep for the 1P character, and CCharacterController's animation
/// state (`strLoopAnimation`, `bLooping`, `strActionAnimation`). The engine's cues drive them in the order the play raises
/// them (`GameSkin::apply_chara_cues`), so the loop is recomputed exactly where OpenTaiko calls ReturnDefaultAnime.
#[derive(Clone, Copy, Debug)]
pub(crate) struct CharaFlags {
    /// `bBalloonRoll`: a balloon roll is in progress (CStagePlayScreenCommon.cs:1551, 4273).
    pub(crate) balloon_roll: bool,
    /// `IsInKusudama` (cs:1555, 4274).
    pub(crate) in_kusudama: bool,
    /// `bIsGOGOTIME` (cs:3220, 3231).
    pub(crate) gogo: bool,
    /// `bIsAlreadyMaxed` (cs:1816, 1838).
    pub(crate) maxed: bool,
    /// `bIsAlreadyCleared` (cs:1823, 1845, 4643).
    pub(crate) cleared: bool,
    /// `bIsMiss` (cs:1951-1952, 4120).
    pub(crate) miss_flag: bool,
    /// `leftMax`: this judgement's max-out (cs:1839, 1877).
    pub(crate) leftmax: bool,
    /// `Chara_MissCount` (cs:1919, 1971, 4124).
    pub(crate) misses: u32,
    /// `IsStageFailed` (cs:2756).
    pub(crate) failed: bool,
    /// `strLoopAnimation` and `bLooping` (CActImplCharacter.cs:737-782).
    pub(crate) loop_name: &'static str,
    pub(crate) loop_looping: bool,
    /// `strActionAnimation` (CCharacterController.cs:17).
    pub(crate) action: Option<&'static str>,
    /// The action's counter starts again on its next frame (CCharacterController.PlayAction, cs:28).
    pub(crate) action_reset: bool,
}

impl Default for CharaFlags {
    fn default() -> Self {
        Self {
            balloon_roll: false,
            in_kusudama: false,
            gogo: false,
            maxed: false,
            cleared: false,
            miss_flag: false,
            leftmax: false,
            misses: 0,
            failed: false,
            loop_name: "Game/Normal",
            loop_looping: true,
            action: None,
            action_reset: false,
        }
    }
}

/// `ActionKeepingPriority` (CActImplCharacter.cs:810-816): 3 the balloon's broke and miss, 2 its breaking, else 1 (a
/// null action counts as 1 too, since `null` matches the default arm).
fn chara_action_priority(name: &str) -> u8 {
    match name {
        "Game/Kusudama_Broke"
        | "Game/Balloon_Broke"
        | "Game/Kusudama_Miss"
        | "Game/Balloon_Miss" => 3,
        "Game/Kusudama_Breaking" | "Game/Balloon_Breaking" => 2,
        _ => 1,
    }
}

/// `IsKusudamaAction` (CActImplCharacter.cs:468-469).
fn chara_is_kusudama_action(name: &str) -> bool {
    matches!(
        name,
        "Game/Kusudama_Breaking" | "Game/Kusudama_Broke" | "Game/Kusudama_Miss"
    )
}

/// `IsNonKusuBalloonAction` (CActImplCharacter.cs:465-466).
fn chara_is_balloon_action(name: &str) -> bool {
    matches!(name, "Game/Balloon_Broke" | "Game/Balloon_Miss")
}

/// `ReturnDefaultAnime` (CActImplCharacter.cs:737-782): the loop the flags give.
fn chara_return_default(f: &mut CharaFlags) {
    let (name, looping) = if f.balloon_roll {
        ("Game/Balloon_Breaking", false)
    } else if f.in_kusudama {
        ("Game/Kusudama_Idle", true)
    } else if !f.failed && f.gogo {
        (
            if f.maxed {
                "Game/Gogo_Max"
            } else {
                "Game/Gogo"
            },
            true,
        )
    } else if f.failed || f.miss_flag {
        (
            if f.failed || f.misses >= 6 {
                "Game/Miss_Down"
            } else {
                "Game/Miss"
            },
            true,
        )
    } else if f.maxed {
        ("Game/Max", true)
    } else if f.cleared {
        ("Game/Clear", true)
    } else {
        ("Game/Normal", true)
    };
    f.loop_name = name;
    f.loop_looping = looping;
}

/// `PlayGameAction` (CActImplCharacter.cs:818-833) with `PlayAction` (CCharacterController.cs:24-31): with `update`, the
/// loop is recomputed first (cs:822); the action starts unless a higher-priority one is playing or its class is excluded.
fn chara_play_action(f: &mut CharaFlags, name: &'static str, update: bool, available: bool) {
    if update {
        chara_return_default(f);
    }
    let priority = chara_action_priority(name);
    let breaking = priority == 2;
    let excluded = (f.in_kusudama && !chara_is_kusudama_action(name))
        || (f.balloon_roll && !chara_is_balloon_action(name));
    let outranked = priority < f.action.map_or(1, chara_action_priority);
    if !breaking && (excluded || outranked) {
        return;
    }
    if !available {
        return;
    }
    f.action = Some(name);
    f.action_reset = true;
}

/// Applies one cue to the flags, in the order CStagePlayScreenCommon raises it. `available` is the host's
/// `AvailableAnimation` (the alternatives chain included).
pub(crate) fn chara_apply_cue(
    f: &mut CharaFlags,
    cue: tja_core::CharaCue,
    available: &dyn Fn(&str) -> bool,
) {
    use tja_core::CharaCue;
    match cue {
        CharaCue::Start { cleared } => {
            *f = CharaFlags {
                cleared,
                ..CharaFlags::default()
            }
        }
        // the counted miss's flag (cs:2051 for an ordinary miss and a mine hit; cs:4120 for a fuse roll, which sets it
        // before the gauge moves)
        CharaCue::MissFlag => f.miss_flag = true,
        // UpdateGauge's transitions (cs:1803-1857): a rise plays MAX_IN then CLEAR_IN; a fall MAX_OUT then CLEAR_OUT.
        // `leftmax` is UpdateGauge's local result for this judgement (cs:1839), so each gauge cue starts it again.
        CharaCue::Gauge {
            maxed,
            cleared,
            decrease,
            hard,
        } => {
            f.leftmax = false;
            if decrease {
                if !maxed && f.maxed {
                    f.maxed = false;
                    f.leftmax = true;
                    chara_play_action(f, "Game/Max_Out", true, available("Game/Max_Out"));
                }
                if !cleared && f.cleared {
                    f.cleared = false;
                    chara_play_action(f, "Game/Clear_Out", true, available("Game/Clear_Out"));
                    // SetStageFailed on a hard or extreme gauge that loses its clear (cs:1851-1856)
                    if hard {
                        f.failed = true;
                    }
                }
            } else {
                if maxed && !f.maxed {
                    f.maxed = true;
                    chara_play_action(f, "Game/Max_In", true, available("Game/Max_In"));
                }
                if cleared && !f.cleared {
                    f.cleared = true;
                    chara_play_action(f, "Game/Clear_In", true, available("Game/Clear_In"));
                }
            }
        }
        // a perfect or good hit (cs:1914-1971, 2089-2091)
        CharaCue::Hit {
            combo,
            resets_misses,
            chip_gogo,
        } => {
            if resets_misses {
                f.misses = 0;
                if f.miss_flag {
                    f.miss_flag = false;
                    chara_return_default(f);
                }
            }
            if combo > 0 && combo % 10 == 0 && !chip_gogo {
                let name = if f.maxed {
                    "Game/10combo_Max"
                } else {
                    "Game/10combo"
                };
                chara_play_action(f, name, false, available(name));
            }
        }
        // a counted miss (cs:4123-4126) and its reaction (PlayMissReaction cs:1875-1881, MissReactionAnimation cs:1864-1872)
        CharaCue::CountMiss => {
            f.misses += 1;
            let leftmax = f.leftmax;
            if leftmax {
                chara_return_default(f);
            }
            if !leftmax && !f.gogo {
                let reaction = match f.misses {
                    1 => Some("Game/Miss_In"),
                    6 => Some("Game/Miss_Down_In"),
                    _ => None,
                };
                if let Some(name) = reaction {
                    chara_play_action(f, name, true, available(name));
                }
            }
        }
        CharaCue::StageFailed => f.failed = true,
        // StartGoGoTimeEffect (cs:4282-4305): the loop first, then the intro for the gauge state
        CharaCue::GogoStart => {
            f.gogo = true;
            chara_return_default(f);
            let name = if f.maxed {
                "Game/GoGoStart_Max"
            } else if f.cleared {
                "Game/GoGoStart_Clear"
            } else {
                "Game/GoGoStart"
            };
            chara_play_action(f, name, false, available(name));
        }
        CharaCue::GogoEnd => {
            f.gogo = false;
            chara_return_default(f);
        }
        // ProcessRollHeadEffects (cs:4043-4048) with KusuIn (CActImplCharacter.cs:838-847)
        CharaCue::KusudamaIn => {
            f.balloon_roll = false;
            f.in_kusudama = true;
            f.action = None;
            f.loop_name = "Game/Kusudama_Idle";
            f.loop_looping = true;
        }
        // a roll hit (cs:1551-1570): the balloon's breaking, or the kusudama's once it has a hit
        CharaCue::RollHit { kusudama, hits } => {
            f.balloon_roll = !kusudama;
            if kusudama {
                f.in_kusudama = true;
                if hits > 0 {
                    chara_play_action(
                        f,
                        "Game/Kusudama_Breaking",
                        true,
                        available("Game/Kusudama_Breaking"),
                    );
                }
            } else {
                chara_play_action(
                    f,
                    "Game/Balloon_Breaking",
                    true,
                    available("Game/Balloon_Breaking"),
                );
            }
        }
        // the roll is removed first (UpdateRollStateAfterRemove, cs:4271-4280), then its reaction (cs:4133-4142, 4213-4220)
        CharaCue::RollEnd {
            kusudama,
            broken,
            hits,
        } => {
            f.balloon_roll = false;
            f.in_kusudama = false;
            chara_return_default(f);
            let (name, update) = match (broken, kusudama) {
                (true, true) => ("Game/Kusudama_Broke", true),
                (true, false) => ("Game/Balloon_Broke", false),
                (false, true) => ("Game/Kusudama_Miss", true),
                (false, false) if hits > 0 => ("Game/Balloon_Miss", false),
                (false, false) => return,
            };
            chara_play_action(f, name, update, available(name));
        }
    }
}

/// The placement of the 1P character this frame (CActImplCharacter.Draw, cs:417-448 and OnDraw_Balloon cs:477-534):
/// the kusudama's when its action plays or a kusudama is in progress without a balloon, the balloon's when a balloon roll
/// or its action is, the stage's otherwise. None: nothing is drawn (a generic state with no placement).
pub(crate) fn chara_place(f: &CharaFlags, kusudama_offset: (f32, f32)) -> Option<CharaPlace> {
    let kusudama_action = f.action.is_some_and(chara_is_kusudama_action);
    let balloon_action = f.action.is_some_and(chara_is_balloon_action);
    let generic = f.balloon_roll || balloon_action || f.in_kusudama || kusudama_action;
    if !generic {
        Some(CharaPlace::Stage)
    } else if kusudama_action || (!f.balloon_roll && f.in_kusudama) {
        Some(CharaPlace::Kusudama {
            offset: kusudama_offset,
        })
    } else if f.balloon_roll || balloon_action {
        Some(CharaPlace::Balloon)
    } else {
        None
    }
}

/// The kusudama's offset from the balloon actor's counters: the entry counter, the success counter in its broke phase,
/// the miss counter in its miss phase (cs:514-528, see `kusudama_chara_offset`).
pub(crate) fn kusudama_offset(
    actor: Option<tja_render::BalloonActorDraw>,
    resolution: (f32, f32),
) -> (f32, f32) {
    let Some(actor) = actor else {
        return kusudama_chara_offset(0.0, None, None, resolution);
    };
    let success = (actor.phase == 1).then_some(actor.elapsed_ms);
    let miss = (actor.phase == 2).then_some(actor.elapsed_ms);
    kusudama_chara_offset(actor.entry_elapsed_ms, success, miss, resolution)
}

/// The kusudama character's offset for player 1 (CActImplCharacter.cs:505-528): the success counter while it runs, else
/// the miss counter, else the entry counter. Each counter ticks 0.4 ms per step and ends at 1000 (cs:839-857, 851, 856).
/// Player 1 is the `i % 2 == 0` side, so the horizontal offset is negated (cs:524-526).
pub(crate) fn kusudama_chara_offset(
    entry_ms: f32,
    success_ms: Option<f32>,
    miss_ms: Option<f32>,
    resolution: (f32, f32),
) -> (f32, f32) {
    const TICK_MS: f32 = 0.4;
    let pi = std::f32::consts::PI;
    let ticks = |ms: f32| {
        if ms.is_finite() {
            (ms / TICK_MS).clamp(0.0, 1000.0)
        } else {
            0.0
        }
    };
    let (w, h) = resolution;
    let entry = ticks(entry_ms);
    let (x, y) = match (success_ms.map(ticks), miss_ms.map(ticks)) {
        (Some(v), _) if v < 1000.0 => (
            (1.0 - (v / 2000.0 * pi).cos()) * w / 2.0,
            -((v / 1000.0 * pi / 2.0).sin()) * h / 2.0,
        ),
        (_, Some(v)) if v < 1000.0 => (0.0, ((v / 1000.0 * 2.0).max(1.0) - 1.0) * h * 2.0),
        _ => (
            (1.0 - (entry / 2000.0 * pi).sin()) * w / 2.0,
            -((entry / 1000.0 * pi / 2.0).cos()) * h / 2.0,
        ),
    };
    (-x, y)
}

/// The gogo intro and action edges of one frame (CStagePlayScreenCommon.cs:1817-1907, 2091, 4288-4301): whether a
/// gogo intro started, and the action index that starts. The legacy draw and the CharaScript host share it.
pub(crate) fn step_chara_events(
    chara: &mut CharaActor,
    balloon_active: bool,
    available: CharaAvailability,
    is_gogo: bool,
    is_clear: bool,
    is_max: bool,
) -> (bool, Option<usize>) {
    let mut gogo_intro_started = false;
    if is_gogo
        && !chara.previous_gogo
        && !balloon_active
        && (available.gogo_start[0]
            || (is_max && available.gogo_start[1])
            || (is_clear && available.gogo_start[2]))
    {
        chara.gogo_intro = Some((0.0, is_max, is_clear));
        gogo_intro_started = true;
        chara.action = None;
    }
    chara.previous_gogo = is_gogo;
    if !is_gogo {
        chara.gogo_intro = None;
    }
    let combo_action = if is_max { 5 } else { 4 };
    let combo_event =
        !is_gogo && chara.combo / 10 > chara.previous_combo / 10 && available.actions[combo_action];
    let action_event = if combo_event {
        Some(combo_action)
    } else if is_max && !chara.previous_max {
        Some(1)
    } else if !is_max && chara.previous_max {
        Some(2)
    } else if is_clear && !chara.previous_clear {
        Some(0)
    } else if !is_clear && chara.previous_clear {
        Some(3)
    } else if !is_gogo && chara.misses >= 6 && chara.previous_misses < 6 {
        Some(7)
    } else if !is_gogo && chara.misses > 0 && chara.previous_misses == 0 {
        Some(6)
    } else if !is_gogo && chara.misses == 0 && chara.previous_misses > 0 {
        Some(8)
    } else {
        None
    };
    chara.previous_clear = is_clear;
    chara.previous_max = is_max;
    chara.previous_combo = chara.combo;
    chara.previous_misses = chara.misses;
    let start_action = action_event.filter(|&index| {
        !balloon_active
            && available.actions[index]
            && (index < 4 || chara.action.is_none_or(|(_, current)| current != index))
    });
    if let Some(index) = start_action {
        chara.action = Some((0.0, index));
        chara.gogo_intro = None;
    }
    (gogo_intro_started, start_action)
}

/// `CActImplCharacter.getNowCharaFrameLooped`: `counter %= 1`, then
/// `floor(counter * len)` clamped — unlike the dancer this shows the last
/// motion entry before wrapping.
pub(crate) fn chara_looped_frame(counter: f32, motion_len: usize) -> usize {
    if motion_len == 0 {
        return 0;
    }
    let counter = if counter.is_finite() {
        counter.rem_euclid(1.0)
    } else {
        0.0
    };
    ((counter * motion_len as f32) as usize).min(motion_len - 1)
}
