//! Shared code for the pipelane-tools binaries.
//!
//! Code moves here when a second binary needs it. See `docs/plan.md`.

pub mod args;
pub mod input;
pub mod ordered;
pub mod rotation;
pub mod spill;

/// Exit status for usage and runtime errors.
pub const EXIT_ERROR: u8 = 2;
