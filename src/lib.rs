//! ktwm: a small tiling window manager for Windows 11.
//!
//! [`engine`] holds all decisions as platform-free logic on plain data. `win32` is the Windows
//! boundary and the only module allowed `unsafe`. [`list`] formats the read-only `ktwm-cli list`
//! report; [`cli`] parses the flags for running; [`config`] reads the config file; [`alerts`]
//! queues the errors `ktwm.exe` shows in a message box.

pub mod alerts;
pub mod cli;
pub mod config;
pub mod engine;
/// Used by `build.rs`; compiled here only for its tests.
#[cfg(test)]
mod icon_res;
pub mod list;
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win32;
