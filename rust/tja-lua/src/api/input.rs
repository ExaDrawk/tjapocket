//! INPUT (`LuaInputFunc`) and the host-facing input frame (`LuaInput.cs`, `LuaTextInput.cs`).
//!
//! Android mapping (04-pocket-integration 4.6, 03-skin-usage 3.7):
//! - touch is a virtual mouse: `GetMouseXY` is the touch point in game-surface coordinates (the
//!   host removes the letterbox), `MousePressed/Pressing/Released("Left")` are the tap/hold/lift,
//! - the drums drive `LRed`/`RRed`/`LBlue`/`RBlue`; `Decide` is the drum face or the screen's
//!   decide gesture, `Cancel` is the host's cancel (an on-screen button) or the Android Back
//!   ([`InputFrame::back`]),
//! - the six navigation keys `NavInput.lua` reads directly (`Return`, `Escape`, `LeftArrow`,
//!   `RightArrow`, `UpArrow`, `DownArrow`) are synthesized from those, and the device's hardware
//!   keyboard keys are passed by their `SlimDXKeys.Key` names (`"LeftControl"`, `"F2"`) so a skin's
//!   shortcuts work; the shortcut *display* stays hidden because there are no key bindings,
//! - 2P..5P pads are always false (04-pocket-integration 4.6: those UIs do not exist on the phone).
//!
//! The host feeds one [`InputFrame`] per rendered frame through
//! [`InputState::begin_frame`] (`world.state::<InputState>()`); edges (`pressed`/`released`) are
//! settled there and live for exactly one frame, like C#'s `bPressed` (`CPad.bPressed`).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Mutex;

use mlua::{Function, Lua, MultiValue, Result, UserData, UserDataMethods, Value};

use crate::ctx::Ctx;
use crate::world::World;

// ---- pads (EKeyConfigPad, src/Common/CConstants.cs:95-187) ----------------------------------

/// Number of `EKeyConfigPad` entries below `Max` (0..=65, `CConstants.cs:95-187`).
const PAD_COUNT: u8 = 66;
/// First 2P drum pad (`LRed2P`); every pad from here to `Clap5P` belongs to players 2..5.
const FIRST_2P: u8 = 16;
/// Last 2P..5P pad (`Clap5P`).
const LAST_2P: u8 = 36;
/// Player 1's clap pad (`EPad.Clap = 32`); `Clap2P = 33` is the first multiplayer one.
const CLAP: u8 = 32;

/// A pad input by the name `INPUT:Pressed` takes, i.e. an `EKeyConfigPad` value
/// (`src/Common/CConstants.cs:95-187`). `HH`/`R`, `SD`/`G`, `FT`/`Cancel`, `CY`/`Decide`...
/// share one id, exactly as in the C# enum.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct Pad(u8);

impl Pad {
    /// Drum face, left (`EPad.LRed = 12`).
    pub const LRED: Pad = Pad(12);
    /// Drum face, right (`EPad.RRed = 13`).
    pub const RRED: Pad = Pad(13);
    /// Drum rim, left (`EPad.LBlue = 14`).
    pub const LBLUE: Pad = Pad(14);
    /// Drum rim, right (`EPad.RBlue = 15`).
    pub const RBLUE: Pad = Pad(15);
    /// `EPad.Decide = 6` (also named `CY`).
    pub const DECIDE: Pad = Pad(6);
    /// `EPad.Cancel = 5` (also named `FT`).
    pub const CANCEL: Pad = Pad(5);
    pub const LEFT_CHANGE: Pad = Pad(37);
    pub const RIGHT_CHANGE: Pad = Pad(38);

    /// `Enum.TryParse<EKeyConfigPad>(name, true)`: case-insensitive name, or the numeric value.
    pub fn from_name(name: &str) -> Option<Pad> {
        let name = name.trim();
        if let Ok(id) = name.parse::<u8>() {
            return (id < PAD_COUNT).then_some(Pad(id));
        }
        PAD_NAMES
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|&(_, id)| Pad(id))
    }

    pub const fn id(self) -> u8 {
        self.0
    }

    /// True for `LRed2P`..`RBlue5P`/`Clap2P`..`Clap5P`: no UI exists for those players on Android.
    // UNSUPPORTED: 2P..5P pads answer false even when the host reports them
    pub const fn is_multiplayer(self) -> bool {
        (self.0 >= FIRST_2P && self.0 <= 31) || (self.0 >= 33 && self.0 <= LAST_2P)
    }

    /// Has an Android binding: player 1's drum pads, the clap pad and the rim change keys. The key
    /// config is not read on Android, so `Releasing` is derived from these pads only (CPad.cs:110
    /// answers false when a pad has no binding).
    pub const fn is_bound(self) -> bool {
        self.0 <= 15 || self.0 == CLAP || self.0 == 37 || self.0 == 38
    }

    const fn bit(self) -> u128 {
        1u128 << self.0
    }
}

/// Every `EKeyConfigPad` name, aliases included (`CConstants.cs:95-187`), with its value.
const PAD_NAMES: &[(&str, u8)] = &[
    ("HH", 0),
    ("R", 0),
    ("SD", 1),
    ("G", 1),
    ("BD", 2),
    ("B", 2),
    ("HT", 3),
    ("Pick", 3),
    ("LT", 4),
    ("Wail", 4),
    ("FT", 5),
    ("Cancel", 5),
    ("CY", 6),
    ("Decide", 6),
    ("HHO", 7),
    ("RD", 8),
    ("LC", 9),
    ("LP", 10),
    ("LBD", 11),
    ("LRed", 12),
    ("RRed", 13),
    ("LBlue", 14),
    ("RBlue", 15),
    ("LRed2P", 16),
    ("RRed2P", 17),
    ("LBlue2P", 18),
    ("RBlue2P", 19),
    ("LRed3P", 20),
    ("RRed3P", 21),
    ("LBlue3P", 22),
    ("RBlue3P", 23),
    ("LRed4P", 24),
    ("RRed4P", 25),
    ("LBlue4P", 26),
    ("RBlue4P", 27),
    ("LRed5P", 28),
    ("RRed5P", 29),
    ("LBlue5P", 30),
    ("RBlue5P", 31),
    ("Clap", 32),
    ("Clap2P", 33),
    ("Clap3P", 34),
    ("Clap4P", 35),
    ("Clap5P", 36),
    ("LeftChange", 37),
    ("RightChange", 38),
    ("Capture", 39),
    ("SongVolumeIncrease", 40),
    ("SongVolumeDecrease", 41),
    ("DisplayHits", 42),
    ("DisplayDebug", 43),
    ("QuickConfig", 44),
    ("SortSongs", 45),
    ("ToggleAutoP1", 46),
    ("ToggleAutoP2", 47),
    ("ToggleTrainingMode", 48),
    ("CycleVideoDisplayMode", 49),
    ("TrainingIncreaseScrollSpeed", 50),
    ("TrainingDecreaseScrollSpeed", 51),
    ("TrainingIncreaseSongSpeed", 52),
    ("TrainingDecreaseSongSpeed", 53),
    ("TrainingToggleAuto", 54),
    ("TrainingBranchNormal", 55),
    ("TrainingBranchExpert", 56),
    ("TrainingBranchMaster", 57),
    ("TrainingPause", 58),
    ("TrainingBookmark", 59),
    ("TrainingMoveForwardMeasure", 60),
    ("TrainingMoveBackMeasure", 61),
    ("TrainingSkipForwardMeasure", 62),
    ("TrainingSkipBackMeasure", 63),
    ("TrainingJumpToFirstMeasure", 64),
    ("TrainingJumpToLastMeasure", 65),
];

/// A set of pads over the `EKeyConfigPad` ids.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PadSet(u128);

impl PadSet {
    pub const EMPTY: PadSet = PadSet(0);

    pub fn insert(&mut self, pad: Pad) {
        self.0 |= pad.bit();
    }
    pub fn remove(&mut self, pad: Pad) {
        self.0 &= !pad.bit();
    }
    pub const fn contains(self, pad: Pad) -> bool {
        self.0 & pad.bit() != 0
    }
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
    fn union(self, other: PadSet) -> PadSet {
        PadSet(self.0 | other.0)
    }
    fn difference(self, other: PadSet) -> PadSet {
        PadSet(self.0 & !other.0)
    }
}

impl From<Pad> for PadSet {
    fn from(pad: Pad) -> PadSet {
        let mut set = PadSet::EMPTY;
        set.insert(pad);
        set
    }
}

impl FromIterator<Pad> for PadSet {
    fn from_iter<I: IntoIterator<Item = Pad>>(iter: I) -> PadSet {
        let mut set = PadSet::EMPTY;
        for pad in iter {
            set.insert(pad);
        }
        set
    }
}

// ---- the host's frame ------------------------------------------------------------------------

/// Keyboard text input for `INPUT:CreateTextInput` (`LuaTextInput`), for this frame.
///
/// The host forwards what its native text field / IME produced; the widget applies it in
/// `Update()` and returns `enter`, like `CTextInput.Update` (CTextInput.cs:41-65).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TextInputFrame {
    /// Characters typed (or IME-committed) since the previous frame; appended at the caret.
    pub typed: String,
    /// Backspace presses: that many characters are removed before the caret (its end).
    pub backspace: u32,
    /// Enter (confirm) was pressed.
    pub enter: bool,
}

/// One frame of input from the host (04-pocket-integration 4.6).
///
/// `pointer` is the touch/cursor position in **game-surface** coordinates: the host has already
/// removed the letterbox, and `None` means "no pointer", which makes the mouse API answer like C#
/// does without a mouse (-1, -1 / (0, 0)).
#[derive(Clone, Debug, Default)]
pub struct InputFrame {
    /// Pads held down now.
    pub held: PadSet,
    /// Pads that went down since the previous frame but are already up again (a tap shorter than
    /// a frame). Down edges between frames are derived by `begin_frame`; this adds the extra ones.
    pub pressed: PadSet,
    /// Pads that went up since the previous frame but already went down again.
    pub released: PadSet,
    /// Touch/cursor position in game-surface coordinates.
    pub pointer: Option<(f32, f32)>,
    /// The pointer is down (a finger is touching).
    pub pointer_down: bool,
    /// A tap that went down **and** up since the previous frame.
    pub pointer_pressed: bool,
    /// A lift that came back down since the previous frame.
    pub pointer_released: bool,
    /// Wheel/swipe movement for this frame, in rows: `y` is positive when scrolling up/away.
    pub scroll: (f32, f32),
    /// Text typed into the native field since the previous frame.
    pub text: TextInputFrame,
    /// The Android Back gesture/button went off this frame. It is folded into `Cancel` (and so
    /// into `KeyboardPressed("Escape")`) exactly once: several sources in one frame make one edge.
    pub back: bool,
    /// Named keyboard keys held now, by `SlimDXKeys.Key` name (`"LeftControl"`, `"F2"`): the names
    /// `INPUT:KeyboardPressed` parses (`LuaInput.cs:83-130`). The host also feeds keys through
    /// [`keyboard_key`], which every screen shares.
    pub keys: Vec<String>,
}

/// Named keyboard keys shared by every Lua screen of the process: the host sets them from the
/// device's hardware keyboard (`keyboard_key`) and each [`InputState::begin_frame`] folds them in.
struct SharedKeyboard {
    held: BTreeSet<String>,
    /// Down edges not yet seen by a frame (a tap shorter than a frame still counts).
    pressed: BTreeSet<String>,
}

static SHARED_KEYBOARD: Mutex<SharedKeyboard> = Mutex::new(SharedKeyboard {
    held: BTreeSet::new(),
    pressed: BTreeSet::new(),
});

/// A hardware key went down or up, by `SlimDXKeys.Key` name (case-insensitive). This is the one
/// entry point the Android host calls for every Lua screen.
pub fn keyboard_key(name: &str, down: bool) {
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return;
    }
    let mut keyboard = SHARED_KEYBOARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if down {
        if keyboard.held.insert(name.clone()) {
            keyboard.pressed.insert(name);
        }
    } else {
        keyboard.held.remove(&name);
    }
}

/// The shared keys held now and the pending down edges (edges are taken once).
fn take_shared_keyboard() -> (BTreeSet<String>, BTreeSet<String>) {
    let mut keyboard = SHARED_KEYBOARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    (keyboard.held.clone(), std::mem::take(&mut keyboard.pressed))
}

/// Clears the shared keys (a new screen starts with nothing held).
pub fn reset_keyboard() {
    let mut keyboard = SHARED_KEYBOARD
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    keyboard.held.clear();
    keyboard.pressed.clear();
}

// The `tja_input::InputKind` → pad mapping the host applies (04-pocket-integration 4.6):
// `DonLeft` → `LRed`, `DonRight` → `RRed`, `KaLeft` → `LBlue`, `KaRight` → `RBlue`,
// `Decide` → `Decide`, `Back` → `Cancel`. `Pause`/`Option` also go to `Cancel` when the screen
// uses them for that; the pads are plain data, so the host decides.

// ---- frame state -----------------------------------------------------------------------------

/// The input state shared by every script of one `World` (`world.state::<InputState>()`).
///
/// The host calls [`begin_frame`](InputState::begin_frame) once per rendered frame, before the
/// scripts' `update`. `blocked` is `CStageTransition.BlocksInput`: while a transition reveals a
/// stage, pads, keys and the mouse all answer false (CPad.cs:84).
#[derive(Default)]
pub struct InputState {
    frame: Cell<u64>,
    pad_held: Cell<PadSet>,
    pad_pressed: Cell<PadSet>,
    pad_released: Cell<PadSet>,
    pointer: Cell<Option<(f32, f32)>>,
    /// The last position the pointer reported (kept across frames without a pointer so the next
    /// touch still reports the movement onto it, which is how a virtual cursor hovers on touch).
    pointer_last: Cell<(f32, f32)>,
    pointer_known: Cell<bool>,
    pointer_down: Cell<bool>,
    pointer_pressed: Cell<bool>,
    pointer_released: Cell<bool>,
    pointer_delta: Cell<(f32, f32)>,
    scroll: Cell<(f32, f32)>,
    scroll_up: Cell<bool>,
    scroll_down: Cell<bool>,
    arrow_up_pressed: Cell<bool>,
    arrow_down_pressed: Cell<bool>,
    text: RefCell<TextInputFrame>,
    /// Android Back this frame (folded into `Cancel`).
    back: Cell<bool>,
    /// Named keyboard keys (lowercased `SlimDXKeys.Key` names) and their one-frame edges.
    keys_held: RefCell<BTreeSet<String>>,
    keys_pressed: RefCell<BTreeSet<String>>,
    keys_released: RefCell<BTreeSet<String>>,
    /// `CStageTransition.BlocksInput`.
    pub blocked: Cell<bool>,
}

impl InputState {
    /// Settles one frame: derives the pressed/released edges from the held set (plus the host's
    /// sub-frame taps), stores the pointer, the scroll and the text input.
    pub fn begin_frame(&self, frame: InputFrame) {
        self.frame.set(self.frame.get() + 1);

        let previous = self.pad_held.get();
        let down = frame.held.difference(previous);
        let up = previous.difference(frame.held);
        self.pad_held.set(frame.held);
        self.pad_pressed.set(down.union(frame.pressed));
        self.pad_released.set(up.union(frame.released));

        let was_down = self.pointer_down.get();
        self.pointer_down.set(frame.pointer_down);
        self.pointer_pressed
            .set((frame.pointer_down && !was_down) || frame.pointer_pressed);
        self.pointer_released
            .set((!frame.pointer_down && was_down) || frame.pointer_released);

        // GetMouseDelta is "movement since the previous frame"; a pointer that appears counts as
        // movement from where the last one was (0,0 before the first touch), so a touch that starts
        // on a hover-driven skin (dan_select/Script.lua:493-498) updates the hover on the tap frame.
        let delta = match frame.pointer {
            Some((x, y)) => {
                let (px, py) = if self.pointer_known.get() {
                    self.pointer_last.get()
                } else {
                    (0.0, 0.0)
                };
                self.pointer_last.set((x, y));
                self.pointer_known.set(true);
                (x - px, y - py)
            }
            None => (0.0, 0.0),
        };
        self.pointer_delta.set(delta);
        self.pointer.set(frame.pointer);

        let scroll_up = frame.scroll.1 > 0.0;
        let scroll_down = frame.scroll.1 < 0.0;
        self.arrow_up_pressed
            .set(scroll_up && !self.scroll_up.get());
        self.arrow_down_pressed
            .set(scroll_down && !self.scroll_down.get());
        self.scroll_up.set(scroll_up);
        self.scroll_down.set(scroll_down);
        self.scroll.set(frame.scroll);

        *self.text.borrow_mut() = frame.text;
        self.back.set(frame.back);

        // Named keyboard keys: the frame's own list plus the shared hardware keys. Edges are
        // derived from the held set, and a down edge that came and went between frames is kept.
        let (shared_held, shared_pressed) = take_shared_keyboard();
        let mut next: BTreeSet<String> = frame
            .keys
            .iter()
            .map(|key| key.trim().to_ascii_lowercase())
            .collect();
        next.extend(shared_held);
        next.extend(shared_pressed.iter().cloned());
        let previous = self.keys_held.borrow().clone();
        self.keys_pressed.borrow_mut().clear();
        self.keys_pressed
            .borrow_mut()
            .extend(next.difference(&previous).cloned());
        self.keys_pressed.borrow_mut().extend(shared_pressed);
        self.keys_released.borrow_mut().clear();
        self.keys_released
            .borrow_mut()
            .extend(previous.difference(&next).cloned());
        *self.keys_held.borrow_mut() = next;
    }

    pub fn frame_id(&self) -> u64 {
        self.frame.get()
    }

    /// `CStageTransition.BlocksInput`.
    pub fn set_blocked(&self, blocked: bool) {
        self.blocked.set(blocked);
    }

    // ---- pads (`CPad.bPressed`/IsPressing/IsReleased/IsReleasing) ---------------------------

    /// The pads an Android input answers to: `Decide` is the drum face too
    /// (04-pocket-integration 4.6, "Decide = 面(Don) + 決定"). `Cancel` is not derived from the rim:
    /// the default key config has no `Cancel` binding at all (`CConfigIni.cs:3138`), and
    /// `NavInput` uses `LBlue`/`RBlue` for left/right, so a rim press must not also back out.
    /// Several sources in one frame make one edge, as several bindings do in C# (`HasInput`).
    fn sources(pad: Pad) -> &'static [Pad] {
        match pad {
            Pad::DECIDE => &[Pad::DECIDE, Pad::LRED, Pad::RRED],
            _ => &[],
        }
    }

    fn any_pressed(&self, pad: Pad) -> bool {
        if pad == Pad::CANCEL && self.back.get() {
            return true;
        }
        let edges = Self::sources(pad);
        if edges.is_empty() {
            return self.pad_pressed.get().contains(pad);
        }
        edges.iter().any(|p| self.pad_pressed.get().contains(*p))
    }

    fn any_held(&self, pad: Pad) -> bool {
        if pad == Pad::CANCEL && self.back.get() {
            return true;
        }
        let edges = Self::sources(pad);
        if edges.is_empty() {
            return self.pad_held.get().contains(pad) || self.pad_pressed.get().contains(pad);
        }
        edges
            .iter()
            .any(|p| self.pad_held.get().contains(*p) || self.pad_pressed.get().contains(*p))
    }

    fn any_released(&self, pad: Pad) -> bool {
        let edges = Self::sources(pad);
        if edges.is_empty() {
            return self.pad_released.get().contains(pad);
        }
        edges.iter().any(|p| self.pad_released.get().contains(*p))
    }

    /// `CPad.bPressed`: the pad went down on this frame. False while blocked, and for 2P..5P.
    pub fn pressed(&self, pad: Pad) -> bool {
        !self.blocked.get() && !pad.is_multiplayer() && self.any_pressed(pad)
    }

    /// `CPad.IsPressing`: the pad is held (the frame it goes down counts too).
    pub fn pressing(&self, pad: Pad) -> bool {
        !self.blocked.get() && !pad.is_multiplayer() && self.any_held(pad)
    }

    /// `CPad.IsReleased`: the pad went up on this frame.
    pub fn released(&self, pad: Pad) -> bool {
        !self.blocked.get() && !pad.is_multiplayer() && self.any_released(pad)
    }

    /// `CPad.IsReleasing`: the pad is not held. False for a pad without an Android binding, and
    /// deliberately not blocked (CPad.cs:110 does not consult `BlocksInput`).
    pub fn releasing(&self, pad: Pad) -> bool {
        !pad.is_multiplayer() && pad.is_bound() && !self.any_held(pad)
    }

    // ---- pointer (`LuaInput.cs:150-234`) -----------------------------------------------------

    /// The touch/cursor position in game-surface coordinates; `None` without a pointer.
    pub fn pointer(&self) -> Option<(f32, f32)> {
        self.pointer.get()
    }
    pub fn pointer_down(&self) -> bool {
        self.pointer_down.get()
    }
    pub fn pointer_pressed(&self) -> bool {
        self.pointer_pressed.get()
    }
    pub fn pointer_released(&self) -> bool {
        self.pointer_released.get()
    }
    /// Movement since the previous frame; the per-script "since the last call" reset is applied by
    /// the API closures (C# keeps `_pmx/_pmy` per script).
    pub fn pointer_delta(&self) -> (f32, f32) {
        self.pointer_delta.get()
    }
    /// `SetMouseLocked`'s baseline reset: no delta remains for this frame.
    pub fn reset_pointer_delta(&self) {
        self.pointer_delta.set((0.0, 0.0));
    }

    /// `CInputMouse.TakeScroll`: reading takes the accumulator (C# resets it on every read).
    pub fn take_scroll(&self) -> (f32, f32) {
        self.scroll.take()
    }

    // ---- text input --------------------------------------------------------------------------

    /// Takes this frame's typing (the first widget to call `Update` consumes it, as C# expects a
    /// single `CTextInput` at a time).
    pub fn take_text(&self) -> TextInputFrame {
        std::mem::take(&mut *self.text.borrow_mut())
    }

    // ---- keyboard navigation (`NavInput.lua:8-21` reads these six keys directly) -------------

    fn key_pressed(&self, key: &str) -> bool {
        if self
            .keys_pressed
            .borrow()
            .contains(&key.trim().to_ascii_lowercase())
        {
            return !self.blocked.get();
        }
        match nav_pad(key) {
            NavKey::Pad(pad) => self.pressed(pad),
            NavKey::ScrollUp => self.arrow_up_pressed.get(),
            NavKey::ScrollDown => self.arrow_down_pressed.get(),
            NavKey::None => false,
        }
    }
    fn key_pressing(&self, key: &str) -> bool {
        if self.blocked.get() {
            return false;
        }
        if self
            .keys_held
            .borrow()
            .contains(&key.trim().to_ascii_lowercase())
        {
            return true;
        }
        match nav_pad(key) {
            NavKey::Pad(pad) => self.pressing(pad),
            NavKey::ScrollUp => self.scroll_up.get(),
            NavKey::ScrollDown => self.scroll_down.get(),
            NavKey::None => false,
        }
    }
    fn key_released(&self, key: &str) -> bool {
        if self.blocked.get() {
            return false;
        }
        if self
            .keys_released
            .borrow()
            .contains(&key.trim().to_ascii_lowercase())
        {
            return true;
        }
        match nav_pad(key) {
            NavKey::Pad(pad) => self.released(pad),
            NavKey::ScrollUp => !self.scroll_up.get() && !self.arrow_up_pressed.get(),
            NavKey::ScrollDown => !self.scroll_down.get() && !self.arrow_down_pressed.get(),
            NavKey::None => false,
        }
    }
    /// `IInputDevice.KeyReleasing` = `!KeyPressing` (FDK/src/02.Input/IInputDevice.cs:53).
    fn key_releasing(&self, key: &str) -> bool {
        let name = key.trim().to_ascii_lowercase();
        match nav_pad(key) {
            NavKey::Pad(pad) => !self.any_held(pad),
            NavKey::ScrollUp => !self.scroll_up.get(),
            NavKey::ScrollDown => !self.scroll_down.get(),
            NavKey::None => !name.is_empty() && !self.keys_held.borrow().contains(&name),
        }
    }
}

enum NavKey {
    Pad(Pad),
    ScrollUp,
    ScrollDown,
    None,
}

/// The `EKeyConfigPad` or swipe a SlimDX key name answers to (04-pocket-integration 4.6 table).
/// `Return`/`Escape` are `NavInput`'s keyboard decide/cancel; Android Back arrives as `Escape`.
fn nav_pad(key: &str) -> NavKey {
    match key.trim() {
        k if k.eq_ignore_ascii_case("Return") => NavKey::Pad(Pad::DECIDE),
        k if k.eq_ignore_ascii_case("Escape") => NavKey::Pad(Pad::CANCEL),
        k if k.eq_ignore_ascii_case("LeftArrow") => NavKey::Pad(Pad::LEFT_CHANGE),
        k if k.eq_ignore_ascii_case("RightArrow") => NavKey::Pad(Pad::RIGHT_CHANGE),
        k if k.eq_ignore_ascii_case("UpArrow") => NavKey::ScrollUp,
        k if k.eq_ignore_ascii_case("DownArrow") => NavKey::ScrollDown,
        _ => NavKey::None,
    }
}

// ---- LuaTextInput (`LuaTextInput.cs`, CTextInput.cs) -----------------------------------------

/// `INPUT:CreateTextInput` (`LuaTextInput.cs:11-40`), driven by the host's native text field.
///
/// `Text` holds the value, `Update` applies [`TextInputFrame`] and answers `true` on Enter, and
/// `DisplayText` has the blinking caret inserted (CTextInput.cs:119-128). The caret stays at the
/// end: moving it, selections and IME pre-editing are not modelled (see `unsupported_members`).
// UNSUPPORTED: caret movement, selection, IME pre-edit; only append and backspace at the end
pub struct LuaTextInput {
    state: Rc<InputState>,
    world: Rc<World>,
    text: String,
    /// `CTextInput.MaxLength`: bytes of UTF-8, at least 1.
    max_length: usize,
}

crate::single_thread!(LuaTextInput);
// mlua's `create_userdata` also requires `Sync` for the send feature; this is the same
// single-frame-thread argument as `single_thread!` (the type holds an `Rc`).
unsafe impl Sync for LuaTextInput {}

impl LuaTextInput {
    fn update(&mut self) -> bool {
        let edit = self.state.take_text();
        if !edit.typed.is_empty() {
            for c in edit.typed.chars() {
                if self.text.len() + c.len_utf8() > self.max_length {
                    break;
                }
                self.text.push(c);
            }
        }
        for _ in 0..edit.backspace {
            let Some((index, _)) = self.text.char_indices().next_back() else {
                break;
            };
            self.text.truncate(index);
        }
        edit.enter
    }

    fn display_text(&self) -> String {
        // CTextInput.cs:124: the caret is hidden for the first 300 ms of every second
        if self.world.time_ms().rem_euclid(1000) < 300 {
            return self.text.clone();
        }
        let mut shown = self.text.clone();
        shown.push('|');
        shown
    }
}

impl UserData for LuaTextInput {
    fn add_fields<F: mlua::UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Text", |_, this| Ok(this.text.clone()));
        fields.add_field_method_set("Text", |_, this, value: Option<Value>| {
            this.text = value.as_ref().and_then(arg_value_text).unwrap_or_default();
            Ok(())
        });
        fields.add_field_method_get("DisplayText", |_, this| Ok(this.display_text()));
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method_mut("Update", |_, this, ()| Ok(this.update()));
        methods.add_method("Dispose", |_, _, ()| Ok(()));
    }
}

// ---- RepeatWhilePressing (`LuaCounter`, LuaCounter.cs:80-206) --------------------------------

/// One `RepeatWhilePressing` timer: `LuaCounter(0, 1, interval)` with `SetLoop(true)` advances by
/// `deltaTime / interval` per frame and calls its callback once per completed interval.
struct Repeat {
    predicate: Option<Function>,
    elapsed: f64,
    /// An interval of 0 ends at once (`LuaCounter.cs:139`), so it fires only on the first frame.
    fired: bool,
}

fn repeat_tick(
    repeats: &RefCell<HashMap<String, Repeat>>,
    key: String,
    pressing: bool,
    interval: f64,
    predicate: Option<Function>,
    delta: f64,
) -> Result<()> {
    if !pressing {
        repeats.borrow_mut().remove(&key);
        return Ok(());
    }
    let calls = {
        let mut map = repeats.borrow_mut();
        let entry = map.entry(key.clone()).or_insert_with(|| Repeat {
            predicate,
            elapsed: 0.0,
            fired: false,
        });
        if interval <= 0.0 {
            // LuaCounter.cs:139: interval 0 ends at once, so the callback runs one time and stops
            if entry.fired {
                0
            } else {
                entry.fired = true;
                usize::from(entry.predicate.is_some())
            }
        } else {
            entry.elapsed += delta;
            let mut calls = 0;
            while entry.elapsed >= interval {
                entry.elapsed -= interval;
                calls += 1;
            }
            calls
        }
    };
    let Some(predicate) = repeats.borrow().get(&key).and_then(|r| r.predicate.clone()) else {
        return Ok(());
    };
    for _ in 0..calls {
        predicate.call::<()>(())?;
    }
    Ok(())
}

// ---- argument helpers ------------------------------------------------------------------------

/// Offset of the first real argument: a `INPUT:Method(...)` call passes the table, `INPUT.Method`
/// does not (NLua supports both for a C# object, as do skins such as Dialogue.lua:307).
fn first_arg(args: &MultiValue) -> usize {
    usize::from(matches!(args.front(), Some(Value::Table(_))))
}

fn arg(args: &MultiValue, index: usize) -> Option<&Value> {
    args.get(first_arg(args) + index)
}

/// A string argument as C# sees it; numbers are accepted where C# parses a numeric string.
fn arg_value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.to_string_lossy()),
        Value::Integer(i) => Some(i.to_string()),
        Value::Number(n) if n.fract() == 0.0 => Some(format!("{}", *n as i64)),
        _ => None,
    }
}

fn arg_text(args: &MultiValue, index: usize) -> Option<String> {
    arg(args, index).and_then(arg_value_text)
}

fn arg_number(args: &MultiValue, index: usize) -> Option<f64> {
    match arg(args, index)? {
        Value::Number(n) => Some(*n),
        Value::Integer(i) => Some(*i as f64),
        Value::String(s) => s.to_string_lossy().trim().parse().ok(),
        _ => None,
    }
}

fn arg_function(args: &MultiValue, index: usize) -> Option<Function> {
    match arg(args, index)? {
        Value::Function(f) => Some(f.clone()),
        _ => None,
    }
}

/// `LuaInputFunc.MouseButtonIndex` (LuaInput.cs:209-218).
fn mouse_button(name: &str) -> i64 {
    match name.trim().to_ascii_lowercase().as_str() {
        "left" => 0,
        "right" => 1,
        "middle" => 2,
        "button4" => 3,
        "button5" => 4,
        other => other.parse().unwrap_or(-1),
    }
}

/// `INPUT` table (`CLuaScript.cs:435`), one per script VM.
pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let table = lua.create_table()?;
    let state = ctx.world().state::<InputState>();

    // ---- pads -------------------------------------------------------------------------------
    macro_rules! pad_query {
        ($name:literal, $state_method:ident) => {{
            let s = crate::Local::new(state.clone());
            table.set(
                $name,
                lua.create_function(move |_, args: MultiValue| {
                    Ok(arg_text(&args, 0)
                        .and_then(|name| Pad::from_name(&name))
                        .is_some_and(|pad| s.get().$state_method(pad)))
                })?,
            )?;
        }};
    }
    pad_query!("Pressed", pressed);
    pad_query!("Pressing", pressing);
    pad_query!("Released", released);
    pad_query!("Releasing", releasing);

    let s = crate::Local::new(state.clone());
    let repeats = crate::Local::new(RefCell::new(HashMap::<String, Repeat>::new()));
    let c = ctx.clone();
    table.set(
        "RepeatWhilePressing",
        lua.create_function(move |_, args: MultiValue| {
            let Some(name) = arg_text(&args, 0) else {
                return Ok(());
            };
            let pressing = Pad::from_name(&name).is_some_and(|pad| s.get().pressing(pad));
            let key = format!("pad:{name}");
            repeat_tick(
                repeats.get(),
                key,
                pressing,
                arg_number(&args, 1).unwrap_or(0.0),
                arg_function(&args, 2),
                f64::from(c.world().delta_time()),
            )
        })?,
    )?;

    // The key config is not used on Android and 7(a) hides the keyboard hints, so no bindings are
    // reported (NavInput.bindingNames therefore stays empty, 03-skin-usage 3.7a).
    // UNSUPPORTED: no key config binding exists on the phone; the safe answer is C#'s out-of-range one
    table.set(
        "GetBindingCount",
        lua.create_function(|_, _: MultiValue| Ok(0i64))?,
    )?;
    table.set(
        "GetBindingDevice",
        lua.create_function(|_, _: MultiValue| Ok(String::new()))?,
    )?;
    table.set(
        "GetBindingName",
        lua.create_function(|_, _: MultiValue| Ok(String::new()))?,
    )?;

    // ---- keyboard (only the six navigation keys are synthesized) -----------------------------
    // UNSUPPORTED: every other PC key is always false so the standard shortcut UI stays hidden (3.7a)
    macro_rules! key_query {
        ($name:literal, $state_method:ident) => {{
            let s = crate::Local::new(state.clone());
            table.set(
                $name,
                lua.create_function(move |_, args: MultiValue| {
                    Ok(arg_text(&args, 0).is_some_and(|key| s.get().$state_method(&key)))
                })?,
            )?;
        }};
    }
    key_query!("KeyboardPressed", key_pressed);
    key_query!("KeyboardPressing", key_pressing);
    key_query!("KeyboardReleased", key_released);
    key_query!("KeyboardReleasing", key_releasing);

    let s = crate::Local::new(state.clone());
    let repeats = crate::Local::new(RefCell::new(HashMap::<String, Repeat>::new()));
    let c = ctx.clone();
    table.set(
        "KeyboardRepeatWhilePressing",
        lua.create_function(move |_, args: MultiValue| {
            let Some(name) = arg_text(&args, 0) else {
                return Ok(());
            };
            let pressing = s.get().key_pressing(&name);
            let key = format!("kb:{name}");
            repeat_tick(
                repeats.get(),
                key,
                pressing,
                arg_number(&args, 1).unwrap_or(0.0),
                arg_function(&args, 2),
                f64::from(c.world().delta_time()),
            )
        })?,
    )?;

    // ---- mouse -------------------------------------------------------------------------------
    let s = crate::Local::new(state.clone());
    table.set(
        "GetMouseX",
        lua.create_function(move |_, _: MultiValue| {
            let (x, _) = mouse_surface(s.get()).unwrap_or((-1.0, -1.0));
            Ok(f64::from(x))
        })?,
    )?;
    let s = crate::Local::new(state.clone());
    table.set(
        "GetMouseY",
        lua.create_function(move |_, _: MultiValue| {
            let (_, y) = mouse_surface(s.get()).unwrap_or((-1.0, -1.0));
            Ok(f64::from(y))
        })?,
    )?;
    let s = crate::Local::new(state.clone());
    table.set(
        "GetMouseXY",
        lua.create_function(move |_, _: MultiValue| {
            let (x, y) = mouse_surface(s.get()).unwrap_or((-1.0, -1.0));
            Ok((f64::from(x), f64::from(y)))
        })?,
    )?;
    let s = crate::Local::new(state.clone());
    let surface = ctx.clone();
    table.set(
        "IsMouseInside",
        lua.create_function(move |_, _: MultiValue| {
            let (w, h) = surface.world().logical_resolution();
            Ok(match mouse_surface(s.get()) {
                Some((x, y)) => {
                    x >= 0.0
                        && y >= 0.0
                        && f64::from(x) < f64::from(w)
                        && f64::from(y) < f64::from(h)
                }
                None => false,
            })
        })?,
    )?;
    let surface = ctx.clone();
    table.set(
        "GetSurfaceWidth",
        lua.create_function(move |_, _: MultiValue| {
            Ok(i64::from(surface.world().logical_resolution().0))
        })?,
    )?;
    let surface = ctx.clone();
    table.set(
        "GetSurfaceHeight",
        lua.create_function(move |_, _: MultiValue| {
            Ok(i64::from(surface.world().logical_resolution().1))
        })?,
    )?;

    // GetMouseDelta resets per call (`_pmx/_pmy`, LuaInput.cs:181-188), so the "already read"
    // frame is per script, not in the shared state.
    let s = crate::Local::new(state.clone());
    let taken = crate::Local::new(Cell::new(0u64));
    table.set(
        "GetMouseDelta",
        lua.create_function(move |_, _: MultiValue| {
            let id = s.get().frame_id();
            let delta = if taken.get().get() == id {
                (0.0, 0.0)
            } else {
                taken.get().set(id);
                s.get().pointer_delta()
            };
            let (x, y) = if s.get().blocked.get() {
                (0.0, 0.0)
            } else {
                delta
            };
            Ok((f64::from(x), f64::from(y)))
        })?,
    )?;

    let s = crate::Local::new(state.clone());
    table.set(
        "GetScrollDelta",
        lua.create_function(move |_, _: MultiValue| {
            let (x, y) = s.get().take_scroll();
            let (x, y) = if s.get().blocked.get() {
                (0.0, 0.0)
            } else {
                (x, y)
            };
            Ok((f64::from(x), f64::from(y)))
        })?,
    )?;

    let s = crate::Local::new(state.clone());
    table.set(
        "SetMouseLocked",
        lua.create_function(move |_, _: MultiValue| {
            // The cursor cannot be captured on a touch screen; the delta baseline is reset as C#
            // does (LuaInput.cs:174-178) and the lock itself is ignored.
            s.get().reset_pointer_delta();
            Ok(())
        })?,
    )?;

    macro_rules! mouse_query {
        ($name:literal, $state_method:ident) => {{
            let s = crate::Local::new(state.clone());
            table.set(
                $name,
                lua.create_function(move |_, args: MultiValue| {
                    let index = arg_text(&args, 0).map(|b| mouse_button(&b)).unwrap_or(-1);
                    // UNSUPPORTED: a touch screen has the left button only (04-pocket-integration 4.6)
                    Ok(index == 0 && !s.get().blocked.get() && s.get().$state_method())
                })?,
            )?;
        }};
    }
    mouse_query!("MousePressed", pointer_pressed);
    mouse_query!("MousePressing", pointer_down);
    mouse_query!("MouseReleased", pointer_released);

    // ---- text input --------------------------------------------------------------------------
    let s = crate::Local::new(state.clone());
    let w = ctx.clone();
    table.set(
        "CreateTextInput",
        lua.create_function(move |lua, args: MultiValue| {
            let initial = arg_text(&args, 0).unwrap_or_default();
            // CTextInput: (uint)Math.Max(1, maxLength), default 64 (LuaInput.cs:139)
            let max_length = arg_number(&args, 1).map_or(64, |v| (v.max(1.0) as usize).max(1));
            let input = LuaTextInput {
                state: s.get().clone(),
                world: w.world().clone(),
                text: initial,
                max_length,
            };
            lua.create_userdata(input)
        })?,
    )?;

    lua.globals().set("INPUT", table)
}

/// `MouseSurfacePosition` (LuaInput.cs:152-160): `None` is C#'s (-1, -1).
fn mouse_surface(state: &InputState) -> Option<(f32, f32)> {
    if state.blocked.get() {
        return None;
    }
    state.pointer()
}

/// The `INPUT` members that are deliberately not (fully) implemented on Android.
pub fn unsupported_members() -> &'static [&'static str] {
    &[
        // no key config on Android: GetBinding* answer 0/"" (3.7a)
        "INPUT.GetBindingCount",
        "INPUT.GetBindingDevice",
        "INPUT.GetBindingName",
        // 2P..5P drum pads have no UI on the phone (04-pocket-integration 4.6)
        "INPUT.Pressed(2P..5P)",
        // touch has the left button only
        "INPUT.MousePressed(Right/Middle/button4/button5)",
        // the caret stays at the end; no selection, no IME pre-editing
        "TextInput.caret/selection/IME",
    ]
}
