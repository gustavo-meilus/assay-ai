//! Pure, zero-I/O kernel for `assay`.
//!
//! All domain models, state-graph normalization, oracle evaluation,
//! clean-room verification rules, workflow DAG resolution, graduation emitters,
//! and SHA-256 ledger chaining live here without filesystem, network, browser,
//! or async runtime dependencies.

pub mod dag;
pub mod graduate;
pub mod ledger;
pub mod model;
pub mod oracle;
pub mod stg;
pub mod verify;
