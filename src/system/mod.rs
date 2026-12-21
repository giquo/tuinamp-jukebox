//! The operating system: media keys (MPRIS, `tuinamp ctl`), the
//! clipboard, memory use and the check for a newer version.

pub mod clipboard;
pub mod install;
pub mod memory;
#[cfg(any(target_os = "linux", windows))]
pub mod mpris;
pub mod remote;
pub mod update;
