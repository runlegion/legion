//! The agents are read from the config file.

use legion_config::{Agent, agents};

#[test]
fn the_agents_are_read_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("legion.toml");
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    let text = format!(
        "[[agent]]\nname = \"kessel\"\nfolder = '{}'\n\n[[agent]]\nname = \"smugglr\"\nfolder = '{}'\n",
        a.display(),
        b.display()
    );
    std::fs::write(&file, text).unwrap();

    rannoch_settings::load(&file).unwrap();

    let agent = |name: &str, folder| Agent {
        name: name.into(),
        folder,
    };
    assert_eq!(agents(), [agent("kessel", a), agent("smugglr", b)]);
}
