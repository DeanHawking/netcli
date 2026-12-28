//! The interfaces that a configuration has, and what their names tell.
use super::tree::Node;
use std::collections::BTreeMap;

/// Prefixes of interface names and where the configuration has them.
const KINDS: [(&str, &str); 5] = [
    ("br", "bridge"),
    ("eth", "ethernet"),
    ("pppoe", "pppoe"),
    ("wg", "wireguard"),
    ("wlan", "wireless"),
];

/// Names that OpenWrt gives to Ethernet ports, also with a number behind them.
/// Only `eth` never comes without.
const PORTS: [&str; 14] = [
    "eth", "ethernet", "extsw", "fibre", "game", "internet", "lan", "port", "sfp", "sfp-lan",
    "sfp-wan", "sw-eth", "swp", "wan",
];

/// `eth0`, `lan1`, `wan`
pub fn is_port(name: &str) -> bool {
    let prefix = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let number = &name[prefix.len()..];
    let fits = match number {
        "" => prefix != "eth",
        "0" => true,
        _ => number.len() <= 3 && !number.starts_with('0'),
    };
    PORTS.contains(&prefix) && fits
}

pub fn is_kind(word: &str) -> bool {
    KINDS.iter().any(|(_, kind)| *kind == word)
}

/// `ethernet` for `eth0`, `eth0.10` and `lan1`.
pub fn kind_of(name: &str) -> Option<&'static str> {
    let port = name.split('.').next()?;
    if is_port(port) {
        return Some("ethernet");
    }
    let prefix = port.trim_end_matches(|c: char| c.is_ascii_digit());
    let (_, kind) = KINDS.iter().find(|(p, _)| *p == prefix)?;
    Some(kind)
}

pub fn is_wireless(name: &str) -> bool {
    kind_of(name) == Some("wireless")
}

/// The interfaces of the configuration, VLANs included.
pub fn configured(tree: &Node) -> BTreeMap<String, &Node> {
    let mut found = BTreeMap::new();
    let all = tree.get("interfaces");
    for (_, kind) in KINDS {
        let Some(instances) = all.and_then(|i| i.get(kind)) else {
            continue;
        };
        for (name, config) in instances.children() {
            found.insert(name.clone(), config);
            for (vid, config) in config.get("vif").into_iter().flat_map(Node::children) {
                found.insert(format!("{name}.{vid}"), config);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_of_home_routers_are_ethernet() {
        for name in ["eth0", "lan", "lan1", "wan", "wan.7", "sfp-wan", "swp12"] {
            assert_eq!(kind_of(name), Some("ethernet"), "{name}");
        }
        for name in [
            "eth", "eth01", "lan1x", "wlan0", "br-lan", "lo", "lan1000", "",
        ] {
            assert!(!is_port(name), "{name}");
        }
        assert_eq!(kind_of("br0"), Some("bridge"));
        assert!(is_wireless("wlan0") && !is_wireless("lan0"));
    }
}
