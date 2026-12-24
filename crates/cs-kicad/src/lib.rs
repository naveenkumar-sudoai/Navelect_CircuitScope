//! KiCad project discovery and board-file import.
//!
//! The importer reads the documented S-expression format directly, so using
//! CircuitScope does not require a running KiCad instance or a Python
//! environment. Unknown constructs are preserved by the reader and reported by
//! the importer when they affect engineering interpretation.

mod importer;
mod outline;
mod sexpr;

pub use importer::{ImportError, import_board, import_project, layer_names};
pub use sexpr::{Atom, ParseError, SExpr, SList, parse};
