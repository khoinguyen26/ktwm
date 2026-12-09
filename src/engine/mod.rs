//! Platform-free window-management logic: geometry, layout, and (later) classification and the
//! event-to-action state machine. Nothing here imports the `windows` crate or uses `unsafe`, so it
//! is unit-tested on any target.

pub mod geometry;
pub mod layout;

pub use geometry::Rect;
pub use layout::{LayoutParams, MasterRatio, master_stack};
