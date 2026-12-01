//! The operating system: media keys (MPRIS, `tuinamp ctl`), the
//! clipboard and memory use.

pub mod clipboard;
pub mod memory;
#[cfg(target_os = "linux")]
pub mod mpris;
pub mod remote;
