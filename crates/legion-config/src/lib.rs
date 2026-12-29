//! Legion's config file, made of sections that each crate brings.
//!
//! A crate with settings implements [`Settings`] on its own type: the section's name, the
//! defaults, and a `questions.toml` beside its code. The program lists those crates once, as
//! [`Part`]s, and [`Config::gather`] joins them. `rannoch-settings` loads the file and reads it;
//! this crate writes it.
//!
//! ```
//! use legion_config::{Config, Legion, Part};
//!
//! let config = Config::gather(&[Part::of::<Legion>()])?;
//! assert_eq!(config.groups()[0].name, "the basics");
//! # Ok::<(), legion_config::Error>(())
//! ```

mod agent;
mod legion;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fmt, fs, io};

use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table};

pub use agent::{Agent, agents};
pub use legion::Legion;

/// Why the config could not be gathered or written.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A crate's `questions.toml` does not read as questions.
    #[error("the questions for `[{0}]` could not be read: {1}")]
    Questions(&'static str, toml_edit::de::Error),
    /// A crate's settings cannot be written as TOML.
    #[error("the settings of `[{0}]` cannot be written as TOML: {1}")]
    Settings(&'static str, toml_edit::ser::Error),
    /// A question names a setting its crate does not have, or one that cannot be asked for.
    #[error("the question for `{0}` in `[{1}]` fits no setting")]
    NoSetting(String, &'static str),
    /// Two crates bring the same section.
    #[error("two crates bring the section `[{0}]`")]
    Twice(&'static str),
    /// The config file is there and is not valid TOML. It is left as it was.
    #[error("the config file is not valid TOML: {0}")]
    Toml(#[from] toml_edit::TomlError),
    /// The config file has a value where a section belongs. It is left as it was.
    #[error("`{0}` in the config file is not a section")]
    NotASection(String),
    /// A value in the config file is wrong.
    #[error("line {line} of the config file, in `{section}`: {problem}")]
    Wrong {
        /// The section it is in.
        section: String,
        /// The line it is on.
        line: usize,
        /// What is wrong with it.
        problem: String,
    },
    /// The config file could not be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// One crate's settings: its section of the config file. `Default` is each setting's default.
pub trait Settings: Default + Serialize + DeserializeOwned {
    /// The section's name.
    const SECTION: &'static str;
    /// The crate's `questions.toml`.
    const QUESTIONS: &'static str;

    /// The settings from the file `rannoch_settings::load` loaded, or their defaults.
    #[must_use]
    fn read() -> Self {
        rannoch_settings::section(Self::SECTION)
    }
}

/// What a crate brings to the config.
#[derive(Debug, Clone, Copy)]
pub struct Part {
    section: &'static str,
    questions: &'static str,
    now: fn() -> Result<DocumentMut, toml_edit::ser::Error>,
    default: fn() -> Result<DocumentMut, toml_edit::ser::Error>,
    fits: Fits,
}

impl Part {
    /// The part whose settings are `T`.
    #[must_use]
    pub const fn of<T: Settings>() -> Self {
        Self {
            section: T::SECTION,
            questions: T::QUESTIONS,
            now: || toml_edit::ser::to_document(&T::read()),
            default: || toml_edit::ser::to_document(&T::default()),
            fits: fits::<T>,
        }
    }
}

/// A `questions.toml`.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
struct File {
    name: String,
    question: Vec<Asked>,
    #[serde(default)]
    when_missing: Vec<Preset>,
}

/// One question in a `questions.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    key: String,
    ask: String,
    show: Option<String>,
    #[serde(default)]
    path: bool,
}

/// A value written without asking when the config file does not have it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    section: String,
    key: String,
    value: String,
}

/// A setting's value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// Any text.
    Text(String),
    /// A full path.
    Path(String),
    /// A yes or a no.
    YesNo(bool),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Text(text) | Self::Path(text) => text,
            Self::YesNo(true) => "yes",
            Self::YesNo(false) => "no",
        })
    }
}

/// One crate's questions.
#[derive(Debug, Clone)]
pub struct Group {
    /// The section its answers go in.
    pub section: &'static str,
    /// What a person calls these settings.
    pub name: String,
    /// The questions, in order.
    pub questions: Vec<Question>,
}

/// One question.
#[derive(Debug, Clone)]
pub struct Question {
    /// The setting it sets.
    pub key: String,
    /// The question itself.
    pub ask: String,
    /// The setting's name in the summary, when it belongs there.
    pub show: Option<String>,
    /// The setting's value now.
    pub now: Value,
}

/// A setting to change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The section it is in.
    pub section: &'static str,
    /// The setting.
    pub key: String,
    /// Its new value.
    pub to: Value,
}

/// Every crate's part of the config, joined.
#[derive(Debug, Clone)]
pub struct Config {
    groups: Vec<Group>,
    presets: Vec<Preset>,
    all_default: bool,
}

impl Config {
    /// Joins `parts`, with each setting's value from the file `rannoch_settings::load` loaded.
    ///
    /// # Errors
    ///
    /// When two parts bring one section, or a part's questions do not fit its settings.
    pub fn gather(parts: &[Part]) -> Result<Self, Error> {
        let mut seen = HashSet::new();
        let mut config = Self {
            groups: Vec::new(),
            presets: Vec::new(),
            all_default: true,
        };
        for part in parts {
            let section = part.section;
            if !seen.insert(section) {
                return Err(Error::Twice(section));
            }
            let file: File = toml_edit::de::from_str(part.questions)
                .map_err(|e| Error::Questions(section, e))?;
            let settings = |e| Error::Settings(section, e);
            let now = (part.now)().map_err(settings)?;
            let default = (part.default)().map_err(settings)?;
            config.all_default &= now.to_string() == default.to_string();
            let mut questions = Vec::new();
            for asked in file.question {
                let Some(now) = held(&now, &asked) else {
                    return Err(Error::NoSetting(asked.key, section));
                };
                questions.push(Question {
                    key: asked.key,
                    ask: asked.ask,
                    show: asked.show,
                    now,
                });
            }
            config.groups.push(Group {
                section,
                name: file.name,
                questions,
            });
            config.presets.extend(file.when_missing);
        }
        Ok(config)
    }

    /// Each crate's questions, in the order the parts were given.
    #[must_use]
    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    /// Whether every setting is at its default.
    #[must_use]
    pub fn all_default(&self) -> bool {
        self.all_default
    }

    /// Writes `changes` into the config file at `file`, then each value set without asking that
    /// the file does not have. The rest of the file is left as it is, so a setting nobody changed
    /// follows the default in the code.
    ///
    /// # Errors
    ///
    /// When the config file is not valid TOML, or cannot be read or written.
    pub fn write(&self, file: &Path, changes: &[Change]) -> Result<(), Error> {
        let before = match fs::read_to_string(file) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.into()),
        };
        let mut doc: DocumentMut = before.parse()?;
        for change in changes {
            let to = match &change.to {
                Value::Text(text) | Value::Path(text) => text.as_str().into(),
                Value::YesNo(yes) => (*yes).into(),
            };
            set(section(&mut doc, change.section)?, &change.key, to);
        }
        for preset in &self.presets {
            let section = section(&mut doc, &preset.section)?;
            if !section.contains_key(&preset.key) {
                set(section, &preset.key, preset.value.as_str().into());
            }
        }
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        Ok(fs::write(file, ended_as(&before, doc.to_string()))?)
    }
}

/// Rannoch's sections, as its README lists them.
const RANNOCH: &[&str] = &["store", "queue", "lane", "flow", "graph", "events-log"];

/// Checks the config file at `file` before legion starts: that it is TOML, that every section is
/// one legion or rannoch has, and that each part's section and the agents read as what they are.
/// A section left out is right. What is inside rannoch's own sections is not checked.
///
/// # Errors
///
/// One thing that is wrong, with its line.
pub fn check(file: &Path, parts: &[Part]) -> Result<(), Error> {
    let text = fs::read_to_string(file)?;
    let doc = toml_edit::Document::parse(text.as_str())?;
    for (name, _) in doc.iter() {
        let ours = name == "agent" || parts.iter().any(|part| part.section == name);
        if !ours && !RANNOCH.contains(&name) {
            let key = doc.get_key_value(name).and_then(|(key, _)| key.span());
            return Err(Error::Wrong {
                section: name.to_owned(),
                line: line(&text, key.map_or(0, |span| span.start)),
                problem: "there is no such section".to_owned(),
            });
        }
    }
    for part in parts {
        if let Some(item) = doc.get(part.section) {
            fit(&text, part.section, item, part.fits)?;
        }
    }
    match doc.get("agent") {
        Some(Item::ArrayOfTables(agents)) => {
            for agent in agents {
                fit(&text, "agent", &Item::Table(agent.clone()), fits::<Agent>)?;
            }
        }
        Some(item) => fit(&text, "agent", item, fits::<Vec<Agent>>)?,
        None => {}
    }
    Ok(())
}

/// Checks one `item` of `section`, and names the line in `text` that is wrong.
fn fit(text: &str, section: &str, item: &Item, fits: Fits) -> Result<(), Error> {
    let start = item.span().map_or(0, |span| span.start);
    let value = item
        .clone()
        .into_value()
        .map_err(|_| Error::NotASection(section.to_owned()))?;
    fits(value).map_err(|e| {
        let at = e.span().map_or(start, |span| span.start);
        Error::Wrong {
            section: section.to_owned(),
            line: line(text, at),
            problem: e.message().to_owned(),
        }
    })
}

/// The line of `text` that the byte `at` is on.
fn line(text: &str, at: usize) -> usize {
    text[..at].matches('\n').count() + 1
}

/// Whether a value reads as what it should be.
type Fits = fn(toml_edit::Value) -> Result<(), toml_edit::de::Error>;

/// Whether `value` reads as a `T`.
fn fits<T: DeserializeOwned>(value: toml_edit::Value) -> Result<(), toml_edit::de::Error> {
    T::deserialize(value.into_deserializer()).map(drop)
}

/// Where the config file is: `.legion/legion.toml` in the home folder.
#[must_use]
pub fn file() -> PathBuf {
    home().join("legion.toml")
}

/// Legion's folder in the home folder.
fn home() -> PathBuf {
    env::home_dir().unwrap_or_default().join(".legion")
}

/// `after`, with the line ends that `before` had. The TOML writer ends every line its own way.
fn ended_as(before: &str, mut after: String) -> String {
    if !before.is_empty() && !before.ends_with('\n') && after.ends_with('\n') {
        after.pop();
    }
    if before.contains("\r\n") {
        after = after.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    after
}

/// The value `settings` holds for the setting `asked` is about.
fn held(settings: &DocumentMut, asked: &Asked) -> Option<Value> {
    let item = settings.get(&asked.key)?;
    match (item.as_str(), item.as_bool()) {
        (Some(text), _) if asked.path => Some(Value::Path(text.to_owned())),
        (Some(text), _) => Some(Value::Text(text.to_owned())),
        (None, Some(yes)) if !asked.path => Some(Value::YesNo(yes)),
        _ => None,
    }
}

/// The section `name`, made when the file has none.
fn section<'a>(doc: &'a mut DocumentMut, name: &str) -> Result<&'a mut Table, Error> {
    doc.entry(name)
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| Error::NotASection(name.to_owned()))
}

/// Sets `key`. A value already there is replaced in place, so the comments around it stay.
fn set(table: &mut Table, key: &str, mut to: toml_edit::Value) {
    if let Some(old) = table.get_mut(key).and_then(Item::as_value_mut) {
        *to.decor_mut() = old.decor().clone();
        *old = to;
    } else {
        table.insert(key, Item::Value(to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crate whose question names a setting it does not have.
    #[derive(Default, Serialize, Deserialize)]
    struct Stray {
        on: bool,
    }

    impl Settings for Stray {
        const SECTION: &'static str = "stray";
        const QUESTIONS: &'static str =
            "name = \"stray\"\nquestion = [{ key = \"off\", ask = \"Off?\" }]";
    }

    /// A crate whose question calls a yes or no a path.
    #[derive(Default, Serialize, Deserialize)]
    struct Mixed {
        on: bool,
    }

    impl Settings for Mixed {
        const SECTION: &'static str = "mixed";
        const QUESTIONS: &'static str =
            "name = \"mixed\"\nquestion = [{ key = \"on\", ask = \"On?\", path = true }]";
    }

    /// A crate with one yes or no.
    #[derive(Default, Serialize, Deserialize)]
    struct Watch {
        on: bool,
    }

    impl Settings for Watch {
        const SECTION: &'static str = "watch";
        const QUESTIONS: &'static str =
            "name = \"watch\"\nquestion = [{ key = \"on\", ask = \"On?\" }]";
    }

    fn written(before: Option<&str>, changes: &[Change]) -> (Result<(), Error>, String) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("legion.toml");
        if let Some(before) = before {
            fs::write(&file, before).unwrap();
        }
        let config = Config::gather(&[Part::of::<Legion>()]).unwrap();
        let done = config.write(&file, changes);
        (done, fs::read_to_string(&file).unwrap())
    }

    fn jarvis() -> Change {
        Change {
            section: "legion",
            key: "pa".into(),
            to: Value::Text("jarvis".into()),
        }
    }

    #[test]
    fn parts_join_in_order_with_the_values_they_hold() {
        let config = Config::gather(&[Part::of::<Watch>(), Part::of::<Legion>()]).unwrap();
        let sections: Vec<_> = config.groups().iter().map(|group| group.section).collect();
        assert_eq!(sections, ["watch", "legion"]);
        assert_eq!(config.groups()[0].questions[0].now, Value::YesNo(false));
        assert!(matches!(
            config.groups()[1].questions[1].now,
            Value::Path(_)
        ));
        assert!(config.all_default());
    }

    #[test]
    fn a_yes_or_no_cannot_be_asked_for_as_a_path() {
        let gathered = Config::gather(&[Part::of::<Mixed>()]);
        assert!(matches!(gathered, Err(Error::NoSetting(key, "mixed")) if key == "on"));
    }

    #[test]
    fn a_yes_is_shown_as_yes_and_written_as_true() {
        let yes = Value::YesNo(true);
        assert_eq!(yes.to_string(), "yes");
        let mesh = Change {
            section: "legion",
            key: "mesh".into(),
            to: yes,
        };
        let (done, after) = written(None, &[mesh]);
        done.unwrap();
        assert!(after.contains("mesh = true"), "{after}");
    }

    #[test]
    fn two_crates_cannot_bring_one_section() {
        let parts = [Part::of::<Legion>(), Part::of::<Legion>()];
        assert!(matches!(
            Config::gather(&parts),
            Err(Error::Twice("legion"))
        ));
    }

    #[test]
    fn a_question_must_fit_a_setting() {
        let gathered = Config::gather(&[Part::of::<Stray>()]);
        assert!(matches!(gathered, Err(Error::NoSetting(key, "stray")) if key == "off"));
    }

    #[test]
    fn defaults_are_not_written() {
        let (done, after) = written(None, &[]);
        done.unwrap();
        assert_eq!(after, "[store]\nsynchronous = \"full\"\n");
    }

    #[test]
    fn a_change_touches_one_value_and_nothing_else() {
        let before = "# ours\n[legion]\nmesh = false\n\n# its name\npa   = \"puck\" # for now\n\n[store]\nsynchronous = \"normal\"\n";
        let (done, after) = written(Some(before), &[jarvis()]);
        done.unwrap();
        assert_eq!(after, before.replace("puck", "jarvis"));
    }

    /// A full path on this system.
    const ROOT: &str = if cfg!(windows) { "C:/a" } else { "/a" };

    fn checked(text: &str) -> Result<(), String> {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("legion.toml");
        fs::write(&file, text).unwrap();
        check(&file, &[Part::of::<Legion>()]).map_err(|e| e.to_string())
    }

    #[test]
    fn the_file_keeps_its_line_ends() {
        let before = "[legion]\r\npa = \"puck\"\r\n\r\n[store]\r\nsynchronous = \"full\"";
        let (done, after) = written(Some(before), &[jarvis()]);
        done.unwrap();
        assert_eq!(after, before.replace("puck", "jarvis"));
    }

    #[test]
    fn a_setting_left_out_passes_the_check() {
        checked("[legion]\npa = \"puck\"\n").unwrap();
        checked("").unwrap();
    }

    #[test]
    fn a_wrong_value_is_named_with_its_line() {
        let wrong = checked("[legion]\npa = \"puck\"\nmesh = \"sometimes\"\n").unwrap_err();
        assert!(
            wrong.starts_with("line 3 of the config file, in `legion`"),
            "{wrong}"
        );
    }

    #[test]
    fn a_path_that_is_not_full_is_named_with_its_line() {
        let wrong = checked("[legion]\ndb = \"team.db\"\n").unwrap_err();
        assert!(
            wrong.starts_with("line 2 ") && wrong.contains("team.db"),
            "{wrong}"
        );
        let wrong = checked("[[agent]]\nname = \"a\"\nfolder = \"\"\n").unwrap_err();
        assert!(wrong.starts_with("line 3 "), "{wrong}");
    }

    #[test]
    fn an_agent_with_a_blank_name_is_refused() {
        checked(&format!("[[agent]]\nname = \" \"\nfolder = \"{ROOT}\"\n")).unwrap_err();
    }

    #[test]
    fn a_misspelled_setting_is_named_with_its_line() {
        let wrong = checked("[legion]\n\nmehs = true\n").unwrap_err();
        assert!(
            wrong.starts_with("line 3 ") && wrong.contains("mehs"),
            "{wrong}"
        );
    }

    #[test]
    fn a_misspelled_section_is_named_with_its_line() {
        let wrong = checked("[store]\nsynchronous = \"full\"\n\n[[agents]]\n").unwrap_err();
        assert!(
            wrong.starts_with("line 4 of the config file, in `agents`"),
            "{wrong}"
        );
    }

    #[test]
    fn an_agent_in_single_brackets_is_refused() {
        checked(&format!("[agent]\nname = \"a\"\nfolder = \"{ROOT}\"\n")).unwrap_err();
    }

    #[test]
    fn an_agent_with_no_folder_is_named_with_its_line() {
        let text =
            format!("[[agent]]\nname = \"a\"\nfolder = \"{ROOT}\"\n\n[[agent]]\nname = \"b\"\n");
        let wrong = checked(&text).unwrap_err();
        assert!(
            wrong.starts_with("line 5 ") && wrong.contains("folder"),
            "{wrong}"
        );
    }

    #[test]
    fn a_file_that_is_not_toml_is_left_as_it_was() {
        let (done, after) = written(Some("[legion\npa = "), &[jarvis()]);
        assert!(matches!(done, Err(Error::Toml(_))));
        assert_eq!(after, "[legion\npa = ");
    }
}
