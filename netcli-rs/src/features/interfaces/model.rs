//! The interfaces of the tree, as netifd needs to know them.
use crate::config::address::Cidr;
use crate::config::interfaces::is_port;
use crate::config::tree::{at, instances, value, values, Node};
use crate::uci::Section;

/// What an interface is made of.
#[derive(Clone, Copy, PartialEq)]
pub enum InterfaceKind<'a> {
    Ethernet,
    Bridge {
        vlan_aware: bool,
    },
    Vlan {
        parent: &'a str,
        vid: &'a str,
    },
    Pppoe,
    Wireguard,
    /// The network that a radio offers or joins.
    Wireless,
}

impl InterfaceKind<'_> {
    /// Made by netifd, not a port or something on top of one.
    pub fn is_tunnel(self) -> bool {
        matches!(self, InterfaceKind::Pppoe | InterfaceKind::Wireguard)
    }
}

/// An interface of the tree.
pub struct Interface<'a> {
    /// `eth0`, `eth0.10`, `br0`, `br0.10`, `pppoe0`, `wg0`, `wlan0`
    pub name: String,
    pub path: String,
    pub config: &'a Node,
    /// What carries its addresses. Not `name` for a VLAN-aware bridge: such a
    /// bridge itself is in VLAN 1, which netifd only offers as `br0.1`.
    pub device: String,
    pub kind: InterfaceKind<'a>,
    /// Belongs to a bridge.
    pub member: bool,
    pub disabled: bool,
}

impl Interface<'_> {
    /// The section it is configured in: `owner`, or a new one.
    pub fn section_id(&self, owner: Option<&Section>) -> String {
        owner.map_or(new_id(&self.name), |s| s.id.clone())
    }
}

/// Section name of an interface that takes over none. OpenWrt has sections
/// `lan` and `wan`, so ports of this name get another one.
pub fn new_id(name: &str) -> String {
    let id = name.replace(['.', '-'], "_");
    match is_port(name.split('.').next().unwrap_or_default()) && !name.starts_with("eth") {
        true => format!("port_{id}"),
        false => id,
    }
}

/// All interfaces of the tree, including VLANs.
pub fn interfaces(tree: &Node) -> Vec<Interface<'_>> {
    let members = members(tree);
    let is_member = |name: &str| members.iter().any(|m| m.port == name);
    let mut found = Vec::new();
    for word in ["ethernet", "bridge", "pppoe", "wireguard", "wireless"] {
        for (name, config) in instances(tree, &format!("interfaces {word}")) {
            let disabled = config.get("disable").is_some();
            let vlan_aware = config.get("enable-vlan").is_some();
            found.push(Interface {
                name: name.into(),
                path: format!("interfaces {word} {name}"),
                config,
                device: device(tree, name),
                kind: match word {
                    "ethernet" => InterfaceKind::Ethernet,
                    "bridge" => InterfaceKind::Bridge { vlan_aware },
                    "pppoe" => InterfaceKind::Pppoe,
                    "wireguard" => InterfaceKind::Wireguard,
                    _ => InterfaceKind::Wireless,
                },
                member: is_member(name),
                disabled,
            });
            for (vid, config) in instances(config, "vif") {
                let vif = format!("{name}.{vid}");
                found.push(Interface {
                    path: format!("interfaces {word} {name} vif {vid}"),
                    config,
                    device: vif.clone(),
                    kind: InterfaceKind::Vlan { parent: name, vid },
                    member: is_member(&vif),
                    disabled: disabled || config.get("disable").is_some(),
                    name: vif,
                });
            }
        }
    }
    found
}

/// The interfaces of a tree, for advice.
pub struct Overview<'a> {
    pub tree: &'a Node,
    pub all: Vec<Interface<'a>>,
}

impl<'a> Overview<'a> {
    pub fn of(tree: &'a Node) -> Overview<'a> {
        Overview {
            tree,
            all: interfaces(tree),
        }
    }

    pub fn get(&self, name: &str) -> Option<&Interface<'a>> {
        self.all.iter().find(|i| i.name == name)
    }

    pub fn enabled(&self) -> impl Iterator<Item = &Interface<'a>> {
        self.all.iter().filter(|i| !i.disabled)
    }

    pub fn is_disabled(&self, name: &str) -> bool {
        self.get(name).is_some_and(|i| i.disabled)
    }

    /// Those that bring a default route by themselves.
    pub fn uplinks(&self) -> Vec<&Interface<'a>> {
        self.enabled()
            .filter(|i| match i.kind {
                InterfaceKind::Pppoe => i.config.get("no-default-route").is_none(),
                _ => values(i.config, "address").contains(&"dhcp"),
            })
            .collect()
    }

    /// The one with a static address in a network.
    pub fn within(&self, net: &Cidr) -> Option<String> {
        let addresses = static_addresses(self.tree, net.v6);
        let own = addresses.into_iter().find(|(_, a)| net.has(a));
        own.map(|(name, _)| name)
    }
}

/// Rules of `path` that are not switched off.
pub fn active_rules<'a>(tree: &'a Node, path: &str) -> Vec<(&'a str, &'a Node)> {
    let mut rules = instances(tree, path);
    rules.retain(|(_, rule)| rule.get("disable").is_none());
    rules
}

/// Whether a tunnel has peers that have to connect to it, because their address
/// is not known.
pub fn waits_for_peers(tunnel: &Node) -> bool {
    let mut peers = instances(tunnel, "peer").into_iter();
    peers.any(|(_, p)| p.get("disable").is_none() && p.get("address").is_none())
}

/// The kernel's device for an interface, see `Interface::device`.
pub fn device(tree: &Node, name: &str) -> String {
    match at(tree, &format!("interfaces bridge {name} enable-vlan")) {
        Some(_) => format!("{name}.1"),
        None => name.into(),
    }
}

/// A port of a bridge.
pub struct Member<'a> {
    pub bridge: &'a str,
    pub port: &'a str,
    pub config: &'a Node,
    pub vlan_aware: bool,
}

impl Member<'_> {
    /// The interface of the bridge that a WiFi network is in: netifd cannot tag
    /// its VLANs.
    pub fn network(&self) -> String {
        match value(self.config, "native-vlan") {
            Some(vid) if self.vlan_aware && vid != "1" => format!("{}.{vid}", self.bridge),
            _ => self.bridge.into(),
        }
    }
}

/// The ports of all bridges.
pub fn members(tree: &Node) -> Vec<Member<'_>> {
    let mut found = Vec::new();
    for (bridge, config) in instances(tree, "interfaces bridge") {
        let vlan_aware = config.get("enable-vlan").is_some();
        for (port, config) in instances(config, "member interface") {
            found.push(Member {
                bridge,
                port,
                config,
                vlan_aware,
            });
        }
    }
    found
}

/// The static addresses of the interfaces, in the order configured.
pub fn static_addresses(tree: &Node, v6: bool) -> Vec<(String, Cidr)> {
    let mut found = Vec::new();
    for interface in interfaces(tree) {
        let addresses = values(interface.config, "address");
        let addresses = addresses.into_iter().filter_map(Cidr::parse);
        let addresses = addresses.filter(|a| a.v6 == v6);
        found.extend(addresses.map(|a| (interface.name.clone(), a)));
    }
    found
}
