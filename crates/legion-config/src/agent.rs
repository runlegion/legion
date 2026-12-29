//! The agents this machine runs.

use std::path::PathBuf;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer};

/// One `[[agent]]` in the config file.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    /// The agent's name.
    #[serde(deserialize_with = "name")]
    pub name: String,
    /// The folder it works in on this machine.
    #[serde(deserialize_with = "folder")]
    pub folder: PathBuf,
}

/// A name that is not blank.
fn name<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let typed = String::deserialize(from)?;
    if typed.trim().is_empty() {
        return Err(D::Error::custom("the agent has no name"));
    }
    Ok(typed)
}

/// A full path.
fn folder<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
    let folder = PathBuf::deserialize(from)?;
    if !folder.is_absolute() {
        let problem = format!("the folder `{}` is not a full path", folder.display());
        return Err(D::Error::custom(problem));
    }
    Ok(folder)
}

/// The agents in the file `rannoch_settings::load` loaded, in its order.
#[must_use]
pub fn agents() -> Vec<Agent> {
    rannoch_settings::section("agent")
}
