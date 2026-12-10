//! psync: automatic concurrency for async Rust, and a small priority executor.
//!
//! - [`graph`] (`#[psync::graph]`) rewrites an async function so that awaits which do not depend
//!   on each other run concurrently, with results, errors, early exits and writes to files and
//!   services kept as in the sequential code. The hints [`seq`], [`fresh`], [`independent`] and
//!   [`speculate`] tell it what tokens cannot show. The generated code needs only `core` and
//!   `alloc` (loop fission also uses `std`'s `Vec`) and runs on any executor.
//! - [`Executor`] is a cooperative, single-core, `no_std` executor: larger priorities run first,
//!   equal priorities rotate FIFO, and sleeping tasks are polled only after a wake.
//!
//! The psync book (`book/` in the repository) covers both in depth.
#![no_std]

extern crate alloc;

#[doc(hidden)]
#[path = "graph_rt.rs"]
pub mod __private;
mod executor;
#[cfg(feature = "std")]
mod files;
mod future;
#[cfg(feature = "std")]
mod multi;
mod os;
#[cfg(feature = "std")]
mod par;
mod park;
mod pool;
pub mod profile;
pub mod snapshot;
#[cfg(feature = "std")]
mod tails;
mod task;
#[cfg(feature = "trace")]
pub mod trace;

pub use executor::Executor;
pub use future::{BoxFuture, LocalBoxFuture, YieldNow, yield_now};
#[cfg(feature = "std")]
pub use multi::{MultiExecutor, MultiHandle};
pub use park::{DefaultPark, Park};
pub use pool::{DefaultPool, Pool};
pub use psync_macros::{fresh, graph, independent, observed, par, seq, spec, speculate, stream};
pub use task::{Task, TaskHandle};

/// Limit how many prefetched loop items may be in flight at once across the whole process,
/// beyond the first item of each loop.
///
/// Each `#[psync::graph]` loop keeps at most its `bound` items in flight, and nested loops
/// multiply: two nested loops with the default bound of 16 may hold 256 requests. The budget caps
/// the sum over every loop running in the process. The first item of every loop is always free,
/// so every loop makes progress and nested loops cannot deadlock, even with a budget of 0 (which
/// runs every loop one item at a time). The default is unlimited (`usize::MAX`).
///
/// Call it once at start-up, for example with the number of connections your server or pool
/// accepts.
pub fn set_in_flight_budget(limit: usize) {
    __private::set_budget(limit);
}

/// How many loop items beyond each loop's first are in flight now: the budget's tokens in use.
pub fn in_flight_beyond_first() -> usize {
    __private::extra_in_flight()
}

#[cfg(all(feature = "rp235x", target_os = "none", target_arch = "arm"))]
#[global_allocator]
static HEAP: embedded_alloc::LlffHeap = embedded_alloc::LlffHeap::empty();

/// Initialize the firmware heap before creating an executor.
///
/// # Safety
/// Call exactly once, before any allocation, with no concurrent heap access.
/// The application's linker script must provide valid heap boundaries.
#[cfg(all(feature = "rp235x", target_os = "none", target_arch = "arm"))]
pub unsafe fn init_heap() {
    unsafe extern "C" {
        static mut _heap_start: u8;
        static mut _heap_end: u8;
    }
    let start = &raw mut _heap_start as usize;
    let end = &raw mut _heap_end as usize;
    unsafe { HEAP.init(start, end - start) };
}
