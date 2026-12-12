//! Section timers for the host's frame profile. The drawing calls (textures, text, baked text) add their
//! time to a [`DrawProfile`] in the World; the host takes the sums once per report and resets them, so a
//! report covers the frames since the previous one. The timers cost one `Instant` pair per call.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::world::World;

/// The sections the profile separates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// A texture draw (`Texture:Draw` and friends): the sprite blit, after any gradient map.
    Texture,
    /// A text draw (`Text:Draw`, `DrawWrapped`, `DrawDirect`): the glyph blit of the baked lines.
    Text,
    /// Baking text into a texture (`GetText`, `GetVerticalText`); cache hits count too.
    Bake,
}

#[derive(Default)]
struct Sum {
    time: Cell<Duration>,
    calls: Cell<u64>,
}

impl Sum {
    fn add(&self, elapsed: Duration) {
        self.time.set(self.time.get() + elapsed);
        self.calls.set(self.calls.get() + 1);
    }

    fn take(&self) -> (Duration, u64) {
        let taken = (self.time.get(), self.calls.get());
        self.time.set(Duration::ZERO);
        self.calls.set(0);
        taken
    }
}

/// Per-section sums since the last [`DrawProfile::take`].
#[derive(Default)]
pub struct DrawProfile {
    texture: Sum,
    text: Sum,
    bake: Sum,
}

/// The sums of one report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub texture: (Duration, u64),
    pub text: (Duration, u64),
    pub bake: (Duration, u64),
}

impl DrawProfile {
    fn sum(&self, section: Section) -> &Sum {
        match section {
            Section::Texture => &self.texture,
            Section::Text => &self.text,
            Section::Bake => &self.bake,
        }
    }

    /// The sums since the previous call, which resets them.
    pub fn take(&self) -> Report {
        Report {
            texture: self.texture.take(),
            text: self.text.take(),
            bake: self.bake.take(),
        }
    }
}

/// Times one section from its creation to its drop (put it first in the closure being timed).
pub struct Timed {
    profile: Rc<DrawProfile>,
    section: Section,
    start: Instant,
}

impl Timed {
    pub fn new(world: &World, section: Section) -> Timed {
        Timed {
            profile: world.state::<DrawProfile>(),
            section,
            start: Instant::now(),
        }
    }
}

impl Drop for Timed {
    fn drop(&mut self) {
        self.profile.sum(self.section).add(self.start.elapsed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_accumulate_per_section_and_reset_on_take() {
        let profile = DrawProfile::default();
        profile.sum(Section::Texture).add(Duration::from_millis(3));
        profile.sum(Section::Texture).add(Duration::from_millis(2));
        profile.sum(Section::Bake).add(Duration::from_millis(7));
        let first = profile.take();
        assert_eq!(first.texture, (Duration::from_millis(5), 2));
        assert_eq!(first.bake, (Duration::from_millis(7), 1));
        assert_eq!(first.text, (Duration::ZERO, 0));
        assert_eq!(profile.take(), Report::default());
    }
}
