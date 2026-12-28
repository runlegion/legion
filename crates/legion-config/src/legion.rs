//! The `[legion]` section: the settings of the program itself.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Settings, home};

/// The `[legion]` section. `docs/config.md` says what each setting is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Legion {
    /// Where the database file is.
    pub db: PathBuf,
    /// The name of the team's PA.
    pub pa: String,
    /// Whether this machine shares the team's memory with the team's other machines.
    pub mesh: bool,
}

impl Settings for Legion {
    const SECTION: &'static str = "legion";
    const QUESTIONS: &'static str = include_str!("../questions.toml");
}

impl Default for Legion {
    fn default() -> Self {
        Self {
            db: home().join("legion.db"),
            pa: machine(&gethostname::gethostname().to_string_lossy()),
            mesh: false,
        }
    }
}

/// The machine's name as a PA's name: `Puck.local` is `puck`.
fn machine(host: &str) -> String {
    host.split('.').next().unwrap_or(host).to_lowercase()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_machine_name_loses_its_domain_and_capitals() {
        assert_eq!(super::machine("Puck.local"), "puck");
    }
}
