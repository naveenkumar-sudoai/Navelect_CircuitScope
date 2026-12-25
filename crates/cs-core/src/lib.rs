//! Core, UI-independent data model for Navelect CircuitScope.
//!
//! All two-dimensional board coordinates are stored in millimetres in KiCad's
//! board convention: X grows to the right and Y grows downwards. The 3D
//! renderer converts Y to a right-handed, Z-up frame at the render boundary.
//! This mirrors the source files and avoids losing precision or changing the
//! meaning of KiCad rotation angles during import.

pub mod board;
pub mod bom;
pub mod geometry;
pub mod netlist;
pub mod pad_geometry;
pub mod project;
pub mod schematic;
pub mod validation;

pub use board::{
    Board, BoardOutline, BoardSource, BoardStats, Drill, FilledPolygon, Footprint, Graphic, Layer,
    LayerKind, Model3D, NetSummary, OutlineSource, Pad, PadKind, PadShape, StackupKind,
    StackupLayer, Track, TrackKind, Via, ViaKind, Zone,
};
pub use bom::{BomData, BomRow, BomTable};
pub use geometry::{Point, Rect, distance, point_in_polygon, polygon_area, polygon_bounds};
pub use netlist::{NetlistComponent, NetlistConnection, NetlistNet, NetlistNode, SchematicNetlist};
pub use project::{LoadedProject, ProjectFileSummary};
pub use schematic::{SchematicComponent, SchematicData};
pub use validation::{Finding, ItemRef, Severity, audit_board};
