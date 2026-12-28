//! A person sets legion up on a new machine, and legion starts with what they said.

use std::collections::HashMap;

use legion_config::{Config, Legion, Part, Settings};

#[test]
fn a_person_sets_legion_up() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(".legion").join("legion.toml");
    let db = dir.path().join("team.db");

    // Given a machine with no config file, when a person does not want the defaults, names the
    // PA, says where the database goes, and shares with the team
    let typed = format!("no\njarvis\n{}\nyes\n", db.display());
    let config = Config::gather(&[Part::of::<Legion>()]).unwrap();
    let changes = legion_init::ask(&config, &mut typed.as_bytes(), &mut Vec::new()).unwrap();
    config.write(&file, &changes).unwrap();

    // Then legion starts with those settings, and the store saves in full
    rannoch_settings::load(&file).unwrap();
    let pa = "jarvis".to_owned();
    assert_eq!(Legion::read(), Legion { db, pa, mesh: true });
    let store: HashMap<String, String> = rannoch_settings::section("store");
    assert_eq!(store["synchronous"], "full");
}
