//! Platform-free window-management logic: geometry, layout, classification, and the tiling
//! model (later also the event-to-action state machine). Nothing here imports the `windows`
//! crate or uses `unsafe`, so it is unit-tested on any target.

pub mod classify;
pub mod geometry;
pub mod layout;
pub mod model;

pub use classify::{Context, Decision, FloatReason, IgnoreReason, WindowFacts, classify};
pub use geometry::Rect;
pub use layout::{LayoutParams, MasterRatio, master_stack};
pub use model::{FloatToggle, Model, MonitorId, Placement, Seen, WindowId};
