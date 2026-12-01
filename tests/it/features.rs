//! (local) This machine's default build leaves all four optional modules out (upstream AC22 keeps
//! them in): `cargo build` gives the launcher without the mouse, sharing, Remote and Rider MCP.

const MANIFEST: &str = include_str!("../../Cargo.toml");

/// The names in `[features]`'s `default = [...]` line.
fn default_features() -> Vec<&'static str> {
    let line = MANIFEST
        .lines()
        .skip_while(|l| l.trim() != "[features]")
        .find(|l| l.split_once('=').is_some_and(|(k, _)| k.trim() == "default"))
        .unwrap();
    line.split('"').skip(1).step_by(2).collect()
}

#[test]
fn the_default_build_leaves_all_four_modules_out() {
    let names = default_features();
    for module in ["mouse", "sharing", "remote", "rider-mcp"] {
        assert!(!names.contains(&module), "{module} is in this machine's default build: {names:?}");
    }
}
