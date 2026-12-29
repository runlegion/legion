//! The `[legion]` section: the settings of the program itself.

use std::path::PathBuf;

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};

use crate::{Settings, home};

/// The `[legion]` section. `docs/config.md` says what each setting is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Legion {
    /// Where the database file is.
    #[serde(deserialize_with = "place")]
    pub db: PathBuf,
    /// The name of the team's PA.
    #[serde(deserialize_with = "name")]
    pub pa: String,
    /// Whether this machine shares the team's memory with the team's other machines.
    #[serde(deserialize_with = "yes_or_no")]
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

/// A full path. A blank one is a setting left out.
fn place<'de, D: Deserializer<'de>>(from: D) -> Result<PathBuf, D::Error> {
    let typed = String::deserialize(from)?;
    let place = PathBuf::from(&typed);
    if typed.trim().is_empty() {
        Ok(Legion::default().db)
    } else if place.is_absolute() {
        Ok(place)
    } else {
        Err(D::Error::custom(format!("`{typed}` is not a full path")))
    }
}

/// A name. A blank one is a setting left out.
fn name<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    let typed = String::deserialize(from)?;
    Ok(if typed.trim().is_empty() {
        Legion::default().pa
    } else {
        typed
    })
}

/// A yes or a no. A blank one is a setting left out.
fn yes_or_no<'de, D: Deserializer<'de>>(from: D) -> Result<bool, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged, expecting = "expected true or false")]
    enum Typed {
        Is(bool),
        Text(String),
    }
    match Typed::deserialize(from)? {
        Typed::Is(yes) => Ok(yes),
        Typed::Text(text) if text.trim().is_empty() => Ok(Legion::default().mesh),
        Typed::Text(text) => Err(D::Error::custom(format!("`{text}` is not true or false"))),
    }
}

/// The machine's name as a PA's name: `Puck.local` is `puck`.
fn machine(host: &str) -> String {
    host.split('.').next().unwrap_or(host).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::Legion;

    #[test]
    fn a_blank_setting_takes_its_default() {
        let blank: Legion = toml_edit::de::from_str("db = \"\"\npa = \" \"\nmesh = \"\"").unwrap();
        assert_eq!(blank, Legion::default());
    }

    #[test]
    fn a_machine_name_loses_its_domain_and_capitals() {
        assert_eq!(super::machine("Puck.local"), "puck");
    }
}
