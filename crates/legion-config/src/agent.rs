//! The agents this machine runs.

use std::path::PathBuf;

use serde::Deserialize;

/// One `[[agent]]` in the config file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    /// The agent's name.
    pub name: String,
    /// The folder it works in on this machine.
    pub folder: PathBuf,
}

/// The agents in the file `rannoch_settings::load` loaded, in its order.
#[must_use]
pub fn agents() -> Vec<Agent> {
    rannoch_settings::section("agent")
}
