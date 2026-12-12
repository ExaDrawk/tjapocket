//! `LuaSecurity.Secure`: the sandbox is Lua code run inside each fresh state. Same statements as
//! the C# `luaScriptSecure` (src/Lua/LuaSecurity.cs:8-113) except the CLR reflection filter, which
//! has no counterpart here (mlua exposes no .NET members), and `_packagePaths` being a 1-based table.

use std::path::{Component, Path, PathBuf};

use mlua::{Lua, Result, Table};

use crate::ctx::Ctx;

const SECURE: &str = r#"
loadfile = nil
dofile = nil

do
	local _load = load
	load = function(chunk, chunkname, _, ...)
		return _load(chunk, chunkname, "t", ...)
	end
end

local _loaded = package.loaded

os = { time = os.time, difftime = os.difftime, date = os.date }
io = nil
debug = nil

CLRPackage = nil
luanet = nil

-- require hands out what this table holds: keep only the libraries scripts are given
do
	local keep = { _G = true, coroutine = true, math = true, string = true, table = true, utf8 = true }
	for k in pairs(_loaded) do
		if not keep[k] then _loaded[k] = nil end
	end
	_loaded.os = os
end

do
	local allowed = { config, searchers, searchpath }
	for k, _ in pairs(package) do
		if not allowed[k] then
			package[k] = nil
		end
	end
end
package.cpath = ""
package.path = ""
package.loaded = {}
package.preload = {}
package.searchers = {}

do
	local _readFile = _csReadFile
	local _packagePaths = _csPackagePaths
	package.searchers[1] = function(modname)
		return package.preload[modname], ":preload:"
	end
	package.searchers[2] = function(modname)
		local filename = modname:gsub("%.", "/")
		local tried = {}
		for i = 1, #_packagePaths, 1 do
			local pattern = _packagePaths[i]
			local full = pattern:gsub("%?", filename)
			local content = _readFile(full)
			if content ~= nil then
				local fn, err = load(content, "@" .. full)
				if fn == nil then return err end
				return fn, full
			end
			tried[#tried + 1] = "no file '" .. full .. "'"
		end
		return table.concat(tried, "\n\t")
	end
end
_csReadFile = nil
_csPackagePaths = nil

import = function () end
"#;

/// The `require` search patterns of a script (`LuaSecurity.Secure`, :127-140): its own folder, then
/// the skin's `Modules/Lib` and `Global/Modules/Lib` (global first for a global module).
pub fn package_paths(ctx: &Ctx) -> Vec<String> {
    let env = ctx.world().env();
    let norm = |p: PathBuf| p.to_string_lossy().replace('\\', "/");
    let mut paths = vec![format!("{}/?.lua", norm(ctx.dir().to_path_buf()))];
    let skin_lib = format!("{}/?.lua", norm(env.skin_dir.join("Modules").join("Lib")));
    let global_lib: Vec<String> = env
        .global_dir
        .iter()
        .map(|g| format!("{}/?.lua", norm(g.join("Modules").join("Lib"))))
        .collect();
    if ctx.info().from_global {
        paths.extend(global_lib);
        paths.push(skin_lib);
    } else {
        paths.push(skin_lib);
        paths.extend(global_lib);
    }
    paths
}

/// `File.ReadAllText(path, UTF8)` for `require`: BOM stripped, `None` when missing/unreadable, and
/// never a path that climbs with `..` (a module name cannot leave the search roots).
pub fn read_script_file(path: &str) -> Option<String> {
    if Path::new(path)
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_string())
}

pub fn secure(lua: &Lua, ctx: &Ctx) -> Result<()> {
    let globals = lua.globals();
    globals.set(
        "_csReadFile",
        lua.create_function(|_, path: String| Ok(read_script_file(&path)))?,
    )?;
    let paths: Table = lua.create_table()?;
    for (i, p) in package_paths(ctx).into_iter().enumerate() {
        paths.set(i + 1, p)?;
    }
    globals.set("_csPackagePaths", paths)?;
    lua.load(SECURE).set_name("luaScriptSecure").exec()?;
    lua.gc_collect()?;
    Ok(())
}
