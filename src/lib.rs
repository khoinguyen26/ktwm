//! ktwm: a small tiling window manager for Windows 11.
//!
//! [`engine`] holds all decisions as platform-free logic on plain data. The Win32 boundary
//! (`win32`, the only module allowed `unsafe`) is added once the binary starts talking to Windows.

pub mod engine;
