//! VECTOR / VECTOR2 / VECTOR3 / VECTOR4, MATRIX / MATRIX2 / MATRIX3 / MATRIX4, QUATERNION.
//!
//! C# source: `OpenTaiko/src/Lua/Classes/Math/*.cs` (registered in `CLuaScript.cs:437-446`).
//! Conventions kept from C#: indexed access is 1-based, arithmetic returns a new value, angles are
//! radians, `Unpack`/`RotateVec` return several Lua values, out-of-range `Get` returns 0.
//!
//! The C# classes declare no operators (NLua would reject `a + b` on them). This port adds the
//! uniform operators `+ - * /` (same-typed operands are component-wise, a number scales), unary
//! `-`, `==` (component-wise) and `tostring` ("(X, Y)", the C# `ToString`). They only add reach:
//! every method keeps its C# behaviour.

use mlua::{Lua, MetaMethod, Result, UserData, UserDataFields, UserDataMethods, Value};

use crate::ctx::Ctx;

/// A mismatched operand (C# would raise a `NullReferenceException`/cast error here).
fn type_error(name: &str) -> mlua::Error {
    mlua::Error::RuntimeError(format!("{name}: expected a value of the same type"))
}

/// A Lua number, integer or float.
fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(i) => Some(*i as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

fn make<T: UserData + Send + Sync + 'static>(lua: &Lua, data: T) -> Result<Value> {
    Ok(Value::UserData(lua.create_userdata(data)?))
}

fn text(lua: &Lua, value: String) -> Result<Value> {
    Ok(Value::String(lua.create_string(value)?))
}

/// C# `double.ToString()` uses the invariant short round-trip form, like Rust's `Display`.
fn tuple(values: &[f64]) -> String {
    let parts: Vec<String> = values.iter().map(|v| v.to_string()).collect();
    format!("({})", parts.join(", "))
}

// ---------------------------------------------------------------------------------------------
// VECTOR2 (`LuaVector2`)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVector2 {
    pub x: f64,
    pub y: f64,
}

impl LuaVector2 {
    pub fn new(x: f64, y: f64) -> LuaVector2 {
        LuaVector2 { x, y }
    }
    fn from_value(value: &Value) -> Option<LuaVector2> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaVector2>().ok().map(|v| *v),
            _ => None,
        }
    }
}

/// CONTRACT (used by THEME and others; this module keeps the signature): the Lua `Vector2` object
/// `VECTOR2:CreateVector2` returns — fields `X`/`Y` read and write, methods and operators included.
pub fn new_vector2(lua: &Lua, x: f64, y: f64) -> Result<Value> {
    make(lua, LuaVector2::new(x, y))
}

impl UserData for LuaVector2 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f64| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f64| {
            this.y = v;
            Ok(())
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Add", |lua, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(lua, LuaVector2::new(this.x + o.x, this.y + o.y))
        });
        methods.add_method("Sub", |lua, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(lua, LuaVector2::new(this.x - o.x, this.y - o.y))
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(lua, LuaVector2::new(this.x * o.x, this.y * o.y))
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(lua, LuaVector2::new(this.x * s, this.y * s))
        });
        methods.add_method("Negate", |lua, this, ()| {
            make(lua, LuaVector2::new(-this.x, -this.y))
        });
        methods.add_method("Dot", |_, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            Ok(this.x * o.x + this.y * o.y)
        });
        methods.add_method("Cross", |_, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            Ok(this.x * o.y - this.y * o.x)
        });
        methods.add_method("Length", |_, this, ()| {
            Ok((this.x * this.x + this.y * this.y).sqrt())
        });
        methods.add_method("LengthSq", |_, this, ()| {
            Ok(this.x * this.x + this.y * this.y)
        });
        methods.add_method("Distance", |_, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            let (dx, dy) = (this.x - o.x, this.y - o.y);
            Ok((dx * dx + dy * dy).sqrt())
        });
        methods.add_method("Normalized", |lua, this, ()| {
            let l = (this.x * this.x + this.y * this.y).sqrt();
            if l < 1e-12 {
                make(lua, LuaVector2::new(0.0, 0.0))
            } else {
                make(lua, LuaVector2::new(this.x / l, this.y / l))
            }
        });
        methods.add_method("Lerp", |lua, this, (o, t): (Value, f64)| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(
                lua,
                LuaVector2::new(this.x + (o.x - this.x) * t, this.y + (o.y - this.y) * t),
            )
        });
        methods.add_method("Rotate", |lua, this, radians: f64| {
            let (c, s) = (radians.cos(), radians.sin());
            make(
                lua,
                LuaVector2::new(this.x * c - this.y * s, this.x * s + this.y * c),
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));
        methods.add_method_mut("Set", |_, this, (x, y): (f64, f64)| {
            this.x = x;
            this.y = y;
            Ok(())
        });
        methods.add_method("Unpack", |_, this, ()| Ok((this.x, this.y)));
        methods.add_method("ToString", |_, this, ()| Ok(tuple(&[this.x, this.y])));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(lua, LuaVector2::new(this.x + o.x, this.y + o.y))
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaVector2::from_value(&o).ok_or_else(|| type_error("VECTOR2"))?;
            make(lua, LuaVector2::new(this.x - o.x, this.y - o.y))
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaVector2::from_value(&o) {
                Some(o) => make(lua, LuaVector2::new(this.x * o.x, this.y * o.y)),
                None => match number(&o) {
                    Some(s) => make(lua, LuaVector2::new(this.x * s, this.y * s)),
                    None => Err(type_error("VECTOR2")),
                },
            },
        );
        methods.add_meta_method(
            MetaMethod::Div,
            |lua, this, o: Value| match LuaVector2::from_value(&o) {
                Some(o) => make(lua, LuaVector2::new(this.x / o.x, this.y / o.y)),
                None => match number(&o) {
                    Some(s) => make(lua, LuaVector2::new(this.x / s, this.y / s)),
                    None => Err(type_error("VECTOR2")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(lua, LuaVector2::new(-this.x, -this.y))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaVector2::from_value(&o).is_some_and(|o| this.x == o.x && this.y == o.y))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&[this.x, this.y]))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// VECTOR3 (`LuaVector3`)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl LuaVector3 {
    pub fn new(x: f64, y: f64, z: f64) -> LuaVector3 {
        LuaVector3 { x, y, z }
    }
    fn from_value(value: &Value) -> Option<LuaVector3> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaVector3>().ok().map(|v| *v),
            _ => None,
        }
    }
    fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y + self.z * self.z).sqrt()
    }
}

impl UserData for LuaVector3 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f64| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f64| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_set("Z", |_, this, v: f64| {
            this.z = v;
            Ok(())
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Add", |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(this.x + o.x, this.y + o.y, this.z + o.z),
            )
        });
        methods.add_method("Sub", |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(this.x - o.x, this.y - o.y, this.z - o.z),
            )
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(this.x * o.x, this.y * o.y, this.z * o.z),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(lua, LuaVector3::new(this.x * s, this.y * s, this.z * s))
        });
        methods.add_method("Negate", |lua, this, ()| {
            make(lua, LuaVector3::new(-this.x, -this.y, -this.z))
        });
        methods.add_method("Dot", |_, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            Ok(this.x * o.x + this.y * o.y + this.z * o.z)
        });
        methods.add_method("Cross", |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(
                    this.y * o.z - this.z * o.y,
                    this.z * o.x - this.x * o.z,
                    this.x * o.y - this.y * o.x,
                ),
            )
        });
        methods.add_method("Length", |_, this, ()| Ok(this.length()));
        methods.add_method("LengthSq", |_, this, ()| {
            Ok(this.x * this.x + this.y * this.y + this.z * this.z)
        });
        methods.add_method("Distance", |_, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            let (dx, dy, dz) = (this.x - o.x, this.y - o.y, this.z - o.z);
            Ok((dx * dx + dy * dy + dz * dz).sqrt())
        });
        methods.add_method("Normalized", |lua, this, ()| {
            let l = this.length();
            if l < 1e-12 {
                make(lua, LuaVector3::new(0.0, 0.0, 0.0))
            } else {
                make(lua, LuaVector3::new(this.x / l, this.y / l, this.z / l))
            }
        });
        methods.add_method("Lerp", |lua, this, (o, t): (Value, f64)| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(
                    this.x + (o.x - this.x) * t,
                    this.y + (o.y - this.y) * t,
                    this.z + (o.z - this.z) * t,
                ),
            )
        });
        methods.add_method("Reflect", |lua, this, n: Value| {
            let n = LuaVector3::from_value(&n).ok_or_else(|| type_error("VECTOR3"))?;
            let d = 2.0 * (this.x * n.x + this.y * n.y + this.z * n.z);
            make(
                lua,
                LuaVector3::new(this.x - d * n.x, this.y - d * n.y, this.z - d * n.z),
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));
        methods.add_method_mut("Set", |_, this, (x, y, z): (f64, f64, f64)| {
            this.x = x;
            this.y = y;
            this.z = z;
            Ok(())
        });
        methods.add_method("Unpack", |_, this, ()| Ok((this.x, this.y, this.z)));
        methods.add_method("ToString", |_, this, ()| {
            Ok(tuple(&[this.x, this.y, this.z]))
        });

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(this.x + o.x, this.y + o.y, this.z + o.z),
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaVector3::from_value(&o).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(this.x - o.x, this.y - o.y, this.z - o.z),
            )
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaVector3::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaVector3::new(this.x * o.x, this.y * o.y, this.z * o.z),
                ),
                None => match number(&o) {
                    Some(s) => make(lua, LuaVector3::new(this.x * s, this.y * s, this.z * s)),
                    None => Err(type_error("VECTOR3")),
                },
            },
        );
        methods.add_meta_method(
            MetaMethod::Div,
            |lua, this, o: Value| match LuaVector3::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaVector3::new(this.x / o.x, this.y / o.y, this.z / o.z),
                ),
                None => match number(&o) {
                    Some(s) => make(lua, LuaVector3::new(this.x / s, this.y / s, this.z / s)),
                    None => Err(type_error("VECTOR3")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(lua, LuaVector3::new(-this.x, -this.y, -this.z))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaVector3::from_value(&o)
                .is_some_and(|o| this.x == o.x && this.y == o.y && this.z == o.z))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&[this.x, this.y, this.z]))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// VECTOR4 (`LuaVector4`)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LuaVector4 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl LuaVector4 {
    pub fn new(x: f64, y: f64, z: f64, w: f64) -> LuaVector4 {
        LuaVector4 { x, y, z, w }
    }
    fn from_value(value: &Value) -> Option<LuaVector4> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaVector4>().ok().map(|v| *v),
            _ => None,
        }
    }
    fn length_sq(self) -> f64 {
        self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w
    }
}

impl UserData for LuaVector4 {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f64| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f64| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_set("Z", |_, this, v: f64| {
            this.z = v;
            Ok(())
        });
        fields.add_field_method_get("W", |_, this| Ok(this.w));
        fields.add_field_method_set("W", |_, this, v: f64| {
            this.w = v;
            Ok(())
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Add", |lua, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(this.x + o.x, this.y + o.y, this.z + o.z, this.w + o.w),
            )
        });
        methods.add_method("Sub", |lua, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(this.x - o.x, this.y - o.y, this.z - o.z, this.w - o.w),
            )
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(this.x * o.x, this.y * o.y, this.z * o.z, this.w * o.w),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(
                lua,
                LuaVector4::new(this.x * s, this.y * s, this.z * s, this.w * s),
            )
        });
        methods.add_method("Negate", |lua, this, ()| {
            make(lua, LuaVector4::new(-this.x, -this.y, -this.z, -this.w))
        });
        methods.add_method("Dot", |_, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            Ok(this.x * o.x + this.y * o.y + this.z * o.z + this.w * o.w)
        });
        methods.add_method("Length", |_, this, ()| Ok(this.length_sq().sqrt()));
        methods.add_method("LengthSq", |_, this, ()| Ok(this.length_sq()));
        methods.add_method("Distance", |_, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            let (dx, dy, dz, dw) = (this.x - o.x, this.y - o.y, this.z - o.z, this.w - o.w);
            Ok((dx * dx + dy * dy + dz * dz + dw * dw).sqrt())
        });
        methods.add_method("Normalized", |lua, this, ()| {
            let l = this.length_sq().sqrt();
            if l < 1e-12 {
                make(lua, LuaVector4::new(0.0, 0.0, 0.0, 0.0))
            } else {
                make(
                    lua,
                    LuaVector4::new(this.x / l, this.y / l, this.z / l, this.w / l),
                )
            }
        });
        methods.add_method("Lerp", |lua, this, (o, t): (Value, f64)| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(
                    this.x + (o.x - this.x) * t,
                    this.y + (o.y - this.y) * t,
                    this.z + (o.z - this.z) * t,
                    this.w + (o.w - this.w) * t,
                ),
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));
        methods.add_method_mut("Set", |_, this, (x, y, z, w): (f64, f64, f64, f64)| {
            this.x = x;
            this.y = y;
            this.z = z;
            this.w = w;
            Ok(())
        });
        methods.add_method("Unpack", |_, this, ()| Ok((this.x, this.y, this.z, this.w)));
        methods.add_method("ToString", |_, this, ()| {
            Ok(tuple(&[this.x, this.y, this.z, this.w]))
        });

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(this.x + o.x, this.y + o.y, this.z + o.z, this.w + o.w),
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaVector4::from_value(&o).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(this.x - o.x, this.y - o.y, this.z - o.z, this.w - o.w),
            )
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaVector4::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaVector4::new(this.x * o.x, this.y * o.y, this.z * o.z, this.w * o.w),
                ),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaVector4::new(this.x * s, this.y * s, this.z * s, this.w * s),
                    ),
                    None => Err(type_error("VECTOR4")),
                },
            },
        );
        methods.add_meta_method(
            MetaMethod::Div,
            |lua, this, o: Value| match LuaVector4::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaVector4::new(this.x / o.x, this.y / o.y, this.z / o.z, this.w / o.w),
                ),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaVector4::new(this.x / s, this.y / s, this.z / s, this.w / s),
                    ),
                    None => Err(type_error("VECTOR4")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(lua, LuaVector4::new(-this.x, -this.y, -this.z, -this.w))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaVector4::from_value(&o)
                .is_some_and(|o| this.x == o.x && this.y == o.y && this.z == o.z && this.w == o.w))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&[this.x, this.y, this.z, this.w]))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// VECTOR (`LuaVector`): arbitrary length, 1-indexed components
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LuaVector {
    pub v: Vec<f64>,
}

impl LuaVector {
    fn from_value(value: &Value) -> Option<LuaVector> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaVector>().ok().map(|v| v.clone()),
            _ => None,
        }
    }
    fn length(&self) -> f64 {
        self.v.iter().map(|x| x * x).sum::<f64>().sqrt()
    }
}

/// Component-wise `f` of two vectors; a size mismatch gives a zero-length vector (`LuaVector.Add`
/// and friends). Parses `o` itself so the callers keep their C# signatures.
fn vector_binary(lua: &Lua, this: &LuaVector, o: Value, f: fn(f64, f64) -> f64) -> Result<Value> {
    let o = LuaVector::from_value(&o).ok_or_else(|| type_error("VECTOR"))?;
    if o.v.len() != this.v.len() {
        return make(lua, LuaVector::default());
    }
    make(
        lua,
        LuaVector {
            v: this.v.iter().zip(&o.v).map(|(a, b)| f(*a, *b)).collect(),
        },
    )
}

impl UserData for LuaVector {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // `V` is the C# `double[]`; it is exposed as a 0-based table copy (how NLua shows arrays).
        fields.add_field_method_get("V", |lua, this| {
            let table = lua.create_table()?;
            for (i, value) in this.v.iter().enumerate() {
                table.set(i, *value)?;
            }
            Ok(table)
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Size", |_, this, ()| Ok(this.v.len() as i64));
        methods.add_method("Get", |_, this, i: i64| {
            Ok(if i >= 1 && i as usize <= this.v.len() {
                this.v[i as usize - 1]
            } else {
                0.0
            })
        });
        methods.add_method_mut("Set", |_, this, (i, value): (i64, f64)| {
            if i >= 1 && i as usize <= this.v.len() {
                this.v[i as usize - 1] = value;
            }
            Ok(())
        });
        methods.add_method("Add", |lua, this, o: Value| {
            vector_binary(lua, this, o, |a, b| a + b)
        });
        methods.add_method("Sub", |lua, this, o: Value| {
            vector_binary(lua, this, o, |a, b| a - b)
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            vector_binary(lua, this, o, |a, b| a * b)
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(
                lua,
                LuaVector {
                    v: this.v.iter().map(|x| x * s).collect(),
                },
            )
        });
        methods.add_method("Dot", |_, this, o: Value| {
            let o = LuaVector::from_value(&o).ok_or_else(|| type_error("VECTOR"))?;
            if o.v.len() != this.v.len() {
                return Ok(0.0);
            }
            Ok(this.v.iter().zip(&o.v).map(|(a, b)| a * b).sum())
        });
        methods.add_method("Length", |_, this, ()| Ok(this.length()));
        methods.add_method("LengthSq", |_, this, ()| {
            Ok(this.v.iter().map(|x| x * x).sum::<f64>())
        });
        methods.add_method("Distance", |_, this, o: Value| {
            let o = LuaVector::from_value(&o).ok_or_else(|| type_error("VECTOR"))?;
            if o.v.len() != this.v.len() {
                return Ok(0.0);
            }
            Ok(this
                .v
                .iter()
                .zip(&o.v)
                .map(|(a, b)| (a - b) * (a - b))
                .sum::<f64>()
                .sqrt())
        });
        methods.add_method("Normalized", |lua, this, ()| {
            let l = this.length();
            if l < 1e-12 {
                return make(
                    lua,
                    LuaVector {
                        v: vec![0.0; this.v.len()],
                    },
                );
            }
            make(
                lua,
                LuaVector {
                    v: this.v.iter().map(|x| x / l).collect(),
                },
            )
        });
        methods.add_method("Lerp", |lua, this, (o, t): (Value, f64)| {
            let o = LuaVector::from_value(&o).ok_or_else(|| type_error("VECTOR"))?;
            if o.v.len() != this.v.len() {
                return make(lua, LuaVector::default());
            }
            make(
                lua,
                LuaVector {
                    v: this
                        .v
                        .iter()
                        .zip(&o.v)
                        .map(|(a, b)| a + (b - a) * t)
                        .collect(),
                },
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, this.clone()));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            vector_binary(lua, this, o, |a, b| a + b)
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            vector_binary(lua, this, o, |a, b| a - b)
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaVector::from_value(&o) {
                Some(_) => vector_binary(lua, this, o, |a, b| a * b),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaVector {
                            v: this.v.iter().map(|x| x * s).collect(),
                        },
                    ),
                    None => Err(type_error("VECTOR")),
                },
            },
        );
        methods.add_meta_method(
            MetaMethod::Div,
            |lua, this, o: Value| match LuaVector::from_value(&o) {
                Some(_) => vector_binary(lua, this, o, |a, b| a / b),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaVector {
                            v: this.v.iter().map(|x| x / s).collect(),
                        },
                    ),
                    None => Err(type_error("VECTOR")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(
                lua,
                LuaVector {
                    v: this.v.iter().map(|x| -x).collect(),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaVector::from_value(&o).is_some_and(|o| this.v == o.v))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&this.v))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// MATRIX (`LuaMatrix`): arbitrary rows×cols, row-major, 1-indexed
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LuaMatrix {
    pub rows: usize,
    pub cols: usize,
    pub m: Vec<f64>,
}

impl LuaMatrix {
    fn new(rows: i64, cols: i64) -> LuaMatrix {
        let rows = rows.max(0) as usize;
        let cols = cols.max(0) as usize;
        LuaMatrix {
            rows,
            cols,
            m: vec![0.0; rows * cols],
        }
    }
    fn from_value(value: &Value) -> Option<LuaMatrix> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaMatrix>().ok().map(|m| m.clone()),
            _ => None,
        }
    }
    fn get(&self, r: i64, c: i64) -> f64 {
        if r >= 1 && r as usize <= self.rows && c >= 1 && c as usize <= self.cols {
            self.m[(r as usize - 1) * self.cols + (c as usize - 1)]
        } else {
            0.0
        }
    }
    fn set(&mut self, r: i64, c: i64, v: f64) {
        if r >= 1 && r as usize <= self.rows && c >= 1 && c as usize <= self.cols {
            self.m[(r as usize - 1) * self.cols + (c as usize - 1)] = v;
        }
    }
    /// `Add`/`Sub`; a dimension mismatch gives an empty 0×0 matrix (`LuaMatrix.cs:26-37`).
    fn combined(a: &LuaMatrix, b: Option<LuaMatrix>, sign: f64) -> LuaMatrix {
        match b {
            Some(b) if b.rows == a.rows && b.cols == a.cols => LuaMatrix {
                rows: a.rows,
                cols: a.cols,
                m: a.m.iter().zip(&b.m).map(|(x, y)| x + sign * y).collect(),
            },
            _ => LuaMatrix::default(),
        }
    }
    fn scaled(a: &LuaMatrix, s: f64) -> LuaMatrix {
        LuaMatrix {
            rows: a.rows,
            cols: a.cols,
            m: a.m.iter().map(|x| x * s).collect(),
        }
    }
    /// `Mul`; an incompatible shape gives an empty matrix (`LuaMatrix.cs:43-53`).
    fn multiplied(a: &LuaMatrix, b: Option<LuaMatrix>) -> LuaMatrix {
        let Some(b) = b.filter(|b| a.cols == b.rows) else {
            return LuaMatrix::default();
        };
        let mut r = vec![0.0; a.rows * b.cols];
        for i in 0..a.rows {
            for j in 0..b.cols {
                let mut sum = 0.0;
                for k in 0..a.cols {
                    sum += a.m[i * a.cols + k] * b.m[k * b.cols + j];
                }
                r[i * b.cols + j] = sum;
            }
        }
        LuaMatrix {
            rows: a.rows,
            cols: b.cols,
            m: r,
        }
    }
    /// `MulVec`; a size mismatch gives a zero-length vector.
    fn multiplied_vec(a: &LuaMatrix, v: Option<LuaVector>) -> LuaVector {
        let Some(v) = v.filter(|v| v.v.len() == a.cols) else {
            return LuaVector::default();
        };
        let mut out = vec![0.0; a.rows];
        for (i, slot) in out.iter_mut().enumerate() {
            let mut sum = 0.0;
            for k in 0..a.cols {
                sum += a.m[i * a.cols + k] * v.v[k];
            }
            *slot = sum;
        }
        LuaVector { v: out }
    }
    fn transposed(a: &LuaMatrix) -> LuaMatrix {
        let mut r = vec![0.0; a.m.len()];
        for i in 0..a.rows {
            for j in 0..a.cols {
                r[j * a.rows + i] = a.m[i * a.cols + j];
            }
        }
        LuaMatrix {
            rows: a.cols,
            cols: a.rows,
            m: r,
        }
    }
}

impl UserData for LuaMatrix {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("Rows", |_, this| Ok(this.rows as i64));
        fields.add_field_method_get("Cols", |_, this| Ok(this.cols as i64));
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("RowCount", |_, this, ()| Ok(this.rows as i64));
        methods.add_method("ColCount", |_, this, ()| Ok(this.cols as i64));
        methods.add_method("Get", |_, this, (r, c): (i64, i64)| Ok(this.get(r, c)));
        methods.add_method_mut("Set", |_, this, (r, c, v): (i64, i64, f64)| {
            this.set(r, c, v);
            Ok(())
        });
        methods.add_method("Add", |lua, this, o: Value| {
            make(
                lua,
                LuaMatrix::combined(this, LuaMatrix::from_value(&o), 1.0),
            )
        });
        methods.add_method("Sub", |lua, this, o: Value| {
            make(
                lua,
                LuaMatrix::combined(this, LuaMatrix::from_value(&o), -1.0),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(lua, LuaMatrix::scaled(this, s))
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            make(lua, LuaMatrix::multiplied(this, LuaMatrix::from_value(&o)))
        });
        methods.add_method("MulVec", |lua, this, v: Value| {
            make(
                lua,
                LuaMatrix::multiplied_vec(this, LuaVector::from_value(&v)),
            )
        });
        methods.add_method("Transpose", |lua, this, ()| {
            make(lua, LuaMatrix::transposed(this))
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, this.clone()));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            make(
                lua,
                LuaMatrix::combined(this, LuaMatrix::from_value(&o), 1.0),
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            make(
                lua,
                LuaMatrix::combined(this, LuaMatrix::from_value(&o), -1.0),
            )
        });
        methods.add_meta_method(MetaMethod::Mul, |lua, this, o: Value| {
            if LuaMatrix::from_value(&o).is_some() {
                return make(lua, LuaMatrix::multiplied(this, LuaMatrix::from_value(&o)));
            }
            match number(&o) {
                Some(s) => make(lua, LuaMatrix::scaled(this, s)),
                None => Err(type_error("MATRIX")),
            }
        });
        methods.add_meta_method(MetaMethod::Div, |lua, this, s: f64| {
            make(lua, LuaMatrix::scaled(this, 1.0 / s))
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(lua, LuaMatrix::scaled(this, -1.0))
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaMatrix::from_value(&o)
                .is_some_and(|o| this.rows == o.rows && this.cols == o.cols && this.m == o.m))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            let mut out = String::from("[");
            for r in 1..=this.rows {
                out.push('[');
                for c in 1..=this.cols {
                    if c > 1 {
                        out.push_str(", ");
                    }
                    out.push_str(&this.get(r as i64, c as i64).to_string());
                }
                out.push(']');
            }
            out.push(']');
            text(lua, out)
        });
    }
}

// ---------------------------------------------------------------------------------------------
// MATRIX2 / MATRIX3 / MATRIX4 (`LuaMatrix2/3/4`): fixed sizes, row-major, 1-indexed
//
// C# does not bound-check Get/Set here (an out-of-range index throws). This port returns 0 and
// ignores the write instead, so a bad index cannot abort the stage.
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuaMatrix2 {
    pub m: [f64; 4],
}

impl Default for LuaMatrix2 {
    fn default() -> LuaMatrix2 {
        LuaMatrix2 { m: [0.0; 4] }
    }
}

impl LuaMatrix2 {
    fn from_value(value: &Value) -> Option<LuaMatrix2> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaMatrix2>().ok().map(|m| *m),
            _ => None,
        }
    }
    fn index(r: i64, c: i64) -> Option<usize> {
        (1..=2).contains(&r).then_some(())?;
        (1..=2).contains(&c).then_some(())?;
        Some((r as usize - 1) * 2 + (c as usize - 1))
    }
}

impl UserData for LuaMatrix2 {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Get", |_, this, (r, c): (i64, i64)| {
            Ok(LuaMatrix2::index(r, c).map(|i| this.m[i]).unwrap_or(0.0))
        });
        methods.add_method_mut("Set", |_, this, (r, c, v): (i64, i64, f64)| {
            if let Some(i) = LuaMatrix2::index(r, c) {
                this.m[i] = v;
            }
            Ok(())
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaMatrix2::from_value(&o).ok_or_else(|| type_error("MATRIX2"))?;
            make(
                lua,
                LuaMatrix2 {
                    m: [
                        this.m[0] * o.m[0] + this.m[1] * o.m[2],
                        this.m[0] * o.m[1] + this.m[1] * o.m[3],
                        this.m[2] * o.m[0] + this.m[3] * o.m[2],
                        this.m[2] * o.m[1] + this.m[3] * o.m[3],
                    ],
                },
            )
        });
        methods.add_method("MulVec", |lua, this, v: Value| {
            let v = LuaVector2::from_value(&v).ok_or_else(|| type_error("VECTOR2"))?;
            make(
                lua,
                LuaVector2::new(
                    this.m[0] * v.x + this.m[1] * v.y,
                    this.m[2] * v.x + this.m[3] * v.y,
                ),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix2 {
                    m: this.m.map(|a| a * s),
                },
            )
        });
        methods.add_method("Transpose", |lua, this, ()| {
            make(
                lua,
                LuaMatrix2 {
                    m: [this.m[0], this.m[2], this.m[1], this.m[3]],
                },
            )
        });
        methods.add_method("Determinant", |_, this, ()| {
            Ok(this.m[0] * this.m[3] - this.m[1] * this.m[2])
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaMatrix2::from_value(&o).ok_or_else(|| type_error("MATRIX2"))?;
            make(
                lua,
                LuaMatrix2 {
                    m: std::array::from_fn(|i| this.m[i] + o.m[i]),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaMatrix2::from_value(&o).ok_or_else(|| type_error("MATRIX2"))?;
            make(
                lua,
                LuaMatrix2 {
                    m: std::array::from_fn(|i| this.m[i] - o.m[i]),
                },
            )
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaMatrix2::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaMatrix2 {
                        m: [
                            this.m[0] * o.m[0] + this.m[1] * o.m[2],
                            this.m[0] * o.m[1] + this.m[1] * o.m[3],
                            this.m[2] * o.m[0] + this.m[3] * o.m[2],
                            this.m[2] * o.m[1] + this.m[3] * o.m[3],
                        ],
                    },
                ),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaMatrix2 {
                            m: this.m.map(|a| a * s),
                        },
                    ),
                    None => Err(type_error("MATRIX2")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Div, |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix2 {
                    m: this.m.map(|a| a / s),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(
                lua,
                LuaMatrix2 {
                    m: this.m.map(|a| -a),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaMatrix2::from_value(&o).is_some_and(|o| this.m == o.m))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&this.m))
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuaMatrix3 {
    pub m: [f64; 9],
}

impl Default for LuaMatrix3 {
    fn default() -> LuaMatrix3 {
        LuaMatrix3 { m: [0.0; 9] }
    }
}

impl LuaMatrix3 {
    fn from_value(value: &Value) -> Option<LuaMatrix3> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaMatrix3>().ok().map(|m| *m),
            _ => None,
        }
    }
    fn index(r: i64, c: i64) -> Option<usize> {
        (1..=3).contains(&r).then_some(())?;
        (1..=3).contains(&c).then_some(())?;
        Some((r as usize - 1) * 3 + (c as usize - 1))
    }
    fn mul(a: &LuaMatrix3, b: &LuaMatrix3) -> LuaMatrix3 {
        let mut r = [0.0; 9];
        for i in 0..3 {
            for j in 0..3 {
                let mut sum = 0.0;
                for k in 0..3 {
                    sum += a.m[i * 3 + k] * b.m[k * 3 + j];
                }
                r[i * 3 + j] = sum;
            }
        }
        LuaMatrix3 { m: r }
    }
}

impl UserData for LuaMatrix3 {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Get", |_, this, (r, c): (i64, i64)| {
            Ok(LuaMatrix3::index(r, c).map(|i| this.m[i]).unwrap_or(0.0))
        });
        methods.add_method_mut("Set", |_, this, (r, c, v): (i64, i64, f64)| {
            if let Some(i) = LuaMatrix3::index(r, c) {
                this.m[i] = v;
            }
            Ok(())
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaMatrix3::from_value(&o).ok_or_else(|| type_error("MATRIX3"))?;
            make(lua, LuaMatrix3::mul(this, &o))
        });
        methods.add_method("MulVec", |lua, this, v: Value| {
            let v = LuaVector3::from_value(&v).ok_or_else(|| type_error("VECTOR3"))?;
            make(
                lua,
                LuaVector3::new(
                    this.m[0] * v.x + this.m[1] * v.y + this.m[2] * v.z,
                    this.m[3] * v.x + this.m[4] * v.y + this.m[5] * v.z,
                    this.m[6] * v.x + this.m[7] * v.y + this.m[8] * v.z,
                ),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix3 {
                    m: this.m.map(|a| a * s),
                },
            )
        });
        methods.add_method("Transpose", |lua, this, ()| {
            let mut r = [0.0; 9];
            for i in 0..3 {
                for j in 0..3 {
                    r[j * 3 + i] = this.m[i * 3 + j];
                }
            }
            make(lua, LuaMatrix3 { m: r })
        });
        methods.add_method("Determinant", |_, this, ()| {
            let m = this.m;
            Ok(
                m[0] * (m[4] * m[8] - m[5] * m[7]) - m[1] * (m[3] * m[8] - m[5] * m[6])
                    + m[2] * (m[3] * m[7] - m[4] * m[6]),
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaMatrix3::from_value(&o).ok_or_else(|| type_error("MATRIX3"))?;
            make(
                lua,
                LuaMatrix3 {
                    m: std::array::from_fn(|i| this.m[i] + o.m[i]),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaMatrix3::from_value(&o).ok_or_else(|| type_error("MATRIX3"))?;
            make(
                lua,
                LuaMatrix3 {
                    m: std::array::from_fn(|i| this.m[i] - o.m[i]),
                },
            )
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaMatrix3::from_value(&o) {
                Some(o) => make(lua, LuaMatrix3::mul(this, &o)),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaMatrix3 {
                            m: this.m.map(|a| a * s),
                        },
                    ),
                    None => Err(type_error("MATRIX3")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Div, |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix3 {
                    m: this.m.map(|a| a / s),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(
                lua,
                LuaMatrix3 {
                    m: this.m.map(|a| -a),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaMatrix3::from_value(&o).is_some_and(|o| this.m == o.m))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&this.m))
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuaMatrix4 {
    pub m: [f64; 16],
}

impl Default for LuaMatrix4 {
    fn default() -> LuaMatrix4 {
        LuaMatrix4 { m: [0.0; 16] }
    }
}

impl LuaMatrix4 {
    fn from_value(value: &Value) -> Option<LuaMatrix4> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaMatrix4>().ok().map(|m| *m),
            _ => None,
        }
    }
    fn index(r: i64, c: i64) -> Option<usize> {
        (1..=4).contains(&r).then_some(())?;
        (1..=4).contains(&c).then_some(())?;
        Some((r as usize - 1) * 4 + (c as usize - 1))
    }
    fn mul(a: &LuaMatrix4, b: &LuaMatrix4) -> LuaMatrix4 {
        let mut r = [0.0; 16];
        for i in 0..4 {
            for j in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += a.m[i * 4 + k] * b.m[k * 4 + j];
                }
                r[i * 4 + j] = sum;
            }
        }
        LuaMatrix4 { m: r }
    }
}

impl UserData for LuaMatrix4 {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Get", |_, this, (r, c): (i64, i64)| {
            Ok(LuaMatrix4::index(r, c).map(|i| this.m[i]).unwrap_or(0.0))
        });
        methods.add_method_mut("Set", |_, this, (r, c, v): (i64, i64, f64)| {
            if let Some(i) = LuaMatrix4::index(r, c) {
                this.m[i] = v;
            }
            Ok(())
        });
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaMatrix4::from_value(&o).ok_or_else(|| type_error("MATRIX4"))?;
            make(lua, LuaMatrix4::mul(this, &o))
        });
        methods.add_method("MulVec", |lua, this, v: Value| {
            let v = LuaVector4::from_value(&v).ok_or_else(|| type_error("VECTOR4"))?;
            make(
                lua,
                LuaVector4::new(
                    this.m[0] * v.x + this.m[1] * v.y + this.m[2] * v.z + this.m[3] * v.w,
                    this.m[4] * v.x + this.m[5] * v.y + this.m[6] * v.z + this.m[7] * v.w,
                    this.m[8] * v.x + this.m[9] * v.y + this.m[10] * v.z + this.m[11] * v.w,
                    this.m[12] * v.x + this.m[13] * v.y + this.m[14] * v.z + this.m[15] * v.w,
                ),
            )
        });
        methods.add_method("Scale", |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix4 {
                    m: this.m.map(|a| a * s),
                },
            )
        });
        methods.add_method("Transpose", |lua, this, ()| {
            let mut r = [0.0; 16];
            for i in 0..4 {
                for j in 0..4 {
                    r[j * 4 + i] = this.m[i * 4 + j];
                }
            }
            make(lua, LuaMatrix4 { m: r })
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaMatrix4::from_value(&o).ok_or_else(|| type_error("MATRIX4"))?;
            make(
                lua,
                LuaMatrix4 {
                    m: std::array::from_fn(|i| this.m[i] + o.m[i]),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaMatrix4::from_value(&o).ok_or_else(|| type_error("MATRIX4"))?;
            make(
                lua,
                LuaMatrix4 {
                    m: std::array::from_fn(|i| this.m[i] - o.m[i]),
                },
            )
        });
        methods.add_meta_method(
            MetaMethod::Mul,
            |lua, this, o: Value| match LuaMatrix4::from_value(&o) {
                Some(o) => make(lua, LuaMatrix4::mul(this, &o)),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaMatrix4 {
                            m: this.m.map(|a| a * s),
                        },
                    ),
                    None => Err(type_error("MATRIX4")),
                },
            },
        );
        methods.add_meta_method(MetaMethod::Div, |lua, this, s: f64| {
            make(
                lua,
                LuaMatrix4 {
                    m: this.m.map(|a| a / s),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(
                lua,
                LuaMatrix4 {
                    m: this.m.map(|a| -a),
                },
            )
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaMatrix4::from_value(&o).is_some_and(|o| this.m == o.m))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&this.m))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// QUATERNION (`LuaQuaternion`)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LuaQuaternion {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Default for LuaQuaternion {
    fn default() -> LuaQuaternion {
        // (0, 0, 0, 1) is the identity (LuaQuaternion.cs:12)
        LuaQuaternion {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }
}

impl LuaQuaternion {
    fn from_value(value: &Value) -> Option<LuaQuaternion> {
        match value {
            Value::UserData(ud) => ud.borrow::<LuaQuaternion>().ok().map(|q| *q),
            _ => None,
        }
    }
    fn dot(self, o: LuaQuaternion) -> f64 {
        self.x * o.x + self.y * o.y + self.z * o.z + self.w * o.w
    }
    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
    /// `LuaQuaternion.Normalized`: a near-zero quaternion becomes the identity.
    fn normalized(self) -> LuaQuaternion {
        let l = self.length();
        if l < 1e-12 {
            LuaQuaternion::default()
        } else {
            LuaQuaternion {
                x: self.x / l,
                y: self.y / l,
                z: self.z / l,
                w: self.w / l,
            }
        }
    }
}

impl UserData for LuaQuaternion {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("X", |_, this| Ok(this.x));
        fields.add_field_method_set("X", |_, this, v: f64| {
            this.x = v;
            Ok(())
        });
        fields.add_field_method_get("Y", |_, this| Ok(this.y));
        fields.add_field_method_set("Y", |_, this, v: f64| {
            this.y = v;
            Ok(())
        });
        fields.add_field_method_get("Z", |_, this| Ok(this.z));
        fields.add_field_method_set("Z", |_, this, v: f64| {
            this.z = v;
            Ok(())
        });
        fields.add_field_method_get("W", |_, this| Ok(this.w));
        fields.add_field_method_set("W", |_, this, v: f64| {
            this.w = v;
            Ok(())
        });
    }
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("Mul", |lua, this, o: Value| {
            let o = LuaQuaternion::from_value(&o).ok_or_else(|| type_error("QUATERNION"))?;
            make(
                lua,
                LuaQuaternion {
                    x: this.w * o.x + this.x * o.w + this.y * o.z - this.z * o.y,
                    y: this.w * o.y - this.x * o.z + this.y * o.w + this.z * o.x,
                    z: this.w * o.z + this.x * o.y - this.y * o.x + this.z * o.w,
                    w: this.w * o.w - this.x * o.x - this.y * o.y - this.z * o.z,
                },
            )
        });
        methods.add_method("Dot", |_, this, o: Value| {
            let o = LuaQuaternion::from_value(&o).ok_or_else(|| type_error("QUATERNION"))?;
            Ok(this.dot(o))
        });
        methods.add_method("Length", |_, this, ()| Ok(this.length()));
        methods.add_method("Normalized", |lua, this, ()| make(lua, this.normalized()));
        methods.add_method("Conjugate", |lua, this, ()| {
            make(
                lua,
                LuaQuaternion {
                    x: -this.x,
                    y: -this.y,
                    z: -this.z,
                    w: this.w,
                },
            )
        });
        methods.add_method("RotateVec", |_, this, (vx, vy, vz): (f64, f64, f64)| {
            let tx = 2.0 * (this.y * vz - this.z * vy);
            let ty = 2.0 * (this.z * vx - this.x * vz);
            let tz = 2.0 * (this.x * vy - this.y * vx);
            Ok((
                vx + this.w * tx + (this.y * tz - this.z * ty),
                vy + this.w * ty + (this.z * tx - this.x * tz),
                vz + this.w * tz + (this.x * ty - this.y * tx),
            ))
        });
        methods.add_method("Slerp", |lua, this, (o, t): (Value, f64)| {
            let mut o = LuaQuaternion::from_value(&o).ok_or_else(|| type_error("QUATERNION"))?;
            let mut d = this.dot(o);
            if d < 0.0 {
                o = LuaQuaternion {
                    x: -o.x,
                    y: -o.y,
                    z: -o.z,
                    w: -o.w,
                };
                d = -d;
            }
            if d > 0.9995 {
                let lerped = LuaQuaternion {
                    x: this.x + (o.x - this.x) * t,
                    y: this.y + (o.y - this.y) * t,
                    z: this.z + (o.z - this.z) * t,
                    w: this.w + (o.w - this.w) * t,
                };
                return make(lua, lerped.normalized());
            }
            let theta0 = d.acos();
            let theta = theta0 * t;
            let s0 = (theta0 - theta).sin() / theta0.sin();
            let s1 = theta.sin() / theta0.sin();
            make(
                lua,
                LuaQuaternion {
                    x: this.x * s0 + o.x * s1,
                    y: this.y * s0 + o.y * s1,
                    z: this.z * s0 + o.z * s1,
                    w: this.w * s0 + o.w * s1,
                },
            )
        });
        methods.add_method("Clone", |lua, this, ()| make(lua, *this));
        methods.add_method("Unpack", |_, this, ()| Ok((this.x, this.y, this.z, this.w)));

        methods.add_meta_method(MetaMethod::Add, |lua, this, o: Value| {
            let o = LuaQuaternion::from_value(&o).ok_or_else(|| type_error("QUATERNION"))?;
            make(
                lua,
                LuaQuaternion {
                    x: this.x + o.x,
                    y: this.y + o.y,
                    z: this.z + o.z,
                    w: this.w + o.w,
                },
            )
        });
        methods.add_meta_method(MetaMethod::Sub, |lua, this, o: Value| {
            let o = LuaQuaternion::from_value(&o).ok_or_else(|| type_error("QUATERNION"))?;
            make(
                lua,
                LuaQuaternion {
                    x: this.x - o.x,
                    y: this.y - o.y,
                    z: this.z - o.z,
                    w: this.w - o.w,
                },
            )
        });
        methods.add_meta_method(MetaMethod::Mul, |lua, this, o: Value| {
            match LuaQuaternion::from_value(&o) {
                Some(o) => make(
                    lua,
                    LuaQuaternion {
                        x: this.w * o.x + this.x * o.w + this.y * o.z - this.z * o.y,
                        y: this.w * o.y - this.x * o.z + this.y * o.w + this.z * o.x,
                        z: this.w * o.z + this.x * o.y - this.y * o.x + this.z * o.w,
                        w: this.w * o.w - this.x * o.x - this.y * o.y - this.z * o.z,
                    },
                ),
                None => match number(&o) {
                    Some(s) => make(
                        lua,
                        LuaQuaternion {
                            x: this.x * s,
                            y: this.y * s,
                            z: this.z * s,
                            w: this.w * s,
                        },
                    ),
                    None => Err(type_error("QUATERNION")),
                },
            }
        });
        methods.add_meta_method(MetaMethod::Div, |lua, this, s: f64| {
            make(
                lua,
                LuaQuaternion {
                    x: this.x / s,
                    y: this.y / s,
                    z: this.z / s,
                    w: this.w / s,
                },
            )
        });
        methods.add_meta_method(MetaMethod::Unm, |lua, this, ()| {
            make(
                lua,
                LuaQuaternion {
                    x: -this.x,
                    y: -this.y,
                    z: -this.z,
                    w: -this.w,
                },
            )
        });
        methods.add_meta_method(MetaMethod::Eq, |_, this, o: Value| {
            Ok(LuaQuaternion::from_value(&o)
                .is_some_and(|o| this.x == o.x && this.y == o.y && this.z == o.z && this.w == o.w))
        });
        methods.add_meta_method(MetaMethod::ToString, |lua, this, ()| {
            text(lua, tuple(&[this.x, this.y, this.z, this.w]))
        });
    }
}

// ---------------------------------------------------------------------------------------------
// install
// ---------------------------------------------------------------------------------------------

/// Every documented method of the C# types is implemented.
pub fn unsupported_members() -> &'static [&'static str] {
    &[]
}

pub fn install(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let _ = ctx;

    let vector2 = lua.create_table()?;
    vector2.set(
        "CreateVector2",
        lua.create_function(|lua, (_this, x, y): (Value, f64, f64)| new_vector2(lua, x, y))?,
    )?;
    vector2.set(
        "Zero",
        lua.create_function(|lua, _this: Value| new_vector2(lua, 0.0, 0.0))?,
    )?;
    vector2.set(
        "One",
        lua.create_function(|lua, _this: Value| new_vector2(lua, 1.0, 1.0))?,
    )?;
    lua.globals().set("VECTOR2", vector2)?;

    let vector3 = lua.create_table()?;
    vector3.set(
        "CreateVector3",
        lua.create_function(|lua, (_this, x, y, z): (Value, f64, f64, f64)| {
            make(lua, LuaVector3::new(x, y, z))
        })?,
    )?;
    vector3.set(
        "Zero",
        lua.create_function(|lua, _this: Value| make(lua, LuaVector3::new(0.0, 0.0, 0.0)))?,
    )?;
    vector3.set(
        "One",
        lua.create_function(|lua, _this: Value| make(lua, LuaVector3::new(1.0, 1.0, 1.0)))?,
    )?;
    lua.globals().set("VECTOR3", vector3)?;

    let vector4 = lua.create_table()?;
    vector4.set(
        "CreateVector4",
        lua.create_function(|lua, (_this, x, y, z, w): (Value, f64, f64, f64, f64)| {
            make(lua, LuaVector4::new(x, y, z, w))
        })?,
    )?;
    vector4.set(
        "Zero",
        lua.create_function(|lua, _this: Value| make(lua, LuaVector4::new(0.0, 0.0, 0.0, 0.0)))?,
    )?;
    vector4.set(
        "One",
        lua.create_function(|lua, _this: Value| make(lua, LuaVector4::new(1.0, 1.0, 1.0, 1.0)))?,
    )?;
    lua.globals().set("VECTOR4", vector4)?;

    let vector = lua.create_table()?;
    vector.set(
        "CreateVector",
        lua.create_function(|lua, (_this, n): (Value, i64)| {
            make(
                lua,
                LuaVector {
                    v: vec![0.0; n.max(0) as usize],
                },
            )
        })?,
    )?;
    lua.globals().set("VECTOR", vector)?;

    let matrix = lua.create_table()?;
    matrix.set(
        "CreateMatrix",
        lua.create_function(|lua, (_this, rows, cols): (Value, i64, i64)| {
            make(lua, LuaMatrix::new(rows, cols))
        })?,
    )?;
    matrix.set(
        "Identity",
        lua.create_function(|lua, (_this, n): (Value, i64)| {
            let mut m = LuaMatrix::new(n, n);
            for i in 0..m.rows {
                m.m[i * m.cols + i] = 1.0;
            }
            make(lua, m)
        })?,
    )?;
    lua.globals().set("MATRIX", matrix)?;

    let matrix2 = lua.create_table()?;
    matrix2.set(
        "Identity",
        lua.create_function(|lua, _this: Value| {
            make(
                lua,
                LuaMatrix2 {
                    m: [1.0, 0.0, 0.0, 1.0],
                },
            )
        })?,
    )?;
    matrix2.set(
        "Create",
        lua.create_function(
            |lua, (_this, m11, m12, m21, m22): (Value, f64, f64, f64, f64)| {
                make(
                    lua,
                    LuaMatrix2 {
                        m: [m11, m12, m21, m22],
                    },
                )
            },
        )?,
    )?;
    matrix2.set(
        "Rotation",
        lua.create_function(|lua, (_this, radians): (Value, f64)| {
            let (c, s) = (radians.cos(), radians.sin());
            make(lua, LuaMatrix2 { m: [c, -s, s, c] })
        })?,
    )?;
    matrix2.set(
        "Scaling",
        lua.create_function(|lua, (_this, sx, sy): (Value, f64, f64)| {
            make(
                lua,
                LuaMatrix2 {
                    m: [sx, 0.0, 0.0, sy],
                },
            )
        })?,
    )?;
    lua.globals().set("MATRIX2", matrix2)?;

    let matrix3 = lua.create_table()?;
    matrix3.set(
        "Identity",
        lua.create_function(|lua, _this: Value| {
            make(
                lua,
                LuaMatrix3 {
                    m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                },
            )
        })?,
    )?;
    matrix3.set(
        "Create",
        lua.create_function(
            |lua,
             (_this, m11, m12, m13, m21, m22, m23, m31, m32, m33): (
                Value,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
                f64,
            )| {
                make(
                    lua,
                    LuaMatrix3 {
                        m: [m11, m12, m13, m21, m22, m23, m31, m32, m33],
                    },
                )
            },
        )?,
    )?;
    matrix3.set(
        "YawPitchRoll",
        lua.create_function(|lua, (_this, yaw, pitch, roll): (Value, f64, f64, f64)| {
            let (cy, sy) = (yaw.cos(), yaw.sin());
            let (cp, sp) = (pitch.cos(), pitch.sin());
            let (cr, sr) = (roll.cos(), roll.sin());
            make(
                lua,
                LuaMatrix3 {
                    m: [
                        cy * cp,
                        sy * cp,
                        -sp,
                        cy * sp * sr - sy * cr,
                        sy * sp * sr + cy * cr,
                        cp * sr,
                        cy * sp * cr + sy * sr,
                        sy * sp * cr - cy * sr,
                        cp * cr,
                    ],
                },
            )
        })?,
    )?;
    lua.globals().set("MATRIX3", matrix3)?;

    let matrix4 = lua.create_table()?;
    matrix4.set(
        "Identity",
        lua.create_function(|lua, _this: Value| {
            make(
                lua,
                LuaMatrix4 {
                    m: [
                        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0,
                        1.0,
                    ],
                },
            )
        })?,
    )?;
    matrix4.set(
        "Translation",
        lua.create_function(|lua, (_this, x, y, z): (Value, f64, f64, f64)| {
            make(
                lua,
                LuaMatrix4 {
                    m: [
                        1.0, 0.0, 0.0, x, 0.0, 1.0, 0.0, y, 0.0, 0.0, 1.0, z, 0.0, 0.0, 0.0, 1.0,
                    ],
                },
            )
        })?,
    )?;
    matrix4.set(
        "Scaling",
        lua.create_function(|lua, (_this, x, y, z): (Value, f64, f64, f64)| {
            make(
                lua,
                LuaMatrix4 {
                    m: [
                        x, 0.0, 0.0, 0.0, 0.0, y, 0.0, 0.0, 0.0, 0.0, z, 0.0, 0.0, 0.0, 0.0, 1.0,
                    ],
                },
            )
        })?,
    )?;
    lua.globals().set("MATRIX4", matrix4)?;

    let quaternion = lua.create_table()?;
    quaternion.set(
        "Identity",
        lua.create_function(|lua, _this: Value| make(lua, LuaQuaternion::default()))?,
    )?;
    quaternion.set(
        "Create",
        lua.create_function(|lua, (_this, x, y, z, w): (Value, f64, f64, f64, f64)| {
            make(lua, LuaQuaternion { x, y, z, w })
        })?,
    )?;
    quaternion.set(
        "FromAxisAngle",
        lua.create_function(
            |lua, (_this, ax, ay, az, angle): (Value, f64, f64, f64, f64)| {
                let l = (ax * ax + ay * ay + az * az).sqrt();
                if l < 1e-12 {
                    return make(lua, LuaQuaternion::default());
                }
                let inv = 1.0 / l;
                let h = angle * 0.5;
                let s = h.sin();
                make(
                    lua,
                    LuaQuaternion {
                        x: ax * inv * s,
                        y: ay * inv * s,
                        z: az * inv * s,
                        w: h.cos(),
                    },
                )
            },
        )?,
    )?;
    lua.globals().set("QUATERNION", quaternion)?;
    Ok(())
}
