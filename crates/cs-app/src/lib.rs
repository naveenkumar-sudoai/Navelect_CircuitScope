//! Navelect CircuitScope application library.
//!
//! The binary in `main.rs` is intentionally thin. All workspace logic lives in
//! testable modules so the application remains extensible and headless tests
//! can exercise the same geometry and state code used by the desktop shell.

pub mod analysis;
pub mod app;
pub mod assistant_ui;
pub mod chrome;
pub mod datasheet_ui;
pub mod document;
pub mod inspector;
pub mod pi_ui;
pub mod polygon;
pub mod power_ui;
pub mod renderer3d;
pub mod report;
pub mod revision_ui;
pub mod scene;
pub mod shapes;
pub mod sidebar;
pub mod signal_ui;
pub mod switching_ui;
pub mod theme;
pub mod view2d;
pub mod view3d;
pub mod widgets;
pub mod workspace;

pub use app::{CircuitScopeApp, CurrentStartupOptions, LaunchOptions, PowerStartupOptions};
pub use workspace::{LeftTab, ViewMode};
