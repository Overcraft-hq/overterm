//! The threads that draw: their own, so that another part of the app that
//! computes can't hold up what is being turned.

use std::sync::LazyLock;

/// One processor stays the interface's.
static POOL: LazyLock<rayon::ThreadPool> = LazyLock::new(|| {
    let count = std::thread::available_parallelism().map_or(4, usize::from);
    rayon::ThreadPoolBuilder::new()
        .num_threads(count.saturating_sub(1).clamp(1, 64))
        .thread_name(|number| format!("preview {number}"))
        .build()
        .expect("threads")
});

pub(crate) fn on_threads<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    POOL.install(work)
}
