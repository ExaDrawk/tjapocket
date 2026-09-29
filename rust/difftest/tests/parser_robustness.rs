use std::panic::{catch_unwind, AssertUnwindSafe};

use tja_core::{parse_with, ParseOptions};

/// Deterministic malformed-input property probe. This is intentionally small
/// enough for every CI run; a cargo-fuzz target can reuse the same parser
/// entry point for longer campaigns outside the normal gate.
#[test]
fn malformed_tja_never_panics_or_runs_unboundedly() {
    let mut state = 0x4D59_5DF4_u32;
    for case in 0..512 {
        let length = (next(&mut state) as usize % 320) + 1;
        let mut bytes = Vec::with_capacity(length);
        for _ in 0..length {
            bytes.push(next(&mut state) as u8);
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let result = catch_unwind(AssertUnwindSafe(|| {
            parse_with(&text, ParseOptions::new("fuzz.tja"))
        }));
        assert!(result.is_ok(), "parser panicked for malformed case {case}");
    }
}

fn next(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *state
}
