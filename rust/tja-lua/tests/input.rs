//! INPUT: the Android mapping (touch = virtual mouse, drums + Decide/Cancel, synthesized
//! navigation keys), the one-frame edges, RepeatWhilePressing and the text input.
//!
//! The mapping is the one in 04-pocket-integration 4.6 / 03-skin-usage 3.7; the last test runs the
//! shipped `Global/Modules/Lib/Input/NavInput.lua` (through the skin's shim, exactly as
//! `dan_select/Script.lua` requires it) and the hover/click block of dan_select's menu.

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use tja_lua::api::input::{InputFrame, InputState, Pad, PadSet, TextInputFrame};
use tja_lua::lifecycle::Stage;
use tja_lua::{Env, World};

fn pc_reference_dir() -> PathBuf {
    // Empty when unset; callers skip when the reference tree is absent.
    let dir = std::env::var_os("TJAPOCKET_PC_REFERENCE_DIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    match dir.canonicalize() {
        Ok(path) => {
            let text = path.to_string_lossy();
            PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text))
        }
        Err(_) => dir,
    }
}

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root =
            std::env::temp_dir().join(format!("tja-lua-input-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("skin")).unwrap();
        fs::create_dir_all(root.join("global")).unwrap();
        Tree { root }
    }
    fn skin(&self) -> PathBuf {
        self.root.join("skin")
    }
    fn global(&self) -> PathBuf {
        self.root.join("global")
    }
    fn write(&self, rel: &str, text: &str) {
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn copy(&self, from: &std::path::Path, rel: &str) -> bool {
        let Ok(bytes) = fs::read(from) else {
            return false;
        };
        let path = self.root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
        true
    }
    fn world(&self) -> Rc<World> {
        let mut env = Env::new(self.skin());
        env.global_dir = Some(self.global());
        World::new(env)
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn stage(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> tja_lua::StageHandle {
    tree.write(&format!("skin/Modules/Stages/{name}/Script.lua"), script);
    Stage::load(
        world,
        name,
        tree.skin().join("Modules/Stages").join(name),
        false,
    )
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|l| l.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

fn pads(pads: &[Pad]) -> PadSet {
    pads.iter().copied().collect()
}

/// One rendered frame: the host feeds the input first, then the stage's update/draw runs.
fn drive(
    world: &Rc<World>,
    stage: &tja_lua::StageHandle,
    ms: i64,
    dt: f32,
    input: InputFrame,
) -> Vec<String> {
    world.state::<InputState>().begin_frame(input);
    world.set_time(ms, dt);
    stage.borrow_mut().draw_frame();
    logs(world)
}

fn frame(
    world: &Rc<World>,
    stage: &tja_lua::StageHandle,
    ms: i64,
    input: InputFrame,
) -> Vec<String> {
    drive(world, stage, ms, 1.0 / 60.0, input)
}

#[test]
fn pad_edges_live_one_frame() {
    let tree = Tree::new("edges");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            local function q(name)
                return table.concat({
                    tostring(INPUT:Pressed(name)), tostring(INPUT:Pressing(name)),
                    tostring(INPUT:Released(name)), tostring(INPUT:Releasing(name)),
                }, ",")
            end
            debugLog(q("LRed") .. "|" .. q("lred") .. "|" .. q("12") .. "|" .. q("LRed2P"))
        end
        "#,
    );
    let down = InputFrame {
        held: pads(&[Pad::LRED]),
        ..InputFrame::default()
    };

    // the frame it goes down: pressed and pressing; names are case-insensitive and numeric
    assert_eq!(
        frame(&world, &s, 0, down.clone()),
        vec!["true,true,false,false|true,true,false,false|true,true,false,false|false,false,false,false"]
    );
    // held: pressing only (the edge is gone, C# bPressed)
    assert_eq!(
        frame(&world, &s, 16, down.clone()),
        vec!["false,true,false,false|false,true,false,false|false,true,false,false|false,false,false,false"]
    );
    // up: released, and releasing while not held
    assert_eq!(
        frame(&world, &s, 32, InputFrame::default()),
        vec!["false,false,true,true|false,false,true,true|false,false,true,true|false,false,false,false"]
    );
    assert_eq!(
        frame(&world, &s, 48, InputFrame::default()),
        vec!["false,false,false,true|false,false,false,true|false,false,false,true|false,false,false,false"]
    );

    // a tap shorter than a frame still reports its press once
    let s2 = stage(
        &tree,
        &world,
        "t",
        r#"function update() debugLog(tostring(INPUT:Pressed("RBlue")) .. "," .. tostring(INPUT:Pressing("RBlue"))) end"#,
    );
    let tap = InputFrame {
        pressed: pads(&[Pad::RBLUE]),
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s2, 64, tap), vec!["true,true"]);
    assert_eq!(
        frame(&world, &s2, 80, InputFrame::default()),
        vec!["false,false"]
    );
}

#[test]
fn multiplayer_pads_are_always_false() {
    let tree = Tree::new("2p");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            debugLog(table.concat({
                tostring(INPUT:Pressed("LRed2P")), tostring(INPUT:Pressing("RBlue2P")),
                tostring(INPUT:Released("Clap3P")), tostring(INPUT:Releasing("LRed4P")),
                tostring(INPUT:Pressed("Clap")),
            }, ","))
        end
        "#,
    );
    // the host holds them: 2P..5P answer false (no such UI on the phone), player 1's clap passes
    let held = InputFrame {
        held: pads(&[
            Pad::from_name("LRed2P").unwrap(),
            Pad::from_name("RBlue2P").unwrap(),
            Pad::from_name("Clap").unwrap(),
        ]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 0, held),
        vec!["false,false,false,false,true"]
    );
}

#[test]
fn a_transition_blocks_pads_and_the_mouse() {
    let tree = Tree::new("blocked");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            local x, y = INPUT:GetMouseXY()
            local dx, dy = INPUT:GetMouseDelta()
            local sx, sy = INPUT:GetScrollDelta()
            debugLog(table.concat({
                tostring(INPUT:Pressed("LRed")), tostring(INPUT:Pressing("LRed")),
                tostring(INPUT:Released("LRed")),
                tostring(INPUT:MousePressed("Left")), tostring(INPUT:MousePressing("Left")),
                tostring(x), tostring(y), tostring(dx), tostring(dy), tostring(sx), tostring(sy),
                tostring(INPUT:IsMouseInside()),
            }, ","))
        end
        "#,
    );
    let input = world.state::<InputState>();
    let down = InputFrame {
        held: pads(&[Pad::LRED]),
        pointer: Some((100.0, 100.0)),
        pointer_down: true,
        pointer_pressed: true,
        scroll: (0.0, 2.0),
        ..InputFrame::default()
    };

    input.set_blocked(true);
    assert_eq!(
        frame(&world, &s, 0, down.clone()),
        vec!["false,false,false,false,false,-1.0,-1.0,0.0,0.0,0.0,0.0,false"]
    );
    // the pad is still held across the transition: releasing itself is not blocked (CPad.cs:110)
    assert_eq!(
        frame(&world, &s, 16, down),
        vec!["false,false,false,false,false,-1.0,-1.0,0.0,0.0,0.0,0.0,false"]
    );

    input.set_blocked(false);
    let held = InputFrame {
        held: pads(&[Pad::LRED]),
        pointer: Some((100.0, 100.0)),
        pointer_down: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 32, held),
        vec!["false,true,false,false,true,100.0,100.0,0.0,0.0,0.0,0.0,true"]
    );
}

#[test]
fn touch_is_a_virtual_mouse() {
    let tree = Tree::new("mouse");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        STAGES:SetResolution(1280, 720)
        function update()
            local x, y = INPUT:GetMouseXY()
            local dx, dy = INPUT:GetMouseDelta()
            local dx2, dy2 = INPUT:GetMouseDelta()   -- the second read of a frame is 0 (C# _pmx/_pmy)
            debugLog(table.concat({
                tostring(x), tostring(y), tostring(INPUT:GetMouseX()), tostring(INPUT:GetMouseY()),
                tostring(INPUT:IsMouseInside()),
                tostring(INPUT:MousePressed("Left")), tostring(INPUT:MousePressing("Left")),
                tostring(INPUT:MouseReleased("Left")),
                tostring(INPUT:MousePressing("Right")),
                tostring(dx), tostring(dy), tostring(dx2), tostring(dy2),
                tostring(INPUT:GetSurfaceWidth()), tostring(INPUT:GetSurfaceHeight()),
            }, ","))
        end
        "#,
    );

    // no pointer at all: C# without a mouse
    assert_eq!(
        frame(&world, &s, 0, InputFrame::default()),
        vec!["-1.0,-1.0,-1.0,-1.0,false,false,false,false,false,0.0,0.0,0.0,0.0,1280,720"]
    );
    // the first touch appears at (100, 200) and goes down: it counts as movement onto the surface
    let touch = InputFrame {
        pointer: Some((100.0, 200.0)),
        pointer_down: true,
        pointer_pressed: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 16, touch),
        vec!["100.0,200.0,100.0,200.0,true,true,true,false,false,100.0,200.0,0.0,0.0,1280,720"]
    );
    // dragging: the delta is the movement, the press edge is gone
    let drag = InputFrame {
        pointer: Some((110.0, 205.0)),
        pointer_down: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 32, drag),
        vec!["110.0,205.0,110.0,205.0,true,false,true,false,false,10.0,5.0,0.0,0.0,1280,720"]
    );
    // lifting: released; the position stays where the finger left it
    let lift = InputFrame {
        pointer: Some((110.0, 205.0)),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 48, lift),
        vec!["110.0,205.0,110.0,205.0,true,false,false,true,false,0.0,0.0,0.0,0.0,1280,720"]
    );
    // outside the letterbox: not inside the surface
    let outside = InputFrame {
        pointer: Some((1300.0, 205.0)),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 64, outside),
        vec!["1300.0,205.0,1300.0,205.0,false,false,false,false,false,1190.0,0.0,0.0,0.0,1280,720"]
    );
}

#[test]
fn navigation_keys_are_synthesized_from_pads_and_swipes() {
    let tree = Tree::new("keys");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local KEYS = { "Return", "Escape", "LeftArrow", "RightArrow", "UpArrow", "DownArrow", "Tab", "F1", "Space" }
        function update()
            local out = {}
            for _, k in ipairs(KEYS) do
                out[#out + 1] = tostring(INPUT:KeyboardPressed(k)) .. "/" .. tostring(INPUT:KeyboardPressing(k))
            end
            debugLog(table.concat(out, " "))
        end
        "#,
    );

    // Decide -> Return, LeftChange -> LeftArrow, a swipe up -> UpArrow (one press edge)
    let decide = InputFrame {
        held: pads(&[Pad::DECIDE, Pad::LEFT_CHANGE]),
        scroll: (0.0, 1.0),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 0, decide),
        vec!["true/true false/false true/true false/false true/true false/false false/false false/false false/false"]
    );
    // held: still pressing, no new press edge
    let held = InputFrame {
        held: pads(&[Pad::DECIDE, Pad::LEFT_CHANGE]),
        scroll: (0.0, 1.0),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 16, held),
        vec!["false/true false/false false/true false/false false/true false/false false/false false/false false/false"]
    );
    // Cancel (the Android Back arrives here) -> Escape; RightChange -> RightArrow; swipe down -> DownArrow
    let other = InputFrame {
        held: pads(&[Pad::CANCEL, Pad::RIGHT_CHANGE]),
        scroll: (0.0, -1.0),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 32, other),
        vec!["false/false true/true false/false true/true false/false true/true false/false false/false false/false"]
    );

    // KeyboardReleasing is !pressing, like FDK's KeyReleasing (IInputDevice.cs:53)
    let s2 = stage(
        &tree,
        &world,
        "t",
        r#"function update() debugLog(tostring(INPUT:KeyboardReleasing("Escape")) .. "," .. tostring(INPUT:KeyboardReleasing("Tab"))) end"#,
    );
    // Tab is a real hardware key now, so releasing it is true while it is not held.
    assert_eq!(
        frame(&world, &s2, 48, InputFrame::default()),
        vec!["true,true"]
    );
}

#[test]
fn hardware_keys_are_named_and_have_one_frame_edges() {
    let tree = Tree::new("hardware-keys");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            local function q(name)
                return table.concat({
                    tostring(INPUT:KeyboardPressed(name)), tostring(INPUT:KeyboardPressing(name)),
                    tostring(INPUT:KeyboardReleased(name)), tostring(INPUT:KeyboardReleasing(name)),
                }, ",")
            end
            debugLog(q("LeftControl") .. "|" .. q("F2"))
        end
        "#,
    );
    let control = InputFrame {
        keys: vec!["LeftControl".into()],
        ..InputFrame::default()
    };
    // The name is case-insensitive, as Enum.TryParse is (LuaInput.cs:85).
    assert_eq!(
        frame(&world, &s, 0, control),
        vec!["true,true,false,false|false,false,false,true"]
    );
    // Held: no new press edge.
    let held = InputFrame {
        keys: vec!["leftcontrol".into()],
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 16, held),
        vec!["false,true,false,false|false,false,false,true"]
    );
    // Released: one release edge, then releasing.
    assert_eq!(
        frame(&world, &s, 32, InputFrame::default()),
        vec!["false,false,true,true|false,false,false,true"]
    );
    // F2 alone presses F2 and leaves LeftControl alone.
    let f2 = InputFrame {
        keys: vec!["F2".into()],
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 48, f2),
        vec!["false,false,false,true|true,true,false,false"]
    );
}

/// `EKeyConfigPad` names a host or a skin may pass that are not drum pads.
#[test]
fn drum_face_decides_and_android_back_cancels() {
    let tree = Tree::new("decide");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            debugLog(table.concat({
                tostring(INPUT:Pressed("Decide")), tostring(INPUT:Pressing("Decide")),
                tostring(INPUT:Pressed("Cancel")), tostring(INPUT:Pressing("Cancel")),
                tostring(INPUT:KeyboardPressed("Return")), tostring(INPUT:KeyboardPressed("Escape")),
                tostring(INPUT:Released("Cancel")),
            }, ","))
        end
        "#,
    );

    // a drum face is Decide (and Return); the rim is navigation (LBlue/RBlue), not Cancel
    let face = InputFrame {
        held: pads(&[Pad::LRED]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 0, face),
        vec!["true,true,false,false,true,false,false"]
    );
    let face2 = InputFrame {
        held: pads(&[Pad::LRED]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 16, face2),
        vec!["false,true,false,false,false,false,false"]
    );
    let rim = InputFrame {
        held: pads(&[Pad::RBLUE]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 32, rim),
        vec!["false,false,false,false,false,false,false"]
    );

    // the Android Back is Cancel (and Escape)
    let back = InputFrame {
        back: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 48, back),
        vec!["false,false,true,true,false,true,false"]
    );
    // an on-screen Cancel and the Back in one frame make one press
    let both = InputFrame {
        held: pads(&[Pad::CANCEL]),
        back: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 64, both),
        vec!["false,false,true,true,false,true,false"]
    );
    let held = InputFrame {
        held: pads(&[Pad::CANCEL]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 80, held),
        vec!["false,false,false,true,false,false,false"]
    );
    assert_eq!(
        frame(&world, &s, 96, InputFrame::default()),
        vec!["false,false,false,false,false,false,true"]
    );
}

#[test]
fn no_key_config_bindings_are_reported() {
    let tree = Tree::new("bindings");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function update()
            debugLog(table.concat({
                tostring(INPUT:GetBindingCount("LRed")),
                "[" .. INPUT:GetBindingDevice("LRed", 0) .. "]",
                "[" .. INPUT:GetBindingName("LRed", 0) .. "]",
                tostring(INPUT:GetBindingCount("NoSuchPad")),
                tostring(INPUT:Pressed("NoSuchPad")),
                tostring(INPUT:KeyboardPressed("Escape")),
            }, ","))
        end
        "#,
    );
    let enter = InputFrame {
        held: pads(&[Pad::DECIDE]),
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 0, enter), vec!["0,[],[],0,false,false"]);
    let back = InputFrame {
        held: pads(&[Pad::CANCEL]),
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 16, back), vec!["0,[],[],0,false,true"]);
}

#[test]
fn repeat_while_pressing_fires_once_per_interval() {
    let tree = Tree::new("repeat");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local n, zero = 0, 0
        function update()
            INPUT:RepeatWhilePressing("LRed", 0.1, function() n = n + 1 end)
            INPUT:RepeatWhilePressing("RBlue", 0, function() zero = zero + 1 end)
            debugLog(n .. "," .. zero)
        end
        "#,
    );
    let held = InputFrame {
        held: pads(&[Pad::LRED, Pad::RBLUE]),
        ..InputFrame::default()
    };
    let dt = 0.05; // 20 fps: one 0.1 s interval is two frames
    assert_eq!(drive(&world, &s, 0, dt, held.clone()), vec!["0,1"]);
    assert_eq!(drive(&world, &s, 50, dt, held.clone()), vec!["1,1"]);
    assert_eq!(drive(&world, &s, 100, dt, held.clone()), vec!["1,1"]);
    assert_eq!(drive(&world, &s, 150, dt, held.clone()), vec!["2,1"]);
    // released: both counters stop
    assert_eq!(
        drive(&world, &s, 200, dt, InputFrame::default()),
        vec!["2,1"]
    );
    // pressed again: the interval-0 counter fires once on the new press, the other restarts
    assert_eq!(drive(&world, &s, 250, dt, held.clone()), vec!["2,2"]);
    assert_eq!(drive(&world, &s, 300, dt, held), vec!["3,2"]);
}

#[test]
fn text_input_applies_typing_and_confirms_with_enter() {
    let tree = Tree::new("text");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local ti
        function activate() ti = INPUT:CreateTextInput("ab", 4) end
        function update()
            local submitted = ti:Update()
            debugLog(tostring(ti.Text) .. "|" .. tostring(submitted) .. "|" .. tostring(ti.DisplayText))
        end
        "#,
    );
    s.borrow_mut().activate();

    // 0 ms: the caret blinks off (CTextInput.cs:124); typing is appended
    let typed = InputFrame {
        text: TextInputFrame {
            typed: "1".into(),
            ..TextInputFrame::default()
        },
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 0, typed), vec!["ab1|false|ab1"]);
    // 500 ms: the caret shows; maxLength 4 bytes truncates the rest
    let type_more = InputFrame {
        text: TextInputFrame {
            typed: "xyz".into(),
            ..TextInputFrame::default()
        },
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 500, type_more), vec!["ab1x|false|ab1x|"]);
    // backspace removes one character; 1100 ms blinks off again
    let back = InputFrame {
        text: TextInputFrame {
            backspace: 1,
            ..TextInputFrame::default()
        },
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 1100, back), vec!["ab1|false|ab1"]);
    // Enter confirms
    let enter = InputFrame {
        text: TextInputFrame {
            enter: true,
            ..TextInputFrame::default()
        },
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 1500, enter), vec!["ab1|true|ab1|"]);
}

#[test]
fn text_input_text_is_assignable() {
    let tree = Tree::new("textset");
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        function activate()
            local ti = INPUT:CreateTextInput("old", 8)
            ti.Text = "new"
            debugLog("[" .. ti.Text .. "]")
            ti.Text = nil
            debugLog("[" .. ti.Text .. "]")
            ti:Dispose()
        end
        function update() end
        "#,
    );
    s.borrow_mut().activate();
    assert_eq!(logs(&world), vec!["[new]", "[]"]);
}

/// The shipped `NavInput.lua` (unchanged) driving dan_select-style navigation: the menu's `navPn`
/// calls, its hover/click block (Script.lua:493-500) and `bindingNames` without a key config.
#[test]
fn shipped_nav_input_drives_the_dan_select_menu() {
    let global_nav = pc_reference_dir().join("Global/Modules/Lib/Input/NavInput.lua");
    let skin_shim = pc_reference_dir().join("System/Open-World Memories/Modules/Lib/NavInput.lua");
    let tree = Tree::new("navinput");
    if !tree.copy(&global_nav, "global/Modules/Lib/Input/NavInput.lua")
        || !tree.copy(&skin_shim, "skin/Modules/Lib/NavInput.lua")
    {
        return; // the skin is not installed: nothing to drive
    }
    let world = tree.world();
    let s = stage(
        &tree,
        &world,
        "s",
        r#"
        local NavInput = require("NavInput")   -- the skin's shim, like dan_select/Script.lua:7
        local navPn = NavInput.p[1]
        local entries = { 100, 200, 300 }
        local function entryAt(x, y)
            if x == nil or y == nil then return nil end
            for i, top in ipairs(entries) do
                if y >= top and y < top + 80 then return i end
            end
            return nil
        end
        local mouse_over, menu_sel = nil, 1
        function update()
            local out = {
                "up=" .. tostring(navPn.upOrPadLeft()),
                "upOnly=" .. tostring(navPn.up()),
                "leftKb=" .. tostring(navPn.leftKeyboard()),
                "left=" .. tostring(navPn.left()),
                "right=" .. tostring(navPn.right()),
                "cancel=" .. tostring(navPn.cancel()),
                "decide=" .. tostring(navPn.decide()),
            }
            local mdx, mdy = INPUT:GetMouseDelta()
            if (mdx ~= 0 or mdy ~= 0) and INPUT:IsMouseInside() then
                mouse_over = entryAt(INPUT:GetMouseXY())
                if mouse_over ~= nil then menu_sel = mouse_over end
            end
            local clicked = INPUT:MousePressed("Left") and mouse_over ~= nil
                and entryAt(INPUT:GetMouseXY()) == menu_sel
            out[#out + 1] = "sel=" .. menu_sel .. " clicked=" .. tostring(clicked)
            local names = NavInput.bindingNames("decide", 1)
            out[#out + 1] = "names=" .. #names .. ":" .. tostring(names[1])
            debugLog(table.concat(out, " "))
        end
        "#,
    );

    let line = |pressed: &str, sel: u8, clicked: bool| -> Vec<String> {
        vec![format!(
            "{pressed} sel={sel} clicked={clicked} names=1:Enter"
        )]
    };
    let none =
        "up=false upOnly=false leftKb=false left=false right=false cancel=false decide=false";

    // nothing pressed
    assert_eq!(
        frame(&world, &s, 0, InputFrame::default()),
        line(none, 1, false)
    );

    // the left rim is "left" and "upOrPadLeft" for P1 (and, unlike PC, not Cancel: the rim
    // navigates, the system Back cancels)
    let blue = InputFrame {
        held: pads(&[Pad::LBLUE]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 16, blue),
        line(
            "up=true upOnly=false leftKb=false left=true right=false cancel=false decide=false",
            1,
            false
        )
    );

    // the right rim is "right"
    let red = InputFrame {
        held: pads(&[Pad::RBLUE]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 24, red),
        line(
            "up=false upOnly=false leftKb=false left=false right=true cancel=false decide=false",
            1,
            false
        )
    );

    // LeftChange (a screen-edge tap the host maps) reaches the keyboard nav path too
    let left = InputFrame {
        held: pads(&[Pad::LEFT_CHANGE]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 32, left),
        line(
            "up=true upOnly=false leftKb=true left=true right=false cancel=false decide=false",
            1,
            false
        )
    );

    // a swipe up is the UpArrow NavInput reads directly, so navPn.up() works without a keyboard
    let swipe = InputFrame {
        scroll: (0.0, 1.0),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 40, swipe),
        line(
            "up=true upOnly=true leftKb=false left=false right=false cancel=false decide=false",
            1,
            false
        )
    );

    // Decide is the drum face (the row is picked with the rim, decided with the face)
    let decide = InputFrame {
        held: pads(&[Pad::LRED]),
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 48, decide),
        line(
            "up=false upOnly=false leftKb=false left=false right=false cancel=false decide=true",
            1,
            false
        )
    );
    // Cancel is the Android Back (and the rim); navPn.cancel() leaves the screen
    let cancel = InputFrame {
        back: true,
        ..InputFrame::default()
    };
    assert_eq!(
        frame(&world, &s, 64, cancel),
        line(
            "up=false upOnly=false leftKb=false left=false right=false cancel=true decide=false",
            1,
            false
        )
    );

    // a touch inside the second entry hovers it and decides it on the same frame
    let tap = InputFrame {
        pointer: Some((100.0, 250.0)),
        pointer_down: true,
        pointer_pressed: true,
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 80, tap), line(none, 2, true));
    // the finger stays: no new press edge
    let hold = InputFrame {
        pointer: Some((100.0, 250.0)),
        pointer_down: true,
        ..InputFrame::default()
    };
    assert_eq!(frame(&world, &s, 96, hold), line(none, 2, false));
}
