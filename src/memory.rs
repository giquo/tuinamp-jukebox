//! Keeping the process small on glibc Linux.
//!
//! glibc's malloc keeps memory that was freed for reuse instead of giving
//! it back to the OS, and a few of its habits make that worse here:
//!
//! - Every thread that allocates gets a pool of its own (an "arena", up to
//!   8 per CPU core), so threads don't wait on each other's locks. We
//!   start short-lived threads all the time (cover art, waveforms, the
//!   scanner, radio and YouTube), and each pool keeps its leftovers.
//! - Big blocks (a decoded cover image, the library's list) normally get
//!   memory straight from the OS, which goes back the moment they're
//!   freed. But each time one is freed, glibc raises that limit (up to
//!   32 MB), and later big blocks land in a pool, where `malloc_trim`
//!   can't always give them back.
//!
//! So `limit_arenas` caps the pools at two (the main thread's, and one the
//! others share) and fixes the big-block limit at 256 KB. Neither slows
//! anything down: small allocations still go through each thread's own
//! cache (glibc's tcache) without taking a lock, and blocks that big are
//! rare (a track load, a cover), never per sample.
//!
//! `trim` hands freed memory back. It takes about a millisecond, and is
//! called when things have settled (after a scan, a few seconds after a
//! track change), not in the middle of loading one.
//!
//! Elsewhere (musl, macOS, Windows, Android) both do nothing.

/// Call once, at startup, before any other thread exists.
pub fn limit_arenas() {
    // Safety: takes no pointers, and nothing has allocated from another
    // thread yet.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
        // Setting these by hand also turns off glibc's raising them.
        libc::mallopt(libc::M_MMAP_THRESHOLD, 256 * 1024);
        // Free memory at the top of a pool goes back once there's this much.
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1024 * 1024);
    }
}

/// Give memory that's been freed back to the OS.
pub fn trim() {
    // Safety: takes no pointers and is fine to call at any time.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    unsafe {
        libc::malloc_trim(0);
    }
}
