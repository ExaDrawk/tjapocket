//! SOUND (LuaSoundFunc / LuaSound) on top of an audio host, and the playback rules of FDK
//! `CSystemSound` that LuaSound drives.
//!
//! Mirrors `OpenTaiko/src/Lua/Classes/LuaSound.cs`, `OpenTaiko/src/Common/CSkin.cs` (`CSystemSound`)
//! and the BGM hold of `CStageTransition`. Deviations kept on purpose: the file check and the decode
//! run synchronously once the host is attached (the C# render-thread build becomes a FIFO that runs
//! at attach time), and HITSOUNDSLIST is not part of this module yet.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

use mlua::{Lua, UserData, UserDataFields, UserDataMethods, Value};

use crate::ctx::{Ctx, ScriptKind};

/// The audio device's handle for one loaded file. Only the host interprets it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostHandle(pub u64);

/// `ESoundGroup`: which hold rules a sound follows during a transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundGroup {
    SoundEffect,
    Voice,
    SongPlayback,
    SongPreview,
}

/// The audio backend. The Android player (tja-app) and tests implement it; the host never sees Lua.
/// Calls arrive in the order the C# `CSystemSound` makes them, so a host may rely on that order.
pub trait SoundHost {
    /// Opens `path` (already checked to exist) for playback in `group`. An `Err` is a decode failure:
    /// the sound reports it and stays unloaded.
    fn load(&mut self, path: &Path, group: SoundGroup) -> Result<HostHandle, String>;
    /// Frees a handle (the sound was disposed or collected).
    fn release(&mut self, handle: HostHandle);
    /// `tPlay(false)`: start from the beginning.
    fn play(&mut self, handle: HostHandle, looping: bool);
    /// `tPlay(true)` (tResume): continue from the paused position.
    fn resume(&mut self, handle: HostHandle, looping: bool);
    /// `tStop(false)`: stop and rewind.
    fn stop(&mut self, handle: HostHandle);
    /// `tStop(true)`: pause at the current position.
    fn pause(&mut self, handle: HostHandle);
    fn set_loop(&mut self, handle: HostHandle, looping: bool);
    /// `SetGain`: volume in whole percent.
    fn set_volume(&mut self, handle: HostHandle, percent: i32);
    /// `GetGainPercent`.
    fn volume(&self, handle: HostHandle) -> f64;
    fn set_pan(&mut self, handle: HostHandle, pan: i32);
    fn pan(&self, handle: HostHandle) -> i32;
    fn set_speed(&mut self, handle: HostHandle, speed: f64);
    fn speed(&self, handle: HostHandle) -> f64;
    /// `tSetPosition`: seek to `ms`.
    fn seek(&mut self, handle: HostHandle, ms: i64);
    fn position(&self, handle: HostHandle) -> f64;
    fn duration(&self, handle: HostHandle) -> f64;
    fn is_playing(&self, handle: HostHandle) -> bool;
    fn is_finished(&self, handle: HostHandle) -> bool;
}

/// The silent default host. Every file "loads", nothing sounds, and the values a script sets read
/// back unchanged (volume, pan, speed, loop, position). A play ends at once: `IsFinished` turns true
/// and `IsPlaying` stays false, so a script that waits for the end does not hang.
#[derive(Default)]
pub struct NullSoundHost {
    next: u64,
    voices: HashMap<HostHandle, Voice>,
}

#[derive(Clone, Copy)]
struct Voice {
    volume: i32,
    pan: i32,
    speed: f64,
    looping: bool,
    position: f64,
    finished: bool,
}

impl Default for Voice {
    fn default() -> Voice {
        Voice {
            volume: 100,
            pan: 0,
            speed: 1.0,
            looping: false,
            position: 0.0,
            finished: false,
        }
    }
}

impl NullSoundHost {
    fn with_voice(&mut self, handle: HostHandle, change: impl FnOnce(&mut Voice)) {
        if let Some(voice) = self.voices.get_mut(&handle) {
            change(voice);
        }
    }
}

impl SoundHost for NullSoundHost {
    fn load(&mut self, _path: &Path, _group: SoundGroup) -> Result<HostHandle, String> {
        self.next += 1;
        let handle = HostHandle(self.next);
        self.voices.insert(handle, Voice::default());
        Ok(handle)
    }
    fn release(&mut self, handle: HostHandle) {
        self.voices.remove(&handle);
    }
    fn play(&mut self, handle: HostHandle, looping: bool) {
        self.with_voice(handle, |v| {
            v.position = 0.0;
            v.finished = !looping;
        });
    }
    fn resume(&mut self, handle: HostHandle, looping: bool) {
        self.with_voice(handle, |v| v.finished = !looping);
    }
    fn stop(&mut self, handle: HostHandle) {
        self.with_voice(handle, |v| {
            v.position = 0.0;
            v.finished = false;
        });
    }
    fn pause(&mut self, handle: HostHandle) {
        self.with_voice(handle, |v| v.finished = false);
    }
    fn set_loop(&mut self, handle: HostHandle, looping: bool) {
        self.with_voice(handle, |v| v.looping = looping);
    }
    fn set_volume(&mut self, handle: HostHandle, percent: i32) {
        self.with_voice(handle, |v| v.volume = percent);
    }
    fn volume(&self, handle: HostHandle) -> f64 {
        self.voices
            .get(&handle)
            .map_or(100.0, |v| f64::from(v.volume))
    }
    fn set_pan(&mut self, handle: HostHandle, pan: i32) {
        self.with_voice(handle, |v| v.pan = pan);
    }
    fn pan(&self, handle: HostHandle) -> i32 {
        self.voices.get(&handle).map_or(0, |v| v.pan)
    }
    fn set_speed(&mut self, handle: HostHandle, speed: f64) {
        self.with_voice(handle, |v| v.speed = speed);
    }
    fn speed(&self, handle: HostHandle) -> f64 {
        self.voices.get(&handle).map_or(1.0, |v| v.speed)
    }
    fn seek(&mut self, handle: HostHandle, ms: i64) {
        self.with_voice(handle, |v| v.position = ms as f64);
    }
    fn position(&self, handle: HostHandle) -> f64 {
        self.voices.get(&handle).map_or(0.0, |v| v.position)
    }
    fn duration(&self, _handle: HostHandle) -> f64 {
        0.0
    }
    fn is_playing(&self, _handle: HostHandle) -> bool {
        false
    }
    fn is_finished(&self, handle: HostHandle) -> bool {
        self.voices.get(&handle).is_some_and(|v| v.finished)
    }
}

/// The world's audio state (`world.state::<SoundHostSlot>()`): the host, the sounds waiting for it,
/// and the BGM hold of a transition. `Default` is the silent host, so sounds load at once.
pub struct SoundHostSlot {
    /// `None` while the audio device is not up: new sounds wait in `waiting`.
    host: RefCell<Option<Box<dyn SoundHost>>>,
    /// Work that needs the host, run in order (C# `Game.AsyncActions`).
    waiting: RefCell<VecDeque<Box<dyn FnOnce()>>>,
    /// `CStageTransition.HoldsNewBgm`: set by the transition while it brings a stage in.
    holds_new_bgm: Cell<bool>,
    /// BGM played during the hold (`CSystemSound._heldSounds`).
    held: RefCell<Vec<Weak<RefCell<SoundInner>>>>,
}

impl Default for SoundHostSlot {
    fn default() -> SoundHostSlot {
        let silent: Box<dyn SoundHost> = Box::new(NullSoundHost::default());
        SoundHostSlot {
            host: RefCell::new(Some(silent)),
            waiting: RefCell::new(VecDeque::new()),
            holds_new_bgm: Cell::new(false),
            held: RefCell::new(Vec::new()),
        }
    }
}

impl SoundHostSlot {
    /// Installs the audio host and runs everything that waited for it, in order. Handles from an
    /// earlier host are not migrated: attach once, at startup.
    pub fn attach(&self, host: Box<dyn SoundHost>) {
        *self.host.borrow_mut() = Some(host);
        self.drain();
    }

    /// Removes the host: sounds created from now on wait until `attach`.
    pub fn detach(&self) {
        *self.host.borrow_mut() = None;
    }

    pub fn is_ready(&self) -> bool {
        self.host.borrow().is_some()
    }

    /// `CStageTransition.HoldsNewBgm`: while true, BGM of non-exempt scripts is held.
    pub fn set_holds_new_bgm(&self, holds: bool) {
        self.holds_new_bgm.set(holds);
    }

    /// `CSystemSound.ReleaseHeld`: plays the held BGM, in the order it was held.
    pub fn release_held(self: &Rc<Self>) {
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for weak in held {
            let Some(inner) = weak.upgrade() else {
                continue;
            };
            let sound = SoundRef(inner);
            if let Some((resume, timestamp)) = sound.take_held() {
                sound.t_play(resume);
                if let Some(ms) = timestamp {
                    sound.set_timestamp_raw(ms);
                }
            }
        }
    }

    /// `CSystemSound.DropHeld`: forgets the held BGM without playing it.
    pub fn drop_held(&self) {
        let held = std::mem::take(&mut *self.held.borrow_mut());
        for weak in held {
            if let Some(inner) = weak.upgrade() {
                inner.borrow_mut().held = false;
            }
        }
    }

    /// Runs `action` now when the host is up (and nothing waits), else queues it behind the others.
    pub(crate) fn when_ready(&self, action: Box<dyn FnOnce()>) {
        if self.is_ready() && self.waiting.borrow().is_empty() {
            action();
        } else {
            self.waiting.borrow_mut().push_back(action);
        }
    }

    fn drain(&self) {
        while self.is_ready() {
            let next = self.waiting.borrow_mut().pop_front();
            let Some(action) = next else { break };
            action();
        }
    }

    fn host_mut<R>(&self, f: impl FnOnce(&mut (dyn SoundHost + 'static)) -> R) -> Option<R> {
        let mut host = self.host.try_borrow_mut().ok()?;
        host.as_deref_mut().map(f)
    }

    fn host_ref<R>(&self, f: impl FnOnce(&(dyn SoundHost + 'static)) -> R) -> Option<R> {
        let host = self.host.try_borrow().ok()?;
        host.as_deref().map(f)
    }
}

/// The state behind one sound handle (`LuaSound` + `CSystemSound`).
struct SoundInner {
    slot: Rc<SoundHostSlot>,
    group: SoundGroup,
    /// `HoldExempt`: a transition's own BGM plays at once.
    hold_exempt: bool,
    /// The resolved file (the C# `full_path`).
    source: PathBuf,
    /// `_sound != null`: the host-side sound exists (its file may still be missing).
    built: bool,
    disposed: bool,
    handle: Option<HostHandle>,
    /// `Path`: the full path once built, empty before and after `Dispose`.
    path: String,
    /// `CSystemSound.bLoop`.
    looping: bool,
    held: bool,
    held_resume: bool,
    held_timestamp: Option<i64>,
    // Calls made before the sound was built (`_pending*` in LuaSound.cs).
    pending_play: bool,
    pending_loop: Option<bool>,
    pending_volume: Option<f64>,
    pending_pan: Option<i32>,
    pending_speed: Option<f64>,
    pending_timestamp: Option<i64>,
}

impl SoundInner {
    fn new(
        slot: Rc<SoundHostSlot>,
        group: SoundGroup,
        hold_exempt: bool,
        source: PathBuf,
    ) -> SoundInner {
        SoundInner {
            slot,
            group,
            hold_exempt,
            source,
            built: false,
            disposed: false,
            handle: None,
            path: String::new(),
            looping: false,
            held: false,
            held_resume: false,
            held_timestamp: None,
            pending_play: false,
            pending_loop: None,
            pending_volume: None,
            pending_pan: None,
            pending_speed: None,
            pending_timestamp: None,
        }
    }
}

impl Drop for SoundInner {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.slot.host_mut(|host| host.release(handle));
        }
    }
}

/// A shared handle to one sound's state. Cloning shares the state, which is how SHARED hands the
/// same sound to every script.
#[derive(Clone)]
pub struct SoundRef(Rc<RefCell<SoundInner>>);

impl SoundRef {
    pub(crate) fn queued(
        slot: &Rc<SoundHostSlot>,
        group: SoundGroup,
        hold_exempt: bool,
        source: PathBuf,
    ) -> SoundRef {
        SoundRef(Rc::new(RefCell::new(SoundInner::new(
            slot.clone(),
            group,
            hold_exempt,
            source,
        ))))
    }

    /// `new LuaSound()`: never loads, every member is a no-op.
    pub fn empty(slot: &Rc<SoundHostSlot>) -> SoundRef {
        SoundRef::queued(slot, SoundGroup::SoundEffect, false, PathBuf::new())
    }

    fn slot(&self) -> Rc<SoundHostSlot> {
        self.0.borrow().slot.clone()
    }

    /// Runs `f` on the host with this sound's handle; a sound that is not loaded does nothing.
    fn host_op(&self, f: impl FnOnce(&mut (dyn SoundHost + 'static), HostHandle)) {
        let handle = self.0.borrow().handle;
        if let Some(handle) = handle {
            self.slot().host_mut(|host| f(host, handle));
        }
    }

    /// Reads from the host, or `default` when this sound has no host handle.
    fn read<R>(
        &self,
        default: R,
        f: impl FnOnce(&(dyn SoundHost + 'static), HostHandle) -> R,
    ) -> R {
        let handle = self.0.borrow().handle;
        match handle {
            Some(handle) => self
                .slot()
                .host_ref(|host| f(host, handle))
                .unwrap_or(default),
            None => default,
        }
    }

    pub fn loaded(&self) -> bool {
        self.0.borrow().built
    }

    pub fn is_disposed(&self) -> bool {
        self.0.borrow().disposed
    }

    /// `Path`.
    pub fn path(&self) -> String {
        self.0.borrow().path.clone()
    }

    // ---- building (the deferred load of `LuaSound.LoadDeferred`) -------------------------------

    /// Loads the file and applies the buffered calls in C#'s order: loop, volume, pan, speed, play,
    /// then timestamp (a seek must follow the play, which rewinds).
    pub(crate) fn build(&self, ctx: &Ctx) {
        let (source, group) = {
            let inner = self.0.borrow();
            if inner.built || inner.disposed {
                return;
            }
            (inner.source.clone(), inner.group)
        };
        let handle = if source.is_file() {
            match self.slot().host_mut(|host| host.load(&source, group)) {
                Some(Ok(handle)) => Some(handle),
                Some(Err(error)) => {
                    ctx.pop_error(format!("Lua Sound failed to load: {error}"));
                    return;
                }
                None => return,
            }
        } else {
            // CSystemSound.tLoading: a missing file is a warning and an object with no buffer.
            ctx.world()
                .log(format!("Lua Sound: '{}' not found.", source.display()));
            None
        };
        let (looping, volume, pan, speed, play, timestamp) = {
            let mut inner = self.0.borrow_mut();
            inner.built = true;
            inner.handle = handle;
            inner.path = source.to_string_lossy().into_owned();
            (
                inner.pending_loop.take(),
                inner.pending_volume.take(),
                inner.pending_pan.take(),
                inner.pending_speed.take(),
                std::mem::take(&mut inner.pending_play),
                inner.pending_timestamp.take(),
            )
        };
        if let Some(looping) = looping {
            self.set_loop_built(looping);
        }
        if let Some(volume) = volume {
            self.set_volume_built(volume);
        }
        if let Some(pan) = pan {
            self.host_op(move |host, handle| host.set_pan(handle, pan));
        }
        if let Some(speed) = speed {
            self.host_op(move |host, handle| host.set_speed(handle, speed));
        }
        if play {
            self.t_play(false);
        }
        if let Some(ms) = timestamp {
            self.set_timestamp_raw(ms);
        }
    }

    // ---- CSystemSound playback --------------------------------------------------------------

    /// `HoldBack`: BGM of a non-exempt script waits while a transition brings a stage in.
    fn hold_back(&self) -> bool {
        let inner = self.0.borrow();
        inner.group == SoundGroup::SongPlayback
            && !inner.hold_exempt
            && inner.slot.holds_new_bgm.get()
    }

    fn hold(&self, resume: bool) {
        let mut inner = self.0.borrow_mut();
        if !inner.held {
            inner.held = true;
            inner.slot.held.borrow_mut().push(Rc::downgrade(&self.0));
        }
        inner.held_resume = resume;
        inner.held_timestamp = None;
    }

    fn drop_hold(&self) {
        {
            let mut inner = self.0.borrow_mut();
            if !inner.held {
                return;
            }
            inner.held = false;
        }
        let me = Rc::as_ptr(&self.0);
        let slot = self.slot();
        slot.held.borrow_mut().retain(|weak| weak.as_ptr() != me);
    }

    /// For a release: clears the hold and returns the resume flag and held position, if still live.
    fn take_held(&self) -> Option<(bool, Option<i64>)> {
        let mut inner = self.0.borrow_mut();
        if !inner.held {
            return None;
        }
        inner.held = false;
        if inner.disposed {
            return None;
        }
        Some((inner.held_resume, inner.held_timestamp))
    }

    /// `CSystemSound.tPlay(resume)`.
    fn t_play(&self, resume: bool) {
        if self.hold_back() {
            self.hold(resume);
            return;
        }
        let looping = self.0.borrow().looping;
        self.host_op(move |host, handle| {
            if resume {
                host.resume(handle, looping)
            } else {
                host.play(handle, looping)
            }
        });
    }

    /// `CSystemSound.tStop(pause)`.
    fn t_stop(&self, pause: bool) {
        self.drop_hold();
        self.host_op(move |host, handle| {
            if pause {
                host.pause(handle)
            } else {
                host.stop(handle)
            }
        });
    }

    /// `CSystemSound.SetTimestamp(ms)`: a held sound remembers the position for its release.
    fn set_timestamp_raw(&self, ms: i64) {
        {
            let mut inner = self.0.borrow_mut();
            if inner.held {
                inner.held_timestamp = Some(ms);
                return;
            }
        }
        self.host_op(move |host, handle| host.seek(handle, ms));
    }

    fn set_loop_built(&self, looping: bool) {
        self.0.borrow_mut().looping = looping;
        self.host_op(move |host, handle| host.set_loop(handle, looping));
    }

    fn set_volume_built(&self, volume: f64) {
        // `(int)vol`: the C# cast truncates toward zero.
        let percent = volume as i32;
        self.host_op(move |host, handle| host.set_volume(handle, percent));
    }

    // ---- the LuaSound surface ---------------------------------------------------------------

    /// `Play` / `Start`.
    pub fn play(&self) {
        if self.loaded() {
            self.t_play(false);
        } else {
            self.0.borrow_mut().pending_play = true;
        }
    }

    /// `Resume`.
    pub fn resume(&self) {
        if self.loaded() {
            self.t_play(true);
        } else {
            self.0.borrow_mut().pending_play = true;
        }
    }

    /// `Pause`.
    pub fn pause(&self) {
        if self.loaded() {
            self.t_stop(true);
        } else {
            self.0.borrow_mut().pending_play = false;
        }
    }

    /// `Stop`.
    pub fn stop(&self) {
        if self.loaded() {
            self.t_stop(false);
        } else {
            self.0.borrow_mut().pending_play = false;
        }
    }

    /// `Reset`: `SetTimestamp(0)`.
    pub fn reset(&self) {
        self.set_timestamp_ms(0.0);
    }

    /// `GetLoop`.
    pub fn get_loop(&self) -> bool {
        let inner = self.0.borrow();
        inner.built && inner.looping
    }

    /// `SetLoop`.
    pub fn set_loop(&self, looping: bool) {
        if self.loaded() {
            self.set_loop_built(looping);
        } else {
            self.0.borrow_mut().pending_loop = Some(looping);
        }
    }

    /// `GetPan`.
    pub fn pan(&self) -> i32 {
        self.read(0, |host, handle| host.pan(handle))
    }

    /// `SetPan`.
    pub fn set_pan(&self, pan: i32) {
        if self.loaded() {
            self.host_op(move |host, handle| host.set_pan(handle, pan));
        } else {
            self.0.borrow_mut().pending_pan = Some(pan);
        }
    }

    /// `GetTimestampMs`: the held position while held, else the host's position.
    pub fn timestamp_ms(&self) -> f64 {
        let (held, held_ms) = {
            let inner = self.0.borrow();
            (inner.held, inner.held_timestamp)
        };
        if held {
            held_ms.unwrap_or(0) as f64
        } else {
            self.read(0.0, |host, handle| host.position(handle))
        }
    }

    /// `SetTimestampMs` / `SetTimestamp`.
    pub fn set_timestamp_ms(&self, ms: f64) {
        let ms = ms as i64;
        if self.loaded() {
            self.set_timestamp_raw(ms);
        } else {
            self.0.borrow_mut().pending_timestamp = Some(ms);
        }
    }

    /// `DurationMs` / `GetDurationMs`.
    pub fn duration_ms(&self) -> f64 {
        self.read(0.0, |host, handle| host.duration(handle))
    }

    /// `GetVolumePercent` (100 when not loaded).
    pub fn volume_percent(&self) -> f64 {
        self.read(100.0, |host, handle| host.volume(handle))
    }

    /// `SetVolumePercent` / `SetVolume`.
    pub fn set_volume_percent(&self, volume: f64) {
        if self.loaded() {
            self.set_volume_built(volume);
        } else {
            self.0.borrow_mut().pending_volume = Some(volume);
        }
    }

    /// `GetSpeed` (1 when not loaded).
    pub fn speed(&self) -> f64 {
        self.read(1.0, |host, handle| host.speed(handle))
    }

    /// `SetSpeed`.
    pub fn set_speed(&self, speed: f64) {
        if self.loaded() {
            self.host_op(move |host, handle| host.set_speed(handle, speed));
        } else {
            self.0.borrow_mut().pending_speed = Some(speed);
        }
    }

    /// `IsPlaying`: a held sound reads as playing.
    pub fn is_playing(&self) -> bool {
        let held = self.0.borrow().held;
        held || self.read(false, |host, handle| host.is_playing(handle))
    }

    /// `IsFinished`: false while held, paused or not loaded.
    pub fn is_finished(&self) -> bool {
        let held = self.0.borrow().held;
        !held && self.read(false, |host, handle| host.is_finished(handle))
    }

    /// `Dispose`: frees the host sound; the handle stays but is inert.
    pub fn dispose(&self) {
        self.drop_hold();
        let handle = {
            let mut inner = self.0.borrow_mut();
            inner.disposed = true;
            inner.built = false;
            inner.path.clear();
            inner.handle.take()
        };
        if let Some(handle) = handle {
            self.slot().host_mut(|host| host.release(handle));
        }
    }
}

/// `LuaSound`: the Lua handle of a sound.
pub struct LuaSound {
    sound: SoundRef,
}

crate::single_thread!(LuaSound);
// mlua's userdata storage requires `Sync` as well (same single-thread contract as `Send`).
unsafe impl Sync for LuaSound {}

impl UserData for LuaSound {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Loaded", |_, this| Ok(this.sound.loaded()));
        fields.add_field_method_get("IsPlaying", |_, this| Ok(this.sound.is_playing()));
        fields.add_field_method_get("DurationMs", |_, this| Ok(this.sound.duration_ms()));
        fields.add_field_method_get("Path", |_, this| Ok(this.sound.path()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Play", |_, this, ()| {
            this.sound.play();
            Ok(())
        });
        methods.add_method("Start", |_, this, ()| {
            this.sound.play();
            Ok(())
        });
        methods.add_method("Resume", |_, this, ()| {
            this.sound.resume();
            Ok(())
        });
        methods.add_method("Pause", |_, this, ()| {
            this.sound.pause();
            Ok(())
        });
        methods.add_method("Stop", |_, this, ()| {
            this.sound.stop();
            Ok(())
        });
        methods.add_method("Reset", |_, this, ()| {
            this.sound.reset();
            Ok(())
        });
        methods.add_method("GetLoop", |_, this, ()| Ok(this.sound.get_loop()));
        methods.add_method("SetLoop", |_, this, looping: bool| {
            this.sound.set_loop(looping);
            Ok(())
        });
        methods.add_method("GetPan", |_, this, ()| Ok(this.sound.pan()));
        methods.add_method("SetPan", |_, this, pan: f64| {
            this.sound.set_pan(pan as i32);
            Ok(())
        });
        methods.add_method("GetTimestampMs", |_, this, ()| {
            Ok(this.sound.timestamp_ms())
        });
        methods.add_method("SetTimestampMs", |_, this, ms: f64| {
            this.sound.set_timestamp_ms(ms);
            Ok(())
        });
        methods.add_method("SetTimestamp", |_, this, ms: f64| {
            this.sound.set_timestamp_ms(ms);
            Ok(())
        });
        methods.add_method("GetDurationMs", |_, this, ()| Ok(this.sound.duration_ms()));
        methods.add_method("GetVolumePercent", |_, this, ()| {
            Ok(this.sound.volume_percent())
        });
        methods.add_method("SetVolumePercent", |_, this, volume: f64| {
            this.sound.set_volume_percent(volume);
            Ok(())
        });
        methods.add_method("SetVolume", |_, this, volume: f64| {
            this.sound.set_volume_percent(volume);
            Ok(())
        });
        methods.add_method("GetSpeed", |_, this, ()| Ok(this.sound.speed()));
        methods.add_method("SetSpeed", |_, this, speed: f64| {
            this.sound.set_speed(speed);
            Ok(())
        });
        methods.add_method("IsFinished", |_, this, ()| Ok(this.sound.is_finished()));
        methods.add_method("Dispose", |_, this, ()| {
            this.sound.dispose();
            Ok(())
        });
    }
}

/// The sounds one script VM created (`LuaSoundFunc.Sounds`), kept as Lua app data. The list holds
/// them strongly, like the C# set: a sound plays on after its Lua handle is dropped, until it is
/// disposed or the VM is torn down.
#[derive(Default)]
pub struct OwnedSounds(RefCell<Vec<SoundRef>>);

crate::single_thread!(OwnedSounds);

fn register_owned(lua: &Lua, sound: &SoundRef) {
    if let Some(owned) = lua.app_data_ref::<OwnedSounds>() {
        let mut list = owned.0.borrow_mut();
        if list.len() % 64 == 0 {
            list.retain(|owned| !owned.is_disposed());
        }
        list.push(sound.clone());
    }
}

/// `CLuaScript.Dispose` (`freeDisposableList(SoundList)`): frees every sound this script VM created,
/// shared ones included, as the C# does. Call it when the VM is torn down.
pub fn dispose_script_sounds(lua: &Lua) {
    let Some(owned) = lua.app_data_ref::<OwnedSounds>() else {
        return;
    };
    let list = std::mem::take(&mut *owned.0.borrow_mut());
    drop(owned);
    for sound in list {
        sound.dispose();
    }
}

/// `path` under the module folder, or any absolute path. The C# `CreateSoundFromAbsolutePath`
/// (`LuaSound.cs:151-152`) takes the path as given: the song select's preview is the song's ogg,
/// which sits in the content root's `Songs`, outside the skin and `Global`. Only the relative form
/// stays rooted at the script's folder (`DirPath`, `LuaSound.cs:148-149`).
fn resolve_sound_path(ctx: &Ctx, path: &str, absolute: bool) -> Option<PathBuf> {
    if !absolute {
        return ctx.resolve_asset(path);
    }
    crate::api::resolve_absolute_path(path)
}

/// `LuaSoundFunc.CreateSound` / `CreateSoundFromAbsolutePath`: a sound that loads once the host is up.
/// A refused path gives an empty sound (every member a no-op), with a debug log line.
pub fn new_sound(lua: &Lua, ctx: &Ctx, path: &str, group: SoundGroup, absolute: bool) -> SoundRef {
    let slot = ctx.world().state::<SoundHostSlot>();
    let Some(source) = resolve_sound_path(ctx, path, absolute) else {
        let why = if absolute {
            "is outside the skin"
        } else {
            "leaves the skin folder"
        };
        ctx.world()
            .log(format!("Lua Sound: '{path}' {why}, returning empty sound."));
        return SoundRef::empty(&slot);
    };
    let hold_exempt = ctx.info().kind == ScriptKind::Transition;
    let sound = SoundRef::queued(&slot, group, hold_exempt, source);
    register_owned(lua, &sound);
    let (job, job_ctx) = (sound.clone(), ctx.clone());
    slot.when_ready(Box::new(move || job.build(&job_ctx)));
    sound
}

/// The Lua value of a sound handle.
pub fn sound_value(lua: &Lua, sound: SoundRef) -> mlua::Result<Value> {
    Ok(Value::UserData(lua.create_userdata(LuaSound { sound })?))
}

/// Installs the `SOUND` global.
pub fn install(lua: &Lua, ctx: &Ctx) -> mlua::Result<()> {
    lua.set_app_data(OwnedSounds::default());
    let table = lua.create_table()?;
    let makers: [(&str, SoundGroup, bool); 8] = [
        ("CreateSFX", SoundGroup::SoundEffect, false),
        ("CreateVoice", SoundGroup::Voice, false),
        ("CreateBGM", SoundGroup::SongPlayback, false),
        ("CreatePreview", SoundGroup::SongPreview, false),
        ("CreateSFXFromAbsolutePath", SoundGroup::SoundEffect, true),
        ("CreateVoiceFromAbsolutePath", SoundGroup::Voice, true),
        ("CreateBGMFromAbsolutePath", SoundGroup::SongPlayback, true),
        (
            "CreatePreviewFromAbsolutePath",
            SoundGroup::SongPreview,
            true,
        ),
    ];
    for (name, group, absolute) in makers {
        let c = ctx.clone();
        table.set(
            name,
            lua.create_function(move |lua, (_this, path): (Value, Option<String>)| {
                let sound = new_sound(lua, &c, path.as_deref().unwrap_or(""), group, absolute);
                sound_value(lua, sound)
            })?,
        )?;
    }
    lua.globals().set("SOUND", table)
}
