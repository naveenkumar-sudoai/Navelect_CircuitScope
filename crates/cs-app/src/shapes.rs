//! Compatibility re-export of the shared pad geometry in `cs-core`.
//!
//! Pad outlines are used by rendering, picking and now the thermal copper
//! rasterizer, so the geometry lives in the UI-independent core crate.

pub use circuitscope_core::pad_geometry::{pad_contains, pad_outline};
