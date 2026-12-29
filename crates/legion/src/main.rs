//! The `legion` program.

use std::env;
use std::process::ExitCode;

use legion_config::{Legion, Part};

/// Every crate that has settings.
const PARTS: &[Part] = &[Part::of::<Legion>()];

fn main() -> ExitCode {
    match legion::run(PARTS, env::args_os()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
