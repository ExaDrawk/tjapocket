//! VIDEO (LuaVideoFunc / LuaVideo, `OpenTaiko/src/Lua/Classes/LuaVideo.cs`).
//!
//! Decoding lives in `tja-video`; this file is the Lua face: open a file, run the clock, and hand
//! the picture at the current position to `Texture` as a normal texture handle.
//!
//! With `withAudio`, the file's audio track is loaded as an ordinary sound of the game's mixer (the
//! `SoundHost` this crate already drives), and that sound is the clock: `GetTimestampMs` is what the
//! mixer has played, and the picture follows it, as `CVideoDecoder.msPlayPosition` does (its
//! `audioRing` clock, CVideoDecoder.cs:657-698). Seeking moves both together, and a seek or stop
//! drops the queued audio (CVideoDecoder.Seek:363-372).
//!
//! Deliberate differences from C#:
//! - a missing or unsupported *picture* still returns a handle, and `IsFinished` answers true (C#
//!   leaves it false until a decoder attaches, which can hold a cutscene on a black screen forever);
//! - the audio of a `withAudio` file plays even when the picture cannot be decoded (the decoder
//!   covers fewer profiles than FFmpeg), and `HasAudio` is true once the track has decoded;
//! - without the `video` cargo feature no picture is produced, but the handle and its audio work.

use std::cell::RefCell;

use mlua::{Lua, Result, UserData, UserDataFields, UserDataMethods, Value};
use tja_render::Texture;
use tja_video::Player;

use crate::api::sound::{SoundGroup, SoundHostSlot, SoundRef};
use crate::api::texture::{LuaTexture, TextureState};
use crate::ctx::Ctx;
use crate::world::World;

struct VideoState {
    player: Option<Player>,
    /// The file's audio track as a mixer sound (`withAudio`); when present it clocks the picture.
    audio: Option<SoundRef>,
    /// The host clock the player was last advanced to.
    last_time_ms: i64,
    disposed: bool,
    /// The last frame converted for `Texture`, keyed by its pixel buffer: a picture is converted
    /// once, however many times the script asks for it.
    texture_cache: Option<(usize, Texture)>,
    /// The last second the sound/picture clock was logged (debug builds; the device record).
    last_clock_log_s: i64,
}

/// One `LuaVideo` handle.
pub struct Video {
    world: std::rc::Rc<World>,
    state: RefCell<VideoState>,
}

crate::single_thread!(Video);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`, like
// LuaTexture): the Lua VM is only ever touched from its one thread.
unsafe impl Sync for Video {}

impl Video {
    /// Advances the clock to the host's current game time (the C# CTimer follows the game clock),
    /// or to the audio's played position when the file's sound is the clock.
    fn tick(&self) {
        let now = self.world.time_ms();
        let mut state = self.state.borrow_mut();
        let elapsed = (now - state.last_time_ms).max(0);
        state.last_time_ms = now;
        let audio_ms = state.audio.as_ref().map(SoundRef::timestamp_ms);
        let last_log = state.last_clock_log_s;
        let mut clock_log = None;
        if let Some(player) = state.player.as_mut() {
            match audio_ms {
                Some(ms) => player.set_position_ms(ms),
                None => player.advance(elapsed as f64),
            }
            // The sound/picture record, once a second in debug builds: the clock (the played audio),
            // the position the picture was asked for and the embedded time of the frame shown.
            if audio_ms.is_some() {
                let second = now / 1000;
                if second != last_log {
                    let frame_ts = player.stats().map_or(0.0, |stats| stats.frame_timestamp_ms);
                    let position = player.position_ms();
                    clock_log = Some((
                        second,
                        format!(
                            "LuaVideoClock audio_ms={:.0} pos_ms={position:.0} frame_ts={frame_ts:.0} lag_ms={:.0}",
                            audio_ms.unwrap_or(0.0),
                            position - frame_ts
                        ),
                    ));
                }
            }
        }
        if let Some((second, line)) = clock_log {
            state.last_clock_log_s = second;
            self.world.log(line);
        }
    }

    fn with_player<R>(&self, run: impl FnOnce(&mut Player) -> R) -> Option<R> {
        self.tick();
        let mut state = self.state.borrow_mut();
        if state.disposed {
            return None;
        }
        state.player.as_mut().map(run)
    }

    /// The clock the script reads: the audio's played position when there is one.
    fn timestamp_ms(&self) -> f64 {
        self.tick();
        let state = self.state.borrow();
        match &state.audio {
            Some(audio) => audio.timestamp_ms(),
            None => state.player.as_ref().map_or(0.0, Player::position_ms),
        }
    }
}

impl UserData for Video {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Width", |_, this| {
            Ok(this
                .with_player(|p| p.info().map_or(-1, |i| i.width as i64))
                .unwrap_or(-1))
        });
        fields.add_field_method_get("Height", |_, this| {
            Ok(this
                .with_player(|p| p.info().map_or(-1, |i| i.height as i64))
                .unwrap_or(-1))
        });
        fields.add_field_method_get("DurationMs", |_, this| {
            Ok(this.with_player(|p| p.duration_ms()).unwrap_or(1000.0))
        });
        fields.add_field_method_get("Duration", |_, this| {
            Ok(this
                .with_player(|p| p.duration_ms() / 1000.0)
                .unwrap_or(1.0))
        });
        fields.add_field_method_get("HasAudio", |_, this| {
            // C#: `_video?.HasAudio`. Pocket decodes the track on the audio worker, so it reads
            // true once the mixer knows the sound's length.
            let state = this.state.borrow();
            Ok(state
                .audio
                .as_ref()
                .is_some_and(|audio| audio.duration_ms() > 0.0))
        });
        fields.add_field_method_get("Texture", |lua, this| this.texture(lua));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Start", |_, this, ()| {
            this.with_player(|p| p.play());
            this.with_audio(|audio| audio.play());
            Ok(())
        });
        methods.add_method("Resume", |_, this, ()| {
            this.with_player(|p| p.play());
            this.with_audio(|audio| audio.resume());
            Ok(())
        });
        methods.add_method("Pause", |_, this, ()| {
            this.with_player(|p| p.pause());
            this.with_audio(|audio| audio.pause());
            Ok(())
        });
        methods.add_method("Stop", |_, this, ()| {
            this.with_player(|p| p.stop());
            this.with_audio(|audio| audio.stop());
            Ok(())
        });
        methods.add_method("Reset", |_, this, ()| {
            this.seek(0.0);
            Ok(())
        });
        methods.add_method("GetTimestampMs", |_, this, ()| Ok(this.timestamp_ms()));
        methods.add_method("GetPlayPosition", |_, this, ()| {
            Ok(this.timestamp_ms() / 1000.0)
        });
        methods.add_method("GetSpeed", |_, this, ()| {
            Ok(this.with_player(|p| p.speed()).unwrap_or(1.0))
        });
        methods.add_method("GetPlaySpeed", |_, this, ()| {
            Ok(this.with_player(|p| p.speed()).unwrap_or(1.0))
        });
        methods.add_method("GetVolumePercent", |_, this, ()| {
            Ok(this
                .with_audio(|audio| audio.volume_percent())
                .unwrap_or(100.0))
        });
        methods.add_method("IsFinished", |_, this, ()| {
            Ok(this.with_player(|p| p.is_finished()).unwrap_or(true))
        });
        methods.add_method("SetTimestampMs", |_, this, ms: f64| {
            this.seek(ms);
            Ok(())
        });
        methods.add_method("SetPlayPosition", |_, this, position: f64| {
            this.seek(position * 1000.0);
            Ok(())
        });
        methods.add_method("SetSpeed", |_, this, speed: f64| {
            this.with_player(|p| p.set_speed(speed));
            this.with_audio(|audio| audio.set_speed(speed));
            Ok(())
        });
        methods.add_method("SetPlaySpeed", |_, this, speed: f64| {
            this.with_player(|p| p.set_speed(speed));
            this.with_audio(|audio| audio.set_speed(speed));
            Ok(())
        });
        methods.add_method("SetVolumePercent", |_, this, volume: f64| {
            this.with_audio(|audio| audio.set_volume_percent(volume));
            Ok(())
        });
        methods.add_method("Dispose", |_, this, ()| {
            let (audio, _) = {
                let mut state = this.state.borrow_mut();
                state.player = None;
                state.disposed = true;
                (state.audio.take(), ())
            };
            if let Some(audio) = audio {
                audio.dispose();
            }
            Ok(())
        });
    }
}

impl Video {
    fn with_audio<R>(&self, run: impl FnOnce(&SoundRef) -> R) -> Option<R> {
        let state = self.state.borrow();
        state.audio.as_ref().map(run)
    }

    /// Moves picture and sound to `ms` together (a seek discards the queued audio).
    fn seek(&self, ms: f64) {
        self.with_player(|player| player.seek_ms(ms));
        self.with_audio(|audio| audio.set_timestamp_ms(ms));
    }

    fn texture(&self, lua: &Lua) -> Result<Value> {
        self.tick();
        let mut state = self.state.borrow_mut();
        if state.disposed {
            return empty_texture(lua, &self.world);
        }
        let Some(player) = state.player.as_mut() else {
            return empty_texture(lua, &self.world);
        };
        let Some(frame) = player.current_frame() else {
            return empty_texture(lua, &self.world);
        };
        let key = frame.rgba.as_ptr() as usize;
        if let Some((cached, image)) = &state.texture_cache {
            if *cached == key {
                // The frame cache owns the pixels; the script handle only borrows them, so a
                // dropped handle (the usual `video.Texture:Draw(...)`) frees nothing later.
                let handle =
                    LuaTexture::new(&self.world, TextureState::with_weak(image.downgrade()));
                return Ok(Value::UserData(lua.create_userdata(handle)?));
            }
        }
        let pixels = frame
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|c| {
                (u32::from(c[3]) << 24)
                    | (u32::from(c[0]) << 16)
                    | (u32::from(c[1]) << 8)
                    | u32::from(c[2])
            })
            .collect();
        let image = Texture::from_argb(frame.width as usize, frame.height as usize, pixels);
        image.set_report_origin(tja_render::TextureOrigin::Video);
        let weak = image.downgrade();
        state.texture_cache = Some((key, image));
        let handle = LuaTexture::new(&self.world, TextureState::with_weak(weak));
        Ok(Value::UserData(lua.create_userdata(handle)?))
    }
}

fn empty_texture(lua: &Lua, world: &std::rc::Rc<World>) -> Result<Value> {
    let handle = LuaTexture::new(world, TextureState::empty());
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

/// The C# handle for a file that did not open: `_video` null, so Width/Height are -1 and Duration 1.
fn empty_video(lua: &Lua, world: &std::rc::Rc<World>, audio: Option<SoundRef>) -> Result<Value> {
    let handle = Video {
        world: world.clone(),
        state: RefCell::new(VideoState {
            player: None,
            audio,
            last_time_ms: world.time_ms(),
            disposed: false,
            texture_cache: None,
            last_clock_log_s: -1,
        }),
    };
    Ok(Value::UserData(lua.create_userdata(handle)?))
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;

    let c = ctx.clone();
    table.set(
        "CreateVideo",
        lua.create_function(
            move |lua, (_this, path, with_audio): (Value, String, Option<bool>)| {
                open(lua, &c, &path, false, with_audio.unwrap_or(false))
            },
        )?,
    )?;

    let c = ctx.clone();
    table.set(
        "CreateVideoFromAbsolutePath",
        lua.create_function(
            move |lua, (_this, path, with_audio): (Value, String, Option<bool>)| {
                open(lua, &c, &path, true, with_audio.unwrap_or(false))
            },
        )?,
    )?;

    let c = ctx.clone();
    table.set(
        "CreateVideoFromPath",
        lua.create_function(
            move |lua, (_this, path, with_audio): (Value, String, Option<bool>)| {
                open(lua, &c, &path, false, with_audio.unwrap_or(false))
            },
        )?,
    )?;

    lua.globals().set("VIDEO", table)
}

fn open(lua: &Lua, ctx: &Ctx, path: &str, absolute: bool, with_audio: bool) -> Result<Value> {
    let resolved = if absolute {
        crate::api::resolve_absolute_path(path)
    } else {
        ctx.resolve_asset(path)
    };
    let Some(full) = resolved else {
        if absolute {
            ctx.world().log(format!(
                "Lua Video: '{path}' is not an absolute path; no video."
            ));
        } else {
            ctx.world().log(format!(
                "Lua Video: '{path}' is outside the skin folder; no video."
            ));
        }
        return empty_video(lua, ctx.world(), None);
    };
    if !full.is_file() {
        ctx.world().log(format!(
            "Lua Video: '{}' was not found; no video.",
            full.display()
        ));
        return empty_video(lua, ctx.world(), None);
    }
    // The audio track goes through the same mixer as SOUND: one sound per video, in the song
    // playback group (CVideoDecoder.OpenAudio's `ESoundGroup.SongPlayback`).
    let audio = if with_audio {
        let slot = ctx.world().state::<SoundHostSlot>();
        let sound = SoundRef::queued(&slot, SoundGroup::SongPlayback, true, full.clone());
        sound.build(ctx);
        Some(sound)
    } else {
        None
    };
    match Player::open(&full) {
        Ok(player) => {
            let handle = Video {
                world: ctx.world().clone(),
                state: RefCell::new(VideoState {
                    player: Some(player),
                    audio,
                    last_time_ms: ctx.world().time_ms(),
                    disposed: false,
                    texture_cache: None,
                    last_clock_log_s: -1,
                }),
            };
            Ok(Value::UserData(lua.create_userdata(handle)?))
        }
        Err(error) => {
            // One line, then the script keeps running without a picture (never a hang); a
            // withAudio track still plays.
            ctx.world().log(format!(
                "Lua Video: '{}': {error}; no video.",
                full.display()
            ));
            empty_video(lua, ctx.world(), audio)
        }
    }
}
