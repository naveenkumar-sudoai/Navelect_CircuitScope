//! External-process engineering adapters.
//!
//! These modules isolate optional external tools behind explicit request/result
//! types. They never fabricate solver output and always report tool versions,
//! process failures, warnings and mapped assumptions.

pub mod ai;
pub mod datasheet;
pub mod fasthenry;
pub mod kitherm;
pub mod tool;

pub use ai::{AssistantError, AssistantResponse, run_assistant_command};
pub use datasheet::{
    DatasheetEnvironment, DatasheetError, DatasheetText, extract_pdf_text, pdftotext_environment,
};
pub use fasthenry::{
    FastHenryEnvironment, FastHenryError, FastHenryLoopRequest, FastHenryLoopResult,
    fasthenry_environment, fasthenry_loop_deck, run_fasthenry_loop,
};
pub use kitherm::{
    KithermBoundary, KithermEnvironment, KithermError, KithermRequest, KithermResult,
    KithermSource, kitherm_environment, run_kitherm,
};
pub use tool::resolve_tool;
