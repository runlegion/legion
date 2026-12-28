//! The scenarios in `tests/features/`, one test each, run against the built `legion` program on
//! a machine whose home folder is a temporary one.

#![allow(
    clippy::unwrap_used,
    reason = "clippy lets only the tests themselves unwrap, not what they call"
)]

mod fr_legion_011;
mod fr_legion_012;
mod machine;
mod two_crates;
