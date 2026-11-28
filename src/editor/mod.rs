//! Theme-agnostic syntax highlighting and tab completion driven by [`crate::Abacus`].
//!
//! Intended for editors, notebooks, TUIs and GUIs that embed `abacus` and want highlighting
//! and completion that match the engine's own reading of an expression without pulling in any
//! terminal or UI dependencies.

mod complete;
mod highlight;

pub use complete::{Completion, CompletionKind, completions};
pub use highlight::{HighlightKind, highlight};
