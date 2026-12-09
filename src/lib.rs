//! ktwm: a small tiling window manager for Windows 11.
//!
//! [`engine`] holds all decisions as platform-free logic on plain data. `win32` is the Windows
//! boundary and the only module allowed `unsafe`. [`list`] formats the read-only `ktwm list`
//! report.

pub mod engine;
pub mod list;
#[cfg(windows)]
#[allow(unsafe_code)]
pub mod win32;
