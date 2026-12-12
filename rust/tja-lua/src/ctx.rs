//! Per-script context handed to every API table (what C# passes as `dir`/`writable`/`fromGlobal`).

use std::path::{Component, Path, PathBuf};
use std::rc::Rc;

use crate::world::World;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptKind {
    Transition,
    Stage,
    Activity,
    ROActivity,
    /// `Graphics/**/Script.lua` (read-only, host-created per use).
    Background,
    /// `CharaScript.lua`.
    Character,
}

#[derive(Debug, Clone)]
pub struct ScriptInfo {
    pub kind: ScriptKind,
    /// Module name (`dan_select`, `[GLOBAL]x`).
    pub name: String,
    /// The module folder (`Modules/Stages/dan_select`): the `dir` every API resolves against.
    pub dir: PathBuf,
    /// `<folder>/Script.lua` as shown in chunk names and logs (`dan_select/Script.lua`).
    pub short: String,
    pub textures_dir: PathBuf,
    pub sounds_dir: PathBuf,
    /// Loaded from `Global/Modules` (its `require` prefers `Global/Modules/Lib`).
    pub from_global: bool,
    /// false for ROActivities and backgrounds.
    pub writable: bool,
}

impl ScriptInfo {
    pub fn new(
        kind: ScriptKind,
        name: &str,
        dir: impl Into<PathBuf>,
        from_global: bool,
    ) -> ScriptInfo {
        let dir: PathBuf = dir.into();
        let folder = dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        ScriptInfo {
            kind,
            name: name.to_string(),
            short: format!("{folder}/Script.lua"),
            textures_dir: dir.join("Textures"),
            sounds_dir: dir.join("Sounds"),
            writable: !matches!(kind, ScriptKind::ROActivity | ScriptKind::Background),
            dir,
            from_global,
        }
    }
}

struct CtxInner {
    world: Rc<World>,
    info: ScriptInfo,
}

/// Cheap clone (an `Rc`); captured by every closure/userdata an API table creates.
#[derive(Clone)]
pub struct Ctx(Rc<CtxInner>);

crate::single_thread!(Ctx);

impl Ctx {
    pub fn new(world: Rc<World>, info: ScriptInfo) -> Ctx {
        Ctx(Rc::new(CtxInner { world, info }))
    }
    pub fn world(&self) -> &Rc<World> {
        &self.0.world
    }
    pub fn info(&self) -> &ScriptInfo {
        &self.0.info
    }
    pub fn writable(&self) -> bool {
        self.0.info.writable
    }
    pub fn dir(&self) -> &Path {
        &self.0.info.dir
    }

    /// `BlockWrite(member)` for this script.
    pub fn block_write(&self, member: &str) {
        self.0.world.block_write(&self.0.info.short, member);
    }

    /// `PopError` attributed to this script.
    pub fn pop_error(&self, message: impl Into<String>) {
        self.0.world.pop_error(&self.0.info.short, message);
    }

    /// `<script dir>/<rel>` with `.`/`..` folded lexically; `None` when `rel` is absolute or
    /// climbs out of the script folder. Module storage uses this (it stays in the module).
    pub fn resolve_in_dir(&self, rel: &str) -> Option<PathBuf> {
        resolve_within(&self.0.info.dir, rel)
    }

    /// An asset path (texture, sound) relative to the script folder. A path may climb out of the script folder as far
    /// as the skin folder: OpenTaiko's scripts reach the skin's files that way (`GRAPHICS_DIR = "../../../Graphics/"`,
    /// results_dan Script.lua:16). Beyond the skin it is refused.
    pub fn resolve_asset(&self, rel: &str) -> Option<PathBuf> {
        if let Some(path) = resolve_within(&self.0.info.dir, rel) {
            return Some(path);
        }
        let skin = self.world().env().skin_dir.clone();
        let folded = fold_lexically(&self.0.info.dir, rel)?;
        folded.starts_with(&skin).then_some(folded)
    }
}

/// `base/rel` folded lexically, with no floor: `..` may climb above `base` (the caller checks where the result lands).
/// `None` for an absolute `rel`.
fn fold_lexically(base: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    let mut out = base.to_path_buf();
    for part in Path::new(&rel).components() {
        match part {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

/// `root/rel` folded lexically; `None` for absolute `rel` or when `..` would leave `root`.
pub fn resolve_within(root: &Path, rel: &str) -> Option<PathBuf> {
    let rel = rel.replace('\\', "/");
    let mut out = root.to_path_buf();
    let mut depth = 0usize;
    for part in Path::new(&rel).components() {
        match part {
            Component::Normal(p) => {
                out.push(p);
                depth += 1;
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return None;
                }
                out.pop();
                depth -= 1;
            }
            Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}
