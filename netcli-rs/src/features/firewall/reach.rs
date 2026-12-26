//! Who gets through the firewall to a service. Only looks at interface,
//! protocol and port: "no" is certain, "yes" is not.
use crate::config::param::in_range;
use crate::config::tree::{at, instances, value, values, Node};
use crate::features::interfaces::{active_rules, Overview};

/// How deep jumps between rule sets are followed.
const MAX_JUMPS: u32 = 8;

/// A new connection, as far as rules are looked at.
pub struct Packet<'a> {
    pub from: &'a str,
    /// Protocol and port of a service, or anything.
    pub service: Option<(&'a str, u16)>,
}

/// Whether another interface than `except` reaches a service.
pub fn reaches_from_others(o: &Overview, except: &str, protocol: &str, port: u16) -> bool {
    let zones = instances(o.tree, "firewall zone");
    let ports: Vec<&str> = match zones.is_empty() {
        true => o.all.iter().map(|i| i.name.as_str()).collect(),
        false => zones
            .iter()
            .flat_map(|(_, z)| values(z, "interface"))
            .collect(),
    };
    let mut others = ports.iter().filter(|p| **p != except);
    others.any(|p| reaches_router(o, p, protocol, port))
}

/// Whether an interface may reach a service of the router over IPv4. Only
/// looks at interface, protocol and port: `false` is certain, `true` not.
pub fn reaches_router(o: &Overview, from: &str, protocol: &str, port: u16) -> bool {
    let packet = Packet {
        from,
        service: Some((protocol, port)),
    };
    if !chain_accepts(o, "input", &packet) {
        return false;
    }
    let zones = instances(o.tree, "firewall zone");
    let local = zones.iter().find(|(_, z)| z.get("local-zone").is_some());
    let zone = zones
        .iter()
        .find(|(_, z)| values(z, "interface").contains(&from));
    let (Some((_, local)), Some((zone, _))) = (local, zone) else {
        return true; // `uci::warnings` tells about these
    };
    let set = value(local, &format!("from {zone} firewall name"));
    set.is_some_and(|set| set_accepts(o, set, &packet, MAX_JUMPS))
}

/// Whether `firewall ipv4 <hook> filter` may let a packet through.
pub fn chain_accepts(o: &Overview, hook: &str, packet: &Packet) -> bool {
    let path = format!("firewall ipv4 {hook} filter");
    let default = value(o.tree, &format!("{path} default-action"));
    default != Some("drop") && default != Some("reject")
        || rules_accept(o, &path, packet, MAX_JUMPS)
}

/// The same for a rule set.
fn set_accepts(o: &Overview, set: &str, packet: &Packet, jumps: u32) -> bool {
    let path = format!("firewall ipv4 name {set}");
    let default = value(o.tree, &format!("{path} default-action"));
    jumps == 0
        || matches!(default, Some("accept" | "continue" | "return"))
        || rules_accept(o, &path, packet, jumps)
}

/// Whether the interface of a packet is one that a rule is about.
fn is_from(o: &Overview, rule: &Node, from: &str) -> bool {
    if let Some(name) = value(rule, "inbound-interface name") {
        return name == from;
    }
    let Some(group) = value(rule, "inbound-interface group") else {
        return true;
    };
    let group = format!("firewall group interface-group {group}");
    // members of other groups are not looked up
    values(o.tree, &format!("{group} interface")).contains(&from)
        || at(o.tree, &format!("{group} include")).is_some()
}

fn rules_accept(o: &Overview, path: &str, packet: &Packet, jumps: u32) -> bool {
    active_rules(o.tree, &format!("{path} rule"))
        .iter()
        .any(|(_, rule)| {
            let states = values(rule, "state");
            let ports = value(rule, "destination port");
            let serves = |(protocol, port): (&str, u16)| {
                (match value(rule, "protocol") {
                    None | Some("all") => true,
                    Some("tcp_udp") => ["tcp", "udp"].contains(&protocol),
                    Some(p) => p == protocol,
                }) && ports
                    .is_none_or(|list| list.split(',').any(|r| in_range(r, &port.to_string())))
            };
            (states.is_empty() || states.contains(&"new"))
                && is_from(o, rule, packet.from)
                && packet.service.is_none_or(serves)
                && match value(rule, "action") {
                    Some("accept") => true,
                    Some("jump") => value(rule, "jump-target")
                        .is_some_and(|to| set_accepts(o, to, packet, jumps - 1)),
                    _ => false,
                }
        })
}
