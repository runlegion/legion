//! The agents are read from the config file.

use legion_config::{Agent, agents};

#[test]
fn the_agents_are_read_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("legion.toml");
    let text = "[[agent]]\nname = \"kessel\"\nfolder = \"/a\"\n\n[[agent]]\nname = \"smugglr\"\nfolder = \"/b\"\n";
    std::fs::write(&file, text).unwrap();

    rannoch_settings::load(&file).unwrap();

    let agent = |name: &str, folder: &str| Agent {
        name: name.into(),
        folder: folder.into(),
    };
    assert_eq!(agents(), [agent("kessel", "/a"), agent("smugglr", "/b")]);
}
