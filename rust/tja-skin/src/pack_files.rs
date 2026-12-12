use super::*;

fn first_numbered_pack(root: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut packs = std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let number = entry.file_name().to_str()?.parse::<u32>().ok()?;
            entry.path().is_dir().then_some((number, entry.path()))
        })
        .collect::<Vec<_>>();
    packs.sort_by_key(|(number, _)| *number);
    packs.into_iter().next().map(|(_, path)| path)
}

fn numbered_pack(root: &std::path::Path, number: u32) -> Option<std::path::PathBuf> {
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .find_map(|entry| {
            (entry.file_name().to_str()?.parse::<u32>().ok() == Some(number)
                && entry.path().is_dir())
            .then_some(entry.path())
        })
}

/// A selected notes/judges pack plus the skin's first pack as its fallback.
/// OpenTaiko takes a missing file from the first pack, so a partial selected
/// pack never borrows another skin's assets.
#[derive(Clone, Debug, Default)]
pub(crate) struct PackFiles {
    pub(crate) selected: Option<std::path::PathBuf>,
    pub(crate) fallback: Option<std::path::PathBuf>,
}

impl PackFiles {
    pub(crate) fn for_pack(root: &std::path::Path, number: Option<u32>) -> Self {
        let fallback = first_numbered_pack(root);
        let selected = number
            .and_then(|number| numbered_pack(root, number))
            .or_else(|| fallback.clone());
        Self { selected, fallback }
    }

    pub(crate) fn file(&self, name: &str) -> Option<std::path::PathBuf> {
        for root in [self.selected.as_ref(), self.fallback.as_ref()]
            .into_iter()
            .flatten()
        {
            let path = root.join(name);
            if path.is_file() {
                return Some(path);
            }
        }
        None
    }

    pub(crate) fn dir(&self, name: &str) -> Option<std::path::PathBuf> {
        for root in [self.selected.as_ref(), self.fallback.as_ref()]
            .into_iter()
            .flatten()
        {
            let path = root.join(name);
            if path.is_dir() {
                return Some(path);
            }
        }
        None
    }

    pub(crate) fn texture(&self, name: &str) -> Option<Texture> {
        self.file(name)
            .and_then(|path| texture::from_file(&path).ok())
    }

    pub(crate) fn hit_effect_path(
        &self,
        root: &std::path::Path,
        kind: HitEffectTexture,
    ) -> Option<std::path::PathBuf> {
        let name = match kind {
            HitEffectTexture::Explosion => "Explosion.png",
            HitEffectTexture::ExplosionBig => "Explosion_Big.png",
            HitEffectTexture::Fireworks => "FireWorks.png",
        };
        self.file(&format!("Hit/{name}")).or_else(|| {
            let path = root.join("Graphics/5_Game/10_Effects/Hit").join(name);
            path.is_file().then_some(path)
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub enum HitEffectTexture {
    Explosion,
    ExplosionBig,
    Fireworks,
}

/// Resolve hit artwork with the same selected-pack, first-pack and legacy order
/// for both the raster renderer and Android's sprite upload.
pub fn hit_effect_path(
    root: &std::path::Path,
    pack: Option<u32>,
    kind: HitEffectTexture,
) -> Option<std::path::PathBuf> {
    let packs = PackFiles::for_pack(&root.join("Graphics/5_Game/Notes Skin (Taiko)"), pack);
    packs.hit_effect_path(root, kind)
}

type TaikoAtlasTextures = (
    Texture,
    Option<Texture>,
    Option<Texture>,
    Option<Texture>,
    Option<Texture>,
);
pub(crate) fn modern_taiko_atlas(
    packs: &PackFiles,
    cell: (u32, u32),
) -> Result<TaikoAtlasTextures, String> {
    let load = |name: &str| {
        packs
            .file(name)
            .ok_or_else(|| format!("missing note pack file {name}"))
            .and_then(|path| texture::from_file(&path).map_err(|e| e.to_string()))
    };
    let notes = load("Notes.png")?;
    let rolls = load("Rolls.png")?;
    let balloons = load("Balloons.png")?;
    let circle = load("HitCircle.png")?;
    let (w, h) = (cell.0 as usize, cell.1 as usize);
    if w == 0
        || h == 0
        || notes.width < 6 * w
        || rolls.width < 6 * w
        || balloons.width < 4 * w
        || circle.width < w
        || circle.height < h
        || notes.height < h
        || rolls.height < h
        || balloons.height < h
    {
        return Err("音符パックの画像サイズが不正です".into());
    }
    let rows = (notes.height / h)
        .max(rolls.height / h)
        .max(balloons.height / h);
    let atlas_w = w.checked_mul(13).ok_or("音符画像が大きすぎます")?;
    let atlas_h = h.checked_mul(rows).ok_or("音符画像が大きすぎます")?;
    let length = atlas_w
        .checked_mul(atlas_h)
        .filter(|n| *n <= 64_000_000)
        .ok_or("音符画像が大きすぎます")?;
    let mut pixels = vec![0; length];
    for row in 0..rows {
        for (source, first, count, destination) in [
            (&circle, 0, 1, 0),
            (&notes, 0, 4, 1),
            (&rolls, 0, 6, 5),
            (&balloons, 0, 2, 11),
        ] {
            let source_row = row.min(source.height / h - 1);
            for y in 0..h {
                let src = (source_row * h + y) * source.width + first * w;
                let dst = (row * h + y) * atlas_w + destination * w;
                pixels[dst..dst + count * w].copy_from_slice(&source.pixels[src..src + count * w]);
            }
        }
    }
    let crop = |source: &Texture, column: usize, count: usize| {
        let width = count * w;
        let height = source.height / h * h;
        let mut pixels = vec![0; width * height];
        for y in 0..height {
            let src = y * source.width + column * w;
            pixels[y * width..(y + 1) * width].copy_from_slice(&source.pixels[src..src + width]);
        }
        Texture::from_argb(width, height, pixels)
    };
    let fuse = (balloons.width >= 7 * w).then(|| crop(&balloons, 4, 3));
    Ok((
        Texture::from_argb(atlas_w, atlas_h, pixels),
        Some(crop(&notes, 4, 1)),
        Some(crop(&notes, 5, 1)),
        Some(crop(&balloons, 2, 2)),
        fuse,
    ))
}

pub(crate) fn draw_senote_texture(
    frame: &mut Frame,
    tex: &Texture,
    row: usize,
    cell: (u32, u32),
    x: f32,
    y: f32,
    gs: f32,
) {
    let (cw, ch) = (cell.0 as usize, cell.1 as usize);
    if cw == 0 || ch == 0 {
        return;
    }
    let Some(top) = row.checked_mul(ch) else {
        return;
    };
    if top + ch > tex.height || cw > tex.width {
        return;
    }
    let dw = cw as f32 * gs;
    let dh = ch as f32 * gs;
    tex.blit(frame, 0, top, cw, ch, x, y, dw, dh);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SenoteSheet {
    Main,
    Extension,
}

/// Resolve OpenTaiko's additive-effect flag; its default is enabled.
pub(crate) fn configured_blend_mode(value: Option<&str>) -> BlendMode {
    let additive = value
        .map(|value| {
            matches!(
                value
                    .split(',')
                    .next()
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase()
                    .as_str(),
                "1" | "on" | "true"
            )
        })
        .unwrap_or(true);
    if additive {
        BlendMode::Add
    } else {
        BlendMode::Normal
    }
}

/// Stable texture slots shared with Android's `GpuNotesView` command buffer.
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameplaySpriteTexture {
    Notes = 0,
    Senotes = 1,
    SenotesExtension = 2,
    SoulExplosion = 3,
    ChipEffect = 4,
    GogoLane = 5,
    GaugeBase = 6,
    GaugeFill = 7,
    GaugeClear = 8,
    GaugeSoul = 9,
    TaikoDonFlash = 10,
    TaikoKaFlash = 11,
    Score = 12,
    ScoreAdd = 13,
    Combo = 14,
    ComboBig = 15,
    ComboMidium = 16,
    ComboHuge = 17,
    ComboText = 18,
    ComboGuide0 = 19,
    ComboGuide1 = 20,
    ComboGuide2 = 21,
    ComboEffect = 22,
    JudgePopup = 23,
    Mine = 24,
    Swap = 25,
    Adlib = 26,
    Kusudama = 27,
    FuseRoll = 28,
    Bar = 29,
    LuaBackground = 30,
    /// `CActFIFOStart` curtain textures (Graphics/4_SongLoading). The ids sit
    /// above the LuaBackground dynamic range (30..30+128) so the platform
    /// renderer never mistakes them for dynamic background slots.
    FifoFade = 160,
    FifoBg = 161,
    FifoBgWait = 162,
    FifoPlate = 163,
    FifoChara = 164,
    HitExplosion = 165,
    HitExplosionBig = 166,
    PanelLabels = 167,
    /// Four 15-frame judge-face sequences, slots 168..227.
    HitFace = 168,
    CharacterLayer = 1613,
    ComboBalloon = 1614,
    ComboBalloonNumber = 1615,
    TaikoHud = 228,
    RollFrame = 229,
    BalloonFrame = 230,
    RollNumber = 231,
    BalloonBreaking = 232,
    BalloonRainbow = 238,
    Fireworks = 239,
    BalloonChara = 240,
    /// BalloonChara reserves 240..623 for three 128-frame sequences.
    FuseBalloonFrame = 624,
    FuseBalloonNumber = 625,
    KusudamaNumber = 626,
    /// Android caches 128 frames per phase; longer sequences retain the CPU path.
    KusudamaCharaBreaking = 627,
    KusudamaCharaBroke = 755,
    KusudamaCharaMiss = 883,
    KusudamaCharaIdle = 1011,
    /// Same preloaded catalog as backgrounds, drawn in the foreground order.
    KusudamaLua = 1139,
    LaneFlashRed = 1267,
    LaneFlashBlue = 1268,
    LaneFlashHit = 1269,
    LaneFrame = 1270,
    LaneMainEdge = 1271,
    LaneSubEdge = 1272,
    LaneFrameTower = 1273,
    GogoFire = 1274,
    GogoSplash = 1275,
    ScoreRankPopup = 1276,
    GaugeSoulFire = 1277,
    GaugeRainbow = 1278,
    GaugeFlash = 1279,
    GaugeLine = 1406,
    EndingLua = 1407,
    BranchBaseNormal = 1600,
    BranchBaseExpert = 1601,
    BranchBaseMaster = 1602,
    BranchTextNormal = 1603,
    BranchTextExpert = 1604,
    BranchTextMaster = 1605,
    BarBranch = 1606,
    LevelUp = 1607,
    LevelDown = 1608,
    GaugeNormaBase = 1609,
    GaugeKillzone = 1610,
    HitBomb = 1611,
    Runner = 1612,
    BalloonPuchi = 158,
}

/// One nearest-neighbour sprite draw in the 1920x1080 gameplay coordinate
/// space. The fixed-width form is copied to the platform renderer without
/// allocating a per-frame object list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GameplaySpriteDraw {
    pub texture: GameplaySpriteTexture,
    /// Runtime texture index for a Lua background sprite, if any.
    pub dynamic_texture_index: Option<u16>,
    pub source: (usize, usize, usize, usize),
    pub destination: (f32, f32, f32, f32),
    pub opacity: f32,
    pub tint: u32,
    /// Audio-clock anchor and logical pixels/second for a sprite that moves
    /// linearly between producer frames (regular note heads and SENotes).
    pub anchor_time_ms: f32,
    pub velocity: (f32, f32),
    pub rotation_degrees: f32,
    pub flip_x: bool,
    pub blend_mode: BlendMode,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct StaticGameplayBackgroundLayer {
    pub(crate) texture_slot: Option<u16>,
    pub(crate) width: usize,
    pub(crate) height: usize,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct TrainingBackgroundLayout {
    pub(crate) width: f32,
    pub(crate) up_y: f32,
    pub(crate) down: (f32, f32),
}

/// Immutable layout for the OpenTaiko static gameplay background layers.
/// Keeping this small value separate lets Android emit GPU sprite commands
/// without contending with the mutable skin renderer that rasterizes actors.
#[derive(Clone, Copy, Debug)]
pub struct StaticGameplayBackgroundSpriteWriter {
    pub(crate) resolution_y: f32,
    pub(crate) training: Option<TrainingBackgroundLayout>,
    pub(crate) layers: [Option<StaticGameplayBackgroundLayer>; 5],
}

impl StaticGameplayBackgroundSpriteWriter {
    pub fn write(
        &self,
        scale: f32,
        now_ms: f64,
        mut emit: impl FnMut(GameplaySpriteDraw) -> bool,
    ) -> bool {
        let mut emitted = 0;
        let complete = visit_static_gameplay_background_layout(
            self.resolution_y,
            self.training,
            self.layers,
            scale,
            now_ms,
            &mut |_, texture_slot, width, height, x, y| {
                let Some(dynamic_texture_index) = texture_slot else {
                    return false;
                };
                emitted += 1;
                emit(GameplaySpriteDraw {
                    texture: GameplaySpriteTexture::LuaBackground,
                    dynamic_texture_index: Some(dynamic_texture_index),
                    source: (0, 0, width, height),
                    destination: (x, y, width as f32 * scale, height as f32 * scale),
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
        complete && emitted > 0
    }
}

pub(crate) fn visit_static_gameplay_background_layout(
    resolution_y: f32,
    training: Option<TrainingBackgroundLayout>,
    layers: [Option<StaticGameplayBackgroundLayer>; 5],
    scale: f32,
    now_ms: f64,
    visit: &mut impl FnMut(usize, Option<u16>, usize, usize, f32, f32) -> bool,
) -> bool {
    if let Some(training) = training {
        // CActImplTrainingMode: one horizontal row, then Down. The static
        // Play/Pause instruction image is omitted; Android supplies the drum.
        if let Some(layer) = layers[0] {
            let width = layer.width.max(1) as f32;
            let scroll = (now_ms.max(0.0) / 16.0).floor().rem_euclid(width as f64) as f32;
            for tile in 0..(training.width / width).ceil() as usize + 2 {
                if !visit(
                    0,
                    layer.texture_slot,
                    layer.width,
                    layer.height,
                    (tile as f32 * width - scroll) * scale,
                    training.up_y * scale,
                ) {
                    return false;
                }
            }
        }
        if let Some(layer) = layers[3] {
            if !visit(
                3,
                layer.texture_slot,
                layer.width,
                layer.height,
                training.down.0 * scale,
                training.down.1 * scale,
            ) {
                return false;
            }
        }
        return true;
    }
    let seconds = (now_ms.max(0.0) / 1000.0) as f32;
    let loop_width = layers[0].map(|layer| layer.width as f32).unwrap_or(492.0);
    let loop_height = layers[0].map(|layer| layer.height as f32).unwrap_or(231.0);
    let scroll_x = -(seconds * 59.0).rem_euclid(loop_width);
    let scroll_y = (seconds * 14.0).rem_euclid(loop_height);

    if let Some(layer) = layers[0] {
        for i in 0..6 {
            let x = scroll_x + loop_width * i as f32;
            for row in -2..=1 {
                if !visit(
                    0,
                    layer.texture_slot,
                    layer.width,
                    layer.height,
                    x * scale,
                    (row as f32 * loop_height + scroll_y) * scale,
                ) {
                    return false;
                }
            }
        }
    }
    if let Some(layer) = layers[1] {
        for i in 0..6 {
            let x = scroll_x + loop_width * i as f32;
            for row in -1..=2 {
                if !visit(
                    1,
                    layer.texture_slot,
                    layer.width,
                    layer.height,
                    x * scale,
                    (row as f32 * loop_height - scroll_y) * scale,
                ) {
                    return false;
                }
            }
        }
    }
    if let Some(layer) = layers[2] {
        let phase = (seconds * 300.0).rem_euclid(600.0);
        let (x, y) = if phase < 270.0 {
            (
                phase * 0.9258,
                (phase * std::f32::consts::PI / 270.0).sin() * 40.0,
            )
        } else {
            let x = 250.0 + (phase - 270.0) * 0.24;
            let y = if phase < 490.0 {
                -((phase - 270.0) * std::f32::consts::PI / 170.0).sin() * 15.0
            } else {
                let end = -(220.0 * std::f32::consts::PI / 170.0).sin() * 15.0;
                end + ((phase - 490.0) / 110.0) * -end
            };
            (x, y)
        };
        for i in 0..6 {
            let tile_x = scroll_x + loop_width * i as f32 - x;
            if !visit(
                2,
                layer.texture_slot,
                layer.width,
                layer.height,
                tile_x * scale,
                (-y) * scale,
            ) {
                return false;
            }
        }
    }
    if let Some(layer) = layers[3] {
        if !visit(
            3,
            layer.texture_slot,
            layer.width,
            layer.height,
            0.0,
            resolution_y / 2.0 * scale,
        ) {
            return false;
        }
    }
    if let Some(layer) = layers[4] {
        let period = layer.width.max(1) as f32;
        let scroll = (seconds * 250.0).rem_euclid(period);
        for i in 0..3 {
            if !visit(
                4,
                layer.texture_slot,
                layer.width,
                layer.height,
                (period * i as f32 - scroll) * scale,
                resolution_y / 2.0 * scale,
            ) {
                return false;
            }
        }
    }
    true
}

impl GameplaySpriteDraw {
    pub const FLOAT_COUNT: usize = 16;
}

pub(crate) const MAX_BACKGROUND_SPRITES: usize = 1024;
pub(crate) const MAX_BACKGROUND_SPRITE_TEXTURES: usize = 128;

#[derive(Clone, Debug)]
pub(crate) struct BackgroundSpriteAsset {
    pub(crate) relative_path: String,
    pub(crate) source_path: std::path::PathBuf,
    pub(crate) texture: Option<Texture>,
}

pub(crate) fn static_gameplay_sprite(
    texture: GameplaySpriteTexture,
    source: (usize, usize, usize, usize),
    destination: (f32, f32, f32, f32),
    opacity: f32,
) -> GameplaySpriteDraw {
    GameplaySpriteDraw {
        texture,
        dynamic_texture_index: None,
        source,
        destination,
        opacity,
        tint: 0xFFFF_FFFF,
        anchor_time_ms: 0.0,
        velocity: (0.0, 0.0),
        rotation_degrees: 0.0,
        flip_x: false,
        blend_mode: BlendMode::Normal,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn animated_gameplay_sprite(
    texture: GameplaySpriteTexture,
    source: (usize, usize, usize, usize),
    destination: (f32, f32, f32, f32),
    opacity: f32,
    anchor_time_ms: f32,
    velocity: (f32, f32),
    rotation_degrees: f32,
    flip_x: bool,
) -> GameplaySpriteDraw {
    GameplaySpriteDraw {
        texture,
        dynamic_texture_index: None,
        source,
        destination,
        opacity,
        tint: 0xFFFF_FFFF,
        anchor_time_ms,
        velocity,
        rotation_degrees,
        flip_x,
        blend_mode: BlendMode::Normal,
    }
}

pub(crate) fn draw_texture_gameplay_sprite(
    frame: &mut Frame,
    texture: &Texture,
    command: GameplaySpriteDraw,
) -> bool {
    let (sx, sy, sw, sh) = command.source;
    if sw == 0
        || sh == 0
        || sx > texture.width.saturating_sub(sw)
        || sy > texture.height.saturating_sub(sh)
    {
        return false;
    }
    let (x, y, width, height) = command.destination;
    if command.rotation_degrees != 0.0 || command.flip_x {
        texture.blit_rotated_linear_flip(
            frame,
            sx,
            sy,
            sw,
            sh,
            x + width / 2.0,
            y + height / 2.0,
            width,
            height,
            command.rotation_degrees,
            command.opacity,
            (command.tint != 0xFFFF_FFFF).then_some(command.tint),
            command.blend_mode,
            command.flip_x,
        );
    } else if command.opacity == 1.0
        && command.tint == 0xFFFF_FFFF
        && command.blend_mode == BlendMode::Normal
    {
        texture.blit_linear(frame, sx, sy, sw, sh, x, y, width, height);
    } else {
        texture.blit_with_opacity_tint_blend(
            frame,
            sx,
            sy,
            sw,
            sh,
            x,
            y,
            width,
            height,
            command.opacity,
            Some(command.tint),
            command.blend_mode,
        );
    }
    true
}

/// OpenTaiko's default SENote rows, including the special extension sheet.
pub(crate) fn senote_source(
    kind: NoteType,
    fixed_row: Option<i32>,
) -> Option<(SenoteSheet, usize)> {
    let extension_row = match kind {
        NoteType::Kadon => Some(0),
        NoteType::Mine => Some(1),
        NoteType::FuseRoll => Some(2),
        NoteType::Kusudama => Some(3),
        _ => None,
    };
    if let Some(row) = extension_row {
        return Some((SenoteSheet::Extension, row));
    }
    let default_row = match kind {
        NoteType::Don => Some(0),
        NoteType::Kat => Some(3),
        NoteType::DonBig | NoteType::DonHand => Some(5),
        NoteType::KatBig | NoteType::KatHand => Some(6),
        NoteType::Roll | NoteType::RollKat => Some(7),
        NoteType::RollBig | NoteType::RollClap => Some(10),
        NoteType::Balloon => Some(11),
        NoteType::Adlib => None,
        _ => Some(0),
    };
    let row = fixed_row
        .and_then(|value| usize::try_from(value).ok())
        .or(default_row)?;
    Some((SenoteSheet::Main, row))
}

/// Return the GOGO lane reveal scale and the top offset in the reference
/// SimpleStyle 195px lane space. CActImplLaneTaiko uses these same 18ms steps.
pub fn gogo_lane_reveal(elapsed_ms: f32) -> (f32, f32) {
    let tick = (elapsed_ms.max(0.0) / 18.0).floor() as usize;
    match tick.min(17) {
        0..=4 => (0.2, 54.0),
        5 => (0.4, 40.0),
        6 => (0.6, 26.0),
        7..=8 => (0.8, 13.0),
        _ => (1.0, 0.0),
    }
}

pub(crate) fn note_animation_row(
    animated: bool,
    rows: usize,
    combo: u32,
    musical_phase: i64,
    milestone_elapsed_ms: Option<f64>,
) -> usize {
    let last_row = rows.saturating_sub(1).min(2);
    if !animated || last_row == 0 || combo < 50 {
        return 0;
    }
    let phase = musical_phase.rem_euclid(4) as usize;
    let milestone_ended = milestone_elapsed_ms.unwrap_or(f64::INFINITY).max(0.0) >= 664.0;
    let row = if combo >= 300 {
        if phase % 2 == 1 {
            if milestone_ended {
                2
            } else {
                1
            }
        } else {
            0
        }
    } else if combo >= 150 {
        usize::from(phase % 2 == 1)
    } else if phase <= 1 && milestone_ended {
        1
    } else {
        0
    };
    row.min(last_row)
}

const JUDGE_TOTAL_MS: f32 = 410.0;
const JUDGE_FADE_START_MS: f32 = 360.0;
const JUDGE_FADE_MS: f32 = JUDGE_TOTAL_MS - JUDGE_FADE_START_MS;

/// Returns the reference judge popup's translation multiplier and opacity.
/// The translation is -1 at the start and eases to 0 at 410ms.
pub(crate) fn judge_animation_values(elapsed_ms: f32) -> (f32, f32) {
    let elapsed_ms = elapsed_ms.max(0.0).floor();
    let progress = (elapsed_ms / JUDGE_TOTAL_MS).clamp(0.0, 1.0);
    let move_value = -(1.0 - progress).powi(3);
    let opacity = if elapsed_ms <= JUDGE_FADE_START_MS {
        1.0
    } else {
        (255.0 - ((elapsed_ms - JUDGE_FADE_START_MS) / JUDGE_FADE_MS) * 255.0)
            .clamp(0.0, 255.0)
            .trunc()
            / 255.0
    };
    (move_value, opacity)
}

/// OpenTaiko Notes.png column layout (NotesManager.NoteTextureColumn):
/// 1=ドン, 2=カッ, 3=大ドン, 4=大カッ, 5=連打, 11=風船. Column 0 is unused
/// by the regular path (DrawNoteTexture uses these columns verbatim).
pub fn note_column(kind: NoteType) -> usize {
    match kind {
        NoteType::Don => 1,
        NoteType::Kat => 2,
        NoteType::DonBig | NoteType::DonHand => 3,
        NoteType::KatBig | NoteType::KatHand => 4,
        NoteType::Roll => 5,
        NoteType::RollBig => 6,
        NoteType::Balloon | NoteType::FuseRoll => 11,
        NoteType::Kusudama | NoteType::Mine | NoteType::Adlib | NoteType::Kadon => 0,
        _ => 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RollTextureKind {
    Notes,
    FuseRoll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RollColumns {
    pub(crate) texture: RollTextureKind,
    pub(crate) head: usize,
    pub(crate) body: usize,
    pub(crate) tail: usize,
}

pub(crate) fn roll_columns(kind: NoteType) -> Option<RollColumns> {
    match kind {
        NoteType::Roll | NoteType::RollKat => Some(RollColumns {
            texture: RollTextureKind::Notes,
            head: 5,
            body: 6,
            tail: 7,
        }),
        NoteType::RollBig | NoteType::RollClap => Some(RollColumns {
            texture: RollTextureKind::Notes,
            head: 8,
            body: 9,
            tail: 10,
        }),
        NoteType::FuseRoll => Some(RollColumns {
            texture: RollTextureKind::FuseRoll,
            // FuseRoll.png is the same three-cell roll strip, normalized to
            // column zero instead of Notes.png's roll origin at column five.
            head: 0,
            body: 1,
            tail: 2,
        }),
        _ => None,
    }
}
