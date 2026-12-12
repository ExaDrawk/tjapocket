//! COLOR / GRADIENT / SIZE, VECTOR*/MATRIX*/QUATERNION and COUNTER against the C# behaviour.

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use tja_lua::api::color::{
    build_lut, color_value, map_rgba, read_color, read_color01, LuaColor, LUT_BYTES,
};
use tja_lua::lifecycle::Stage;
use tja_lua::{Env, StageHandle, World};

struct Tree {
    root: PathBuf,
}

impl Tree {
    fn new(name: &str) -> Tree {
        let root =
            std::env::temp_dir().join(format!("tja-lua-values-{name}-{}", std::process::id()));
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

fn stage(tree: &Tree, world: &Rc<World>, name: &str, script: &str) -> StageHandle {
    let dir = tree.skin().join("Modules/Stages").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Script.lua"), script).unwrap();
    Stage::load(world, name, dir, false)
}

fn logs(world: &World) -> Vec<String> {
    world
        .drain_logs()
        .into_iter()
        .map(|l| l.trim_start_matches("<Lua Log>: ").to_string())
        .collect()
}

/// Runs one throw-away stage and returns its debugLog lines.
fn run(name: &str, script: &str) -> Vec<String> {
    let tree = Tree::new(name);
    let world = tree.world();
    let s = stage(&tree, &world, "s", script);
    assert!(!s.borrow().is_crashed(), "{:?}", world.drain_notices());
    logs(&world)
}

fn numbers(line: &str) -> Vec<f64> {
    line.split(',')
        .map(|v| v.parse::<f64>().expect(line))
        .collect()
}

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() < 1e-9
}

fn assert_line(line: &str, want: &[f64]) {
    let got = numbers(line);
    assert_eq!(got.len(), want.len(), "{line} vs {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!(close(*g, *w), "{line} vs {want:?}");
    }
}

// --- COLOR ------------------------------------------------------------------------------------

#[test]
fn color_factories_follow_lua_color() {
    let lines = run(
        "color",
        r#"
        local function n(v) return string.format("%.17g", v) end
        local function c(color)
            return n(color.R) .. "," .. n(color.G) .. "," .. n(color.B) .. "," .. n(color.A)
        end
        debugLog(c(COLOR:CreateColorFromRGBA(1, 2, 3)))
        debugLog(c(COLOR:CreateColorFromARGB(128, 1, 2, 3)))
        debugLog(c(COLOR:CreateColorFromHex("FF2080FF")))
        debugLog(c(COLOR:CreateColorFromHex("2080ff")))       -- six digits: alpha 0
        debugLog(c(COLOR:CreateColorFromHex("ff000000")))
        debugLog(c(COLOR:CreateColorFromHex("not a colour"))) -- unparsable: opaque white
        debugLog(c(COLOR:CreateColorFromHex("FFFFFFFF")))
        debugLog(c(COLOR:CreateColorFromHex("0x2080ff")))     -- 0x is not a hex digit
        local v = COLOR:CreateColorFromRGBA(10, 20, 30, 40)
        v.R = 7
        v.A = 0
        debugLog(c(v))
        "#,
    );
    assert_eq!(lines.len(), 9, "{lines:?}");
    assert_line(&lines[0], &[1.0, 2.0, 3.0, 255.0]);
    assert_line(&lines[1], &[1.0, 2.0, 3.0, 128.0]);
    assert_line(&lines[2], &[32.0, 128.0, 255.0, 255.0]);
    assert_line(&lines[3], &[32.0, 128.0, 255.0, 0.0]);
    assert_line(&lines[4], &[0.0, 0.0, 0.0, 255.0]);
    assert_line(&lines[5], &[255.0, 255.0, 255.0, 255.0]);
    assert_line(&lines[6], &[255.0, 255.0, 255.0, 255.0]);
    assert_line(&lines[7], &[255.0, 255.0, 255.0, 255.0]);
    assert_line(&lines[8], &[7.0, 20.0, 30.0, 0.0]);
}

#[test]
fn read_color_keeps_csharp_byte_range_and_offers_unit_range() {
    let lua = mlua::Lua::new();
    let value = color_value(&lua, LuaColor::new(10, 20, 30, 40)).unwrap();
    assert_eq!(read_color(&value), Some([10.0, 20.0, 30.0, 40.0]));
    let unit = read_color01(&value).unwrap();
    assert!((unit[0] - 10.0 / 255.0).abs() < 1e-7 && (unit[3] - 40.0 / 255.0).abs() < 1e-7);
    assert_eq!(read_color(&mlua::Value::Nil), None);
    // a plain table is not a COLOR in C# either
    let table = lua.create_table().unwrap();
    table.set("R", 1).unwrap();
    assert_eq!(read_color(&mlua::Value::Table(table)), None);
}

#[test]
fn size_factory_exposes_int_fields() {
    let lines = run(
        "size",
        r#"
        local size = SIZE:CreateSize(1280, -720)
        debugLog(string.format("%d,%d", size.Width, size.Height))
        size.Width = 42
        debugLog(string.format("%d,%d", size.Width, size.Height))
        "#,
    );
    assert_eq!(lines, vec!["1280,-720", "42,-720"]);
    let lua = mlua::Lua::new();
    let value = lua
        .create_userdata(tja_lua::api::color::LuaSize {
            width: 3,
            height: 4,
        })
        .unwrap();
    assert_eq!(
        tja_lua::api::color::read_size(&mlua::Value::UserData(value)),
        Some((3, 4))
    );
}

// --- GRADIENT ---------------------------------------------------------------------------------

const TWO_STOPS: &str = r#"
    local g = GRADIENT:Create({ { 0, 0, 0, 0 }, { 1, 255, 255, 255 } })
    GRADIENT:SetActive(g)
    debugLog(string.format("%.17g", g.BlendStrength))
"#;

#[test]
fn gradient_create_builds_the_lut_and_sets_the_active_map() {
    let tree = Tree::new("gradient");
    let world = tree.world();
    let s = stage(&tree, &world, "s", TWO_STOPS);
    assert!(!s.borrow().is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(logs(&world), vec!["1"]);

    let active = tja_lua::api::color::active_gradient(&world).expect("the gradient is active");
    assert_eq!(active.blend, 1.0);
    assert_eq!(active.lut.len(), LUT_BYTES);
    // first texel: stop 0 (0,0,0, alpha default 255); last texel: stop 1 (white)
    assert_eq!(&active.lut[0..4], &[0, 0, 0, 255]);
    assert_eq!(&active.lut[LUT_BYTES - 4..], &[255, 255, 255, 255]);
    // the middle texel is the linear mix
    assert_eq!(&active.lut[128 * 4..128 * 4 + 4], &[128, 128, 128, 255]);

    // ClearActive removes it
    let s = stage(&tree, &world, "clear", "GRADIENT:ClearActive()");
    assert!(!s.borrow().is_crashed());
    assert!(tja_lua::api::color::active_gradient(&world).is_none());
}

#[test]
fn gradient_blend_clamps_and_short_stop_lists_raise() {
    let lines = run(
        "gradient2",
        r#"
        local stops = { { 0, 0, 0, 0 }, { 1, 255, 0, 0 }, { 0.5, 0, 255, 0 } }
        debugLog(string.format("%.17g", GRADIENT:Create(stops, 5).BlendStrength))
        debugLog(string.format("%.17g", GRADIENT:Create(stops, -1).BlendStrength))
        local ok, err = pcall(function() return GRADIENT:Create({ { 0, 0, 0, 0 } }) end)
        local msg = tostring(err)
        debugLog(tostring(ok) .. "|" .. tostring(string.find(msg, "at least 2", 1, true) ~= nil))
        "#,
    );
    assert_eq!(lines, vec!["1", "0", "false|true"]);
}

#[test]
fn gradient_lut_and_map_rgba_match_cg_gradient_map() {
    // stops out of order: BuildLut sorts by position
    let lut = build_lut(&[(1.0, 1.0, 1.0, 1.0, 1.0), (0.0, 0.0, 0.0, 0.0, 1.0)]);
    assert_eq!(&lut[0..4], &[0, 0, 0, 255]);
    assert_eq!(&lut[LUT_BYTES - 4..], &[255, 255, 255, 255]);

    // a mid-grey pixel sampled through the black..white ramp keeps its value,
    // and the alpha is multiplied by the sampled alpha
    let mut rgba = [128u8, 128, 128, 200];
    map_rgba(lut.as_slice(), 1.0, &mut rgba);
    assert!((rgba[0] as i32 - 128).abs() <= 1, "{rgba:?}");
    assert!((rgba[3] as i32 - 200).abs() <= 1, "{rgba:?}");

    // blend 0 leaves the pixels untouched
    let mut rgba = [10u8, 20, 30, 40];
    map_rgba(lut.as_slice(), 0.0, &mut rgba);
    assert_eq!(rgba, [10, 20, 30, 40]);

    // a white ramp replaces every colour with white at blend 1
    let white = build_lut(&[(0.0, 1.0, 1.0, 1.0, 1.0), (1.0, 1.0, 1.0, 1.0, 1.0)]);
    let mut rgba = [10u8, 20, 30, 40];
    map_rgba(white.as_slice(), 1.0, &mut rgba);
    assert_eq!(&rgba[..3], &[255, 255, 255]);
    assert_eq!(rgba[3], 40);
}

// --- vectors ----------------------------------------------------------------------------------

#[test]
fn vector2_fields_methods_and_operators() {
    let lines = run(
        "vector2",
        r#"
        local function n(v) return string.format("%.17g", v) end
        local a = VECTOR2:CreateVector2(3, 4)
        debugLog(n(a.X) .. "," .. n(a.Y))
        debugLog(n(a:Length()) .. "," .. n(a:LengthSq()) .. "," .. n(a:Dot(VECTOR2:One())))
        local c = a:Normalized():Scale(10)
        debugLog(n(c.X) .. "," .. n(c.Y))
        local d = a + VECTOR2:CreateVector2(1, 2)
        debugLog(n(d.X) .. "," .. n(d.Y))
        local e = a * 2
        debugLog(n(e.X) .. "," .. n(e.Y))
        local f = a / 2
        debugLog(n(f.X) .. "," .. n(f.Y))
        local g = -a
        debugLog(n(g.X) .. "," .. n(g.Y))
        debugLog(tostring(a) .. "|" .. a:ToString())
        debugLog(n(a:Cross(VECTOR2:One())) .. "," .. n(a:Distance(VECTOR2:One())))
        local h = a:Rotate(math.pi / 2)
        debugLog(n(h.X) .. "," .. n(h.Y))
        local x, y = a:Unpack()
        debugLog(n(x) .. "," .. n(y))
        a:Set(7, 8)
        debugLog(n(a.X) .. "," .. n(a.Y) .. "," .. tostring(a == VECTOR2:CreateVector2(7, 8)))
        local l = VECTOR2:Zero():Lerp(VECTOR2:CreateVector2(10, 20), 0.25)
        debugLog(n(l.X) .. "," .. n(l.Y))
        debugLog(n(VECTOR2:Zero().X) .. "," .. n(VECTOR2:One().X))
        "#,
    );
    assert_eq!(lines.len(), 14, "{lines:?}");
    assert_line(&lines[0], &[3.0, 4.0]);
    assert_line(&lines[1], &[5.0, 25.0, 7.0]);
    assert_line(&lines[2], &[6.0, 8.0]);
    assert_line(&lines[3], &[4.0, 6.0]);
    assert_line(&lines[4], &[6.0, 8.0]);
    assert_line(&lines[5], &[1.5, 2.0]);
    assert_line(&lines[6], &[-3.0, -4.0]);
    assert_eq!(lines[7], "(3, 4)|(3, 4)");
    assert_line(&lines[8], &[-1.0, 13f64.sqrt()]);
    assert_line(&lines[9], &[-4.0, 3.0]);
    assert_line(&lines[10], &[3.0, 4.0]);
    assert_eq!(lines[11], "7,8,true");
    assert_line(&lines[12], &[2.5, 5.0]);
    assert_eq!(lines[13], "0,1");
}

#[test]
fn vector3_and_vector4_methods() {
    let lines = run(
        "vector34",
        r#"
        local function n(v) return string.format("%.17g", v) end
        local x = VECTOR3:CreateVector3(1, 0, 0)
        debugLog(n(x:Dot(VECTOR3:CreateVector3(0, 1, 0))))
        local c = x:Cross(VECTOR3:CreateVector3(0, 1, 0))
        debugLog(n(c.X) .. "," .. n(c.Y) .. "," .. n(c.Z))
        local r = VECTOR3:CreateVector3(1, -1, 0):Reflect(VECTOR3:CreateVector3(0, 1, 0))
        debugLog(n(r.X) .. "," .. n(r.Y) .. "," .. n(r.Z))
        local z = VECTOR3:Zero()
        local u = VECTOR3:CreateVector3(1, 2, 2):Normalized()
        debugLog(n(u.X) .. "," .. n(u.Y) .. "," .. n(u.Z) .. "," .. n(VECTOR3:One():Length()))
        debugLog(n(z:Distance(VECTOR3:CreateVector3(0, 3, 4))))
        local a, b, cc = VECTOR3:CreateVector3(1, 2, 3):Unpack()
        debugLog(n(a) .. "," .. n(b) .. "," .. n(cc))
        local v = VECTOR4:CreateVector4(1, 2, 2, 4)
        debugLog(n(v:Length()) .. "," .. n(v:LengthSq()) .. "," .. n(v:Dot(v)))
        local d = v * VECTOR4:One()
        debugLog(n(d.X) .. "," .. n(d.W))
        local w = v / 2
        debugLog(n(w.W) .. "," .. n((-v).X))
        local p, q, rr, s = v:Unpack()
        debugLog(n(p) .. "," .. n(q) .. "," .. n(rr) .. "," .. n(s))
        v:Set(4, 3, 2, 1)
        debugLog(n(v.X) .. "," .. n(v.W))
        debugLog(tostring(v) .. "|" .. tostring(VECTOR3:CreateVector3(1, 2, 3) == VECTOR3:CreateVector3(1, 2, 3)))
        "#,
    );
    assert_eq!(lines.len(), 12, "{lines:?}");
    assert_line(&lines[0], &[0.0]);
    assert_line(&lines[1], &[0.0, 0.0, 1.0]);
    assert_line(&lines[2], &[1.0, 1.0, 0.0]);
    assert_line(&lines[3], &[1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 3f64.sqrt()]);
    assert_line(&lines[4], &[5.0]);
    assert_line(&lines[5], &[1.0, 2.0, 3.0]);
    assert_line(&lines[6], &[5.0, 25.0, 25.0]);
    assert_line(&lines[7], &[1.0, 4.0]);
    assert_line(&lines[8], &[2.0, -1.0]);
    assert_line(&lines[9], &[1.0, 2.0, 2.0, 4.0]);
    assert_eq!(lines[10], "4,1");
    assert_eq!(lines[11], "(4, 3, 2, 1)|true");
}

#[test]
fn arbitrary_vector_and_matrix() {
    let lines = run(
        "vector_matrix",
        r#"
        local function n(v) return string.format("%.17g", v) end
        local v = VECTOR:CreateVector(3)
        v:Set(1, 2); v:Set(2, 4); v:Set(3, 4)
        debugLog(n(v:Size()) .. "," .. n(v:Get(1)) .. "," .. n(v:Get(4)))
        local w = v:Scale(0.5)
        debugLog(n(w:Length()) .. "," .. n(v:Dot(v)))
        debugLog(n(v:Normalized():Length()))
        local bad = VECTOR:CreateVector(2)
        debugLog(n(v:Add(bad):Size()) .. "," .. n(v:Dot(bad)) .. "," .. n(v:Lerp(bad, 0.5):Size()))
        local a = MATRIX:CreateMatrix(2, 3)
        debugLog(n(a:RowCount()) .. "," .. n(a:ColCount()))
        a:Set(1, 1, 1); a:Set(1, 2, 2); a:Set(1, 3, 3)
        a:Set(2, 1, 4); a:Set(2, 2, 5); a:Set(2, 3, 6)
        debugLog(n(a:Get(2, 3)) .. "," .. n(a:Get(0, 1)) .. "," .. n(a:Get(3, 1)))
        local b = MATRIX:CreateMatrix(3, 2)
        b:Set(1, 1, 7); b:Set(2, 1, 8); b:Set(3, 1, 9); b:Set(1, 2, 10); b:Set(2, 2, 11); b:Set(3, 2, 12)
        local m = a:Mul(b)
        debugLog(n(m:RowCount()) .. "," .. n(m:ColCount()) .. "," .. n(m:Get(1, 1)) .. "," .. n(m:Get(2, 2)))
        local t = a:Transpose()
        debugLog(n(t:RowCount()) .. "," .. n(t:ColCount()) .. "," .. n(t:Get(3, 2)))
        local vec = MATRIX:CreateMatrix(2, 3):MulVec(VECTOR:CreateVector(3))
        debugLog(n(vec:Size()))
        local id = MATRIX:Identity(3)
        debugLog(n(id:Get(1, 1)) .. "," .. n(id:Get(1, 2)) .. "," .. n(id:Get(3, 3)))
        debugLog(n(a:Add(a):Get(2, 2)) .. "," .. n(a:Sub(a):Get(1, 1)) .. "," .. n(a:Scale(2):Get(1, 3)))
        debugLog(n(a:Mul(a:Transpose()):Get(1, 1)))
        debugLog(n((a * 2):Get(1, 1)))
        "#,
    );
    assert_eq!(lines.len(), 13, "{lines:?}");
    assert_eq!(lines[0], "3,2,0");
    assert_line(&lines[1], &[3.0, 36.0]);
    assert_line(&lines[2], &[1.0]);
    assert_eq!(lines[3], "0,0,0");
    assert_eq!(lines[4], "2,3");
    assert_eq!(lines[5], "6,0,0");
    assert_eq!(lines[6], "2,2,50,167");
    assert_line(&lines[7], &[3.0, 2.0, 6.0]);
    assert_line(&lines[8], &[2.0]);
    assert_eq!(lines[9], "1,0,1");
    assert_line(&lines[10], &[10.0, 0.0, 6.0]);
    assert_line(&lines[11], &[14.0]);
    assert_line(&lines[12], &[2.0]);
}

#[test]
fn fixed_matrices_and_quaternion() {
    let lines = run(
        "matrix_quat",
        r#"
        local function n(v) return string.format("%.17g", v) end
        local r = MATRIX2:Rotation(math.pi / 2)
        debugLog(n(r:Get(1, 1)) .. "," .. n(r:Get(1, 2)) .. "," .. n(r:Determinant()))
        local v = r:MulVec(VECTOR2:CreateVector2(1, 0))
        debugLog(n(v.X) .. "," .. n(v.Y))
        debugLog(n(MATRIX2:Identity():MulVec(VECTOR2:CreateVector2(3, 4)).Y))
        local s = MATRIX2:Scaling(2, 3)
        debugLog(n(s:Transpose():Get(2, 2)) .. "," .. n(s:Mul(s):Get(1, 1)))
        local i3 = MATRIX3:Identity()
        debugLog(n(i3:Determinant()) .. "," .. n(i3:Mul(i3):Get(2, 2)))
        local y = MATRIX3:YawPitchRoll(0, 0, 0)
        debugLog(n(y:Get(1, 1)) .. "," .. n(y:Get(3, 3)))
        local t = MATRIX4:Translation(10, 20, 30)
        local p = t:MulVec(VECTOR4:CreateVector4(1, 2, 3, 1))
        debugLog(n(p.X) .. "," .. n(p.Y) .. "," .. n(p.Z) .. "," .. n(p.W))
        local sc = MATRIX4:Scaling(2, 3, 4)
        debugLog(n(sc:MulVec(VECTOR4:CreateVector4(1, 1, 1, 0)).Z) .. "," .. n(sc:Transpose():Get(1, 1)))
        local q = QUATERNION:FromAxisAngle(0, 1, 0, math.pi / 2)
        local x, yy, z = q:RotateVec(1, 0, 0)
        debugLog(n(x) .. "," .. n(yy) .. "," .. n(z))
        debugLog(n((q * QUATERNION:Identity()).W) .. "," .. n(q:Length()) .. "," .. n(q:Conjugate().Y))
        local half = QUATERNION:Identity():Slerp(q, 0.5)
        local ax, ay, az = half:RotateVec(1, 0, 0)
        debugLog(n(ax) .. "," .. n(ay) .. "," .. n(az))
        debugLog(n((QUATERNION:Create(1, 0, 0, 0):Normalized().X)) .. "," .. n(QUATERNION:Create(0, 0, 0, 0):Normalized().W))
        debugLog(n(QUATERNION:Create(1, 0, 0, 0):Dot(QUATERNION:Create(0, 0, 0, 1))))
        "#,
    );
    assert_eq!(lines.len(), 13, "{lines:?}");
    assert_line(&lines[0], &[0.0, -1.0, 1.0]);
    assert_line(&lines[1], &[0.0, 1.0]);
    assert_line(&lines[2], &[4.0]);
    assert_line(&lines[3], &[3.0, 4.0]);
    assert_eq!(lines[4], "1,1");
    assert_eq!(lines[5], "1,1");
    assert_line(&lines[6], &[11.0, 22.0, 33.0, 1.0]);
    assert_line(&lines[7], &[4.0, 2.0]);
    assert_line(&lines[8], &[0.0, 0.0, -1.0]);
    const R: f64 = std::f64::consts::FRAC_1_SQRT_2;
    assert_line(&lines[9], &[R, 1.0, -R]);
    assert_line(&lines[10], &[R, 0.0, -R]);
    assert_line(&lines[11], &[1.0, 1.0]);
    assert_line(&lines[12], &[0.0]);
}

// --- COUNTER ----------------------------------------------------------------------------------

const N: &str = r#"local function n(v) return string.format("%.17g", v) end"#;

#[test]
fn counter_advances_with_the_frame_delta() {
    let tree = Tree::new("counter");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        local ended = 0
        c = COUNTER:CreateCounter(0, 1, 1.0, function() ended = ended + 1 end)
        c:Start()
        function update() c:Tick(); debugLog(n(c.Value) .. "/" .. ended) end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    world.set_time(0, 0.25);
    s.borrow_mut().draw_frame();
    world.set_time(250, 0.25);
    s.borrow_mut().draw_frame();
    world.set_time(500, 0.25);
    s.borrow_mut().draw_frame();
    world.set_time(750, 0.25); // reaches the end: DoEnd sets the value, calls the ended callback, stops
    s.borrow_mut().draw_frame();
    world.set_time(1000, 0.25); // stopped: no change, no callback
    s.borrow_mut().draw_frame();
    assert!(!s.borrow().is_crashed(), "{:?}", world.drain_notices());
    assert_eq!(
        logs(&world),
        vec!["0.25/0", "0.5/0", "0.75/0", "1/1", "1/1"]
    );
}

#[test]
fn counter_listeners_run_before_the_ended_callback_and_receive_the_eased_value() {
    let tree = Tree::new("counter_listen");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        c = COUNTER:CreateCounterDuration(0, 1, 0.5, function() debugLog("ended " .. n(c.Value)) end)
        c:SetEasing("OUT", "QUAD")
        c:Listen(function(value) debugLog("listen " .. n(value)) end)
        c:Start()
        function update() c:Tick() end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    world.set_time(0, 0.25);
    s.borrow_mut().draw_frame();
    world.set_time(250, 0.25);
    s.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["listen 0.75", "listen 1", "ended 1"]);
}

#[test]
fn counter_loop_wraps_and_calls_the_ended_callback_per_cycle() {
    let tree = Tree::new("counter_loop");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        local ended = 0
        c = COUNTER:CreateCounter(0, 1, 0.25, function() ended = ended + 1 end)
        c:SetLoop(true)
        c:Start()
        function update() c:Tick(); debugLog(n(c.Value) .. "/" .. ended) end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    world.set_time(0, 0.5); // 2 units: two complete loops, the value wraps to 0
    s.borrow_mut().draw_frame();
    world.set_time(500, 0.125);
    s.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["0/2", "0.5/2"]);
}

#[test]
fn counter_bounce_reflects_and_swaps_the_ends_like_csharp() {
    let tree = Tree::new("counter_bounce");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        local ended = 0
        c = COUNTER:CreateCounter(0, 1, 0.25, function() ended = ended + 1 end)
        c:SetBounce(true)
        c:Start()
        function update()
            c:Tick()
            debugLog(n(c.Value) .. "/" .. n(c.Begin) .. "/" .. n(c.End) .. "/" .. ended)
        end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    // 0.375 / 0.25 = 1.5 units per tick, all exactly representable as f32 seconds
    for (ms, dt) in [(0, 0.375), (375, 0.375), (750, 0.375), (1125, 0.375)] {
        world.set_time(ms, dt);
        s.borrow_mut().draw_frame();
    }
    assert!(!s.borrow().is_crashed(), "{:?}", world.drain_notices());
    // DoBounce reflects the overshoot, flips the interval; FixIntegrity then swaps Begin/End
    assert_eq!(
        logs(&world),
        vec!["0.5/0/1/1", "1/1/0/2", "0.5/1/0/2", "0/0/1/4"]
    );
}

#[test]
fn counter_easing_matches_heasing_methods() {
    let mut script = String::from(N);
    script.push_str(
        r#"
        local c = COUNTER:CreateCounter(0, 1, 1)
        local function value(kind, curve, x)
            c:SetEasing(kind, curve)
            c.Value = x
            return n(c.Value)
        end
        debugLog(value("OUT", "QUAD", 0.5))
        debugLog(value("IN", "SINE", 0.5))
        debugLog(value("INOUT", "CUBIC", 0.25))
        debugLog(value("OUTIN", "QUAD", 0.34))
        debugLog(value("IN", "BOUNCE", 0.5))
        debugLog(value("OUT", "ELASTIC", 0.5))
        debugLog(value("IN", "BACK", 0.5))
        debugLog(value("out", "circ", 0.5))
        debugLog(value("0", "1", 0.25))
        debugLog(value("NOPE", "QUAD", 0.25))      -- the unknown type keeps the previous 0 = IN
        debugLog(value("OUTIN", "NOPE", 0.25))     -- the unknown curve keeps QUAD
        c:ClearEasing()
        debugLog(n(c.Value))
        "#,
    );
    let lines = run("counter_ease", &script);
    assert_eq!(lines.len(), 12, "{lines:?}");
    assert_line(&lines[0], &[0.75]);
    assert_line(&lines[1], &[0.2928932188134524]);
    assert_line(&lines[2], &[0.0625]);
    assert_line(&lines[3], &[-0.37119999999999975]);
    assert_line(&lines[4], &[2.640625]);
    assert_line(&lines[5], &[1.015625]);
    assert_line(&lines[6], &[-0.0875]);
    // OUT CIRC at 0.5: sqrt(1 - 0.5^2) = 0.8660254037844386
    assert_line(&lines[7], &[0.8660254037844386]);
    // numeric names: 0 = IN, 1 = SINE at 0.25
    assert_line(&lines[8], &[0.07612046748871326]);
    // type "NOPE" leaves IN, curve QUAD -> 0.0625
    assert_line(&lines[9], &[0.0625]);
    // type OUTIN with the retained QUAD at 0.25 -> -0.625
    assert_line(&lines[10], &[-0.625]);
    // raw value after ClearEasing
    assert_line(&lines[11], &[0.25]);
}

#[test]
fn counter_duration_empty_and_sign_fix_up() {
    let tree = Tree::new("counter_duration");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        local a = COUNTER:CreateCounterDuration(0, 1, 2)
        local b = COUNTER:CreateCounterDuration(1, 0, 2)
        local z = COUNTER:CreateCounterDuration(0, 0, 2)   -- begin == end: empty
        local bad = COUNTER:CreateCounterDuration(0, 1, 0) -- seconds <= 0: empty
        debugLog(n(a.Interval) .. "," .. n(b.Interval) .. "," .. n(z.Begin) .. "," .. n(bad.Interval))
        a:Start()
        function update() a:Tick(); debugLog(n(a.Value)) end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    world.set_time(0, 0.25);
    s.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["2,-2,0,0", "0.125"]);
}

#[test]
fn counter_sign_mismatch_swaps_the_ends_and_empty_counter_ends() {
    let tree = Tree::new("counter_sign");
    let world = tree.world();
    let mut script = String::from(N);
    script.push_str(
        r#"
        local c = COUNTER:CreateCounter(0, 1, -1)   -- interval sign does not match the direction
        local e = COUNTER:EmptyCounter()
        c:Start()
        e:Start()
        function update()
            c:Tick()
            debugLog(n(c.Begin) .. "," .. n(c.End) .. "," .. n(c.Value) .. "," .. tostring(c:GetLoop()) .. "," .. tostring(c:GetBounce()))
            e:Tick()
            debugLog(n(e.Value))
        end
        "#,
    );
    let s = stage(&tree, &world, "s", &script);
    world.set_time(0, 0.1);
    s.borrow_mut().draw_frame();
    // FixIntegrity swapped Begin/End, the value reached the (new) end and the counter stopped
    assert_eq!(logs(&world), vec!["1,0,0,false,false", "0"]);
    // stopped: a later tick changes nothing
    world.set_time(100, 0.1);
    s.borrow_mut().draw_frame();
    assert_eq!(logs(&world), vec!["1,0,0,false,false", "0"]);
}
