//! External-process engineering adapters.
//!
//! These modules isolate optional external tools behind explicit request/result
//! types. They never fabricate solver output and always report tool versions,
//! process failures, warnings and mapped assumptions.

pub mod kitherm;

pub use kitherm::{
    KithermBoundary, KithermEnvironment, KithermError, KithermRequest, KithermResult,
    KithermSource, kitherm_environment, run_kitherm,
};
