//! A legion whose list has two crates with settings. The program's own list has one, so this
//! runs the program's code with a longer list, in a child process of this test binary.

use std::env;

use legion_config::{Legion, Part, Settings};
use serde::{Deserialize, Serialize};

/// Holds the command, in the child process.
pub(crate) const COMMAND: &str = "LEGION_TWO_CRATES";
/// The test that is that legion.
pub(crate) const TEST: &str = "two_crates::legion_with_two_crates";

/// The settings of the second crate.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Watch {
    wake: bool,
}

impl Settings for Watch {
    const SECTION: &'static str = "watch";
    const QUESTIONS: &'static str = r#"
        name = "the night watch"
        question = [{ key = "wake", show = "Wake agents", ask = "Wake agents for mail?" }]
    "#;
}

/// Does nothing but in the child process.
#[test]
fn legion_with_two_crates() {
    if let Ok(command) = env::var(COMMAND) {
        let parts = [Part::of::<Legion>(), Part::of::<Watch>()];
        legion::run(&parts, ["legion".into(), command.into()]).unwrap();
    }
}
