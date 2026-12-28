//! Which radios there are.
use crate::config::tree::{instances, value, Node};
use crate::system::runner::Env;
use std::fs;

/// The radios that OpenWrt has found.
pub fn radios(env: &Env) -> Vec<String> {
    let text = fs::read_to_string(env.paths.uci("wireless")).unwrap_or_default();
    let names = text.lines().filter_map(|line| {
        let name = line.trim().strip_prefix("config wifi-device")?;
        Some(name.trim().trim_matches(['\'', '"']).to_string())
    });
    names.filter(|n| !n.is_empty()).collect()
}

/// The radios that a tree uses, and where.
fn used(tree: &Node) -> Vec<(String, &str)> {
    let networks = instances(tree, "interfaces wireless").into_iter();
    let of_networks = networks
        .filter_map(|(name, c)| Some((format!("interfaces wireless {name}"), value(c, "radio")?)));
    let own = instances(tree, "system wireless radio").into_iter();
    let own = own.map(|(radio, _)| (format!("system wireless radio {radio}"), radio));
    of_networks.chain(own).collect()
}

/// Refuses a new use of a radio that the router does not have.
pub fn check(env: &Env, old: &Node, new: &Node) -> Result<(), String> {
    let before = used(old);
    let there = radios(env);
    for (path, radio) in used(new) {
        let is_new = !before.iter().any(|(p, r)| *p == path && *r == radio);
        if is_new && !there.iter().any(|r| r == radio) {
            let there = match there.is_empty() {
                true => "OpenWrt has found no WiFi radio here".into(),
                false => format!("this router has {}", there.join(", ")),
            };
            return Err(format!("[{path}] there is no '{radio}': {there}"));
        }
    }
    Ok(())
}
