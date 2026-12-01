//! wasm32-unknown-unknown entry points, driven by `run-wasm.mjs` (Node).

use std::cell::RefCell;

#[link(wasm_import_module = "env")]
extern "C" {
    /// Host monotonic clock, ms.
    fn now_ms() -> f64;
}

thread_local! {
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Number of cases.
#[no_mangle]
pub extern "C" fn case_count() -> u32 {
    crate::case_count() as u32
}

/// Runs case `i` with `reps` timed repetitions; returns the report length (read with `out_ptr`).
#[no_mangle]
pub extern "C" fn run_case(i: u32, reps: u32) -> u32 {
    let clock = || unsafe { now_ms() };
    let s = crate::run_case(i as usize, &clock, reps as usize);
    OUT.with(|o| {
        let mut o = o.borrow_mut();
        o.clear();
        o.extend_from_slice(s.as_bytes());
        o.len() as u32
    })
}

/// Pointer to the last report.
#[no_mangle]
pub extern "C" fn out_ptr() -> *const u8 {
    OUT.with(|o| o.borrow().as_ptr())
}

/// Runs `count` fuzz sketches from `seed`; returns satisfied + unsatisfied + error (a trap = panic).
#[no_mangle]
pub extern "C" fn fuzz(seed: u64, count: u64, wild_ids: u32) -> u64 {
    crate::fuzz_batch(seed, count, wild_ids != 0).iter().sum()
}
