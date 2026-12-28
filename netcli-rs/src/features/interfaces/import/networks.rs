//! Which interface of the tree a network of OpenWrt has become.
use super::uci6;
use crate::config::tree::Node;
use crate::features::interfaces::model::{device, interfaces, InterfaceKind};
use crate::features::interfaces::uci::section_name;
use crate::uci::{Options, Section};

/// What a network of OpenWrt is in the tree.
#[derive(Debug, PartialEq)]
pub enum Network {
    Interface(String),
    /// It has no traffic of its own.
    Nothing,
    /// It is not in the tree.
    Missing,
}

/// The interface of the tree that takes over a section, for other features.
pub fn network(sections: &[Section], tree: &Node, id: &str) -> Network {
    let Some(section) = sections.iter().find(|s| s.id == id) else {
        return Network::Nothing;
    };
    let on = section.values("device").first().map_or("", String::as_str);
    let all = interfaces(tree);
    let own = |id: &str| {
        let ours = |name: &str| section_name(sections, tree, name) == id;
        all.iter().find(|i| !i.member && ours(&i.name))
    };
    if let Some(i) = own(id) {
        return Network::Interface(i.name.clone());
    }
    if Options::of(section).is_on("disabled", false) || on == "lo" {
        return Network::Nothing;
    }
    if !uci6::is_client(section) {
        return Network::Missing;
    }
    // a DHCPv6 client is part of the interface below it
    if let Some(other) = on.strip_prefix('@') {
        return network(sections, tree, other);
    }
    let same = |s: &&Section| s.is("device", on) && !uci6::is_client(s) && s.id != id;
    if let Some(i) = sections.iter().filter(same).find_map(|s| own(&s.id)) {
        return Network::Interface(i.name.clone());
    }
    match all.iter().find(|i| device(tree, &i.name) == on) {
        Some(i) if uci6::wants_client(i.config) => Network::Interface(i.name.clone()),
        Some(i) if i.kind == InterfaceKind::Ethernet => Network::Nothing,
        _ => Network::Missing,
    }
}
