//! The operating system: media keys (MPRIS, `tuinamp ctl`), the
//! clipboard and memory use.

pub mod clipboard;
pub mod memory;
#[cfg(any(target_os = "linux", windows))]
pub mod mpris;
pub mod remote;
