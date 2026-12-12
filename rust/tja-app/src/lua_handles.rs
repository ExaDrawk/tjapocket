//! Screen handles of the Lua screens. The dan list, the song select and the
//! result each keep their screen in their own slot list; one counter for all of
//! them keeps a handle unique across the lists, so the GPU presenter can key
//! its surface by the handle alone.

use std::sync::atomic::{AtomicI64, Ordering};

static NEXT: AtomicI64 = AtomicI64::new(1);

/// The next free screen handle.
pub(crate) fn next() -> i64 {
    NEXT.fetch_add(1, Ordering::Relaxed)
}
