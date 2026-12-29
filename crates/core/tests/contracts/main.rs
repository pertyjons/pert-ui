//! Core contracts: parameter domains, edit protocols, live-data bridges and
//! serialization, linked as one test binary. The loom models stay in
//! `tests/loom.rs` so `--test loom --cfg loom` compiles them on their own.

mod decimals;
mod edits;
mod families;
mod live;
#[cfg(not(loom))]
mod live_threads;
mod parameters;
#[cfg(feature = "serde")]
mod serialization;
