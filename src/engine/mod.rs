//! Platform-free window-management logic: geometry, layout, classification, and the tiling
//! model (later also the event-to-action state machine). Nothing here imports the `windows`
//! crate or uses `unsafe`, so it is unit-tested on any target.

pub mod bar;
pub mod classify;
pub mod command;
pub mod geometry;
pub mod layout;
pub mod model;
pub mod park;
pub mod rules;
pub mod rules_window;
pub mod tray;
pub mod workspace;

pub use bar::Label;
pub use classify::{Context, Decision, FloatReason, IgnoreReason, WindowFacts, classify};
pub use command::{BINDINGS, Binding, Command, Direction, Key, Modifiers};
pub use geometry::{Rect, Size, outer_for_visible};
pub use layout::{LayoutMode, LayoutParams, MasterRatio, tile};
pub use model::{
    FloatToggle, FocusChange, Model, MonitorId, MonitorKey, Placement, Seen, WindowId,
};
pub use park::{ParkedRecord, SavedPlacement, off_screen, parking_spot};
pub use rules::{Action, ConfigError, Route, Rule, RuleId, Rules};
pub use workspace::{WORKSPACES, Workspace};
