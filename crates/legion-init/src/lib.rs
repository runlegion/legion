//! Asks a person for legion's settings.
//!
//! It shows the settings people care about and asks whether to keep them. Only a person who says
//! no is asked more, one crate's settings at a time.

use std::env;
use std::io::{self, BufRead, Write};
use std::path::{self, PathBuf};

use legion_config::{Change, Config, Value};

/// Asks a person about `config`, and gives what they changed. An empty answer keeps what is
/// shown.
///
/// # Errors
///
/// When `input` ends before the last answer, or either end fails.
pub fn ask(
    config: &Config,
    input: &mut impl BufRead,
    out: &mut impl Write,
) -> io::Result<Vec<Change>> {
    let groups = config.groups();
    for question in groups.iter().flat_map(|group| &group.questions) {
        if let Some(show) = &question.show {
            writeln!(out, "{show:<12}{}", question.now)?;
        }
    }
    let keep = if config.all_default() {
        "Use defaults?"
    } else {
        "Keep these?"
    };
    let mut changes = Vec::new();
    if yes(input, out, keep, true)? {
        return Ok(changes);
    }
    for group in groups {
        let change = format!("Change {}?", group.name);
        if groups.len() > 1 && !yes(input, out, &change, false)? {
            continue;
        }
        for question in &group.questions {
            let to = answer(input, out, &question.ask, &question.now)?;
            if to != question.now {
                changes.push(Change {
                    section: group.section,
                    key: question.key.clone(),
                    to,
                });
            }
        }
    }
    Ok(changes)
}

/// The answer to one question, of the same kind as `now`.
fn answer(
    input: &mut impl BufRead,
    out: &mut impl Write,
    ask: &str,
    now: &Value,
) -> io::Result<Value> {
    Ok(match now {
        Value::Text(now) => Value::Text(line(input, out, ask, now)?),
        Value::Path(now) => {
            let typed = line(input, out, ask, now)?;
            if typed == *now {
                return Ok(Value::Path(typed));
            }
            let full = path::absolute(from_home(&typed))?;
            let text = full.into_os_string().into_string();
            Value::Path(text.map_err(|_| io::Error::from(io::ErrorKind::InvalidData))?)
        }
        Value::YesNo(now) => Value::YesNo(yes(input, out, ask, *now)?),
    })
}

/// One line from the person, or `now` when it is empty.
fn line(
    input: &mut impl BufRead,
    out: &mut impl Write,
    ask: &str,
    now: &str,
) -> io::Result<String> {
    write!(out, "{ask} [{now}] ")?;
    out.flush()?;
    let mut typed = String::new();
    if input.read_line(&mut typed)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let typed = typed.trim();
    Ok(if typed.is_empty() { now } else { typed }.to_owned())
}

/// A yes or a no, asked again until it is one.
fn yes(input: &mut impl BufRead, out: &mut impl Write, ask: &str, now: bool) -> io::Result<bool> {
    loop {
        let typed = line(input, out, ask, if now { "yes" } else { "no" })?;
        match typed.to_lowercase().as_str() {
            "y" | "yes" => return Ok(true),
            "n" | "no" => return Ok(false),
            _ => writeln!(out, "Please answer yes or no.")?,
        }
    }
}

/// `typed`, with a leading `~/` as the home folder: no shell expands what is typed at a question.
fn from_home(typed: &str) -> PathBuf {
    match (typed.strip_prefix("~/"), env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(typed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use legion_config::{Legion, Part, Settings};
    use serde::{Deserialize, Serialize};

    /// A second crate's settings.
    #[derive(Default, Serialize, Deserialize)]
    struct Watch {
        on: bool,
    }

    impl Settings for Watch {
        const SECTION: &'static str = "watch";
        const QUESTIONS: &'static str =
            "name = \"watch\"\nquestion = [{ key = \"on\", ask = \"Wake agents?\" }]";
    }

    fn asked(parts: &[Part], typed: &str) -> io::Result<Vec<Change>> {
        let config = Config::gather(parts).unwrap();
        ask(&config, &mut typed.as_bytes(), &mut Vec::new())
    }

    #[test]
    fn enter_takes_the_defaults_and_changes_nothing() {
        assert_eq!(asked(&[Part::of::<Legion>()], "\n").unwrap(), []);
    }

    #[test]
    fn only_the_chosen_crates_settings_are_asked() {
        let parts = [Part::of::<Legion>(), Part::of::<Watch>()];
        let change = Change {
            section: "watch",
            key: "on".into(),
            to: Value::YesNo(true),
        };
        assert_eq!(asked(&parts, "no\n\nyes\nyes\n").unwrap(), [change]);
    }

    #[test]
    fn a_yes_or_no_is_asked_again_until_it_is_one() {
        let changes = asked(&[Part::of::<Watch>()], "no\nmaybe\nY\n").unwrap();
        assert_eq!(changes[0].to, Value::YesNo(true));
    }

    #[test]
    fn a_person_who_leaves_early_changes_nothing() {
        let left = asked(&[Part::of::<Legion>()], "no\njarvis\n").unwrap_err();
        assert_eq!(left.kind(), io::ErrorKind::UnexpectedEof);
    }

    #[test]
    fn a_typed_tilde_is_the_home_folder() {
        let home = env::home_dir().unwrap().join("team.db");
        let change = Change {
            section: "legion",
            key: "db".into(),
            to: Value::Path(home.display().to_string()),
        };
        let changes = asked(&[Part::of::<Legion>()], "no\n\n~/team.db\n\n").unwrap();
        assert_eq!(changes, [change]);
    }

    #[test]
    fn enter_keeps_a_path_as_it_is_written() {
        let now = Value::Path("/tmp/./team.db".into());
        let kept = answer(&mut "\n".as_bytes(), &mut Vec::new(), "Where?", &now).unwrap();
        assert_eq!(kept, now);
    }
}
