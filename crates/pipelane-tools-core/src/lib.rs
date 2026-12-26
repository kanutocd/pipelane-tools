//! Shared code for the pipelane-tools binaries.
//!
//! Code moves here when a second binary needs it. See `docs/plan.md`.

pub mod args;
mod gzip;
pub mod input;
pub mod ordered;
pub mod output;
pub mod rotation;
pub mod segments;
pub mod spill;
pub mod walk;

/// Exit status for usage and runtime errors.
pub const EXIT_ERROR: u8 = 2;
