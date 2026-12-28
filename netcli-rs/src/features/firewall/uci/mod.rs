//! Zones, rule sets and NAT for OpenWrt's fw4.
//!
//! As soon as the tree has a zone, OpenWrt's own zones, rules and NAT entries
//! are switched off: they would be holes that `show` does not mention. From
//! then on the firewall is NetCLI's. Without zones it filters nothing.
//! A firewall that never was in the tree is left alone.
//!
//! Groups and jumps are written out: fw4 has neither.
//!
//! For each pair of zones fw4 gets the rules of the rule set between them and
//! a last rule with the default action. fw4 accepts packets of established
//! connections by itself, before any of these.
mod matches;
mod nat;
mod offload;
mod rules;

use crate::config::tree::{at, instances, value, values, Node};
use crate::features::interfaces::{
    check_port, device, interfaces, ipv6, section_name, Interface, InterfaceKind,
};
use crate::uci::{on, owned, Edits, Section};
use offload::Offload;
use rules::Rules;
use std::collections::BTreeMap;

/// Written to foreign sections instead of the usual `0`, to tell them from those
/// that were off before.
const SWITCHED_OFF: &str = "off";

const KINDS: [&str; 5] = ["zone", "forwarding", "rule", "redirect", "nat"];

struct Zone<'a> {
    name: &'a str,
    config: &'a Node,
    /// `None` stands for the router itself.
    ports: Option<Vec<&'a str>>,
}

impl<'a> Zone<'a> {
    fn default_action(&self) -> &'a str {
        value(self.config, "default-action").unwrap_or("drop")
    }
}

/// Rewrites the firewall from the tree.
pub fn translate(e: &mut Edits, network: &[Section], tree: &Node) -> Result<(), String> {
    let zones = zones(tree)?;
    let offload = offload::chosen(tree, &zones)?;
    let filtered = is_filtered(tree);
    let options = at(tree, "firewall global-options");
    let owner = filtered || options.is_some() || is_owner(e.sections);
    let mut wanted = Vec::new();
    for zone in &zones {
        if let Some(ports) = &zone.ports {
            let input = policy(&zones, zone, Direction::In);
            let output = policy(&zones, zone, Direction::Out);
            let devices: Vec<String> = ports.iter().map(|p| device(tree, p)).collect();
            let devices: Vec<&str> = devices.iter().map(String::as_str).collect();
            // fw4 only offloads for the devices of a zone's networks
            let networks: Vec<String> = match offload {
                Some(_) => ports
                    .iter()
                    .map(|p| section_name(network, tree, p))
                    .collect(),
                None => Vec::new(),
            };
            let networks: Vec<&str> = networks.iter().map(String::as_str).collect();
            wanted.push(owned(
                format!("netcli_zone{}", wanted.len() + 1),
                "zone",
                &[
                    ("name", &[zone.name]),
                    ("network", &networks),
                    ("device", &devices),
                    ("input", &[input]),
                    ("output", &[output]),
                    ("forward", intra_zone(zone.config)),
                    ("mtu_fix", mtu_fix(tree, ports)),
                ],
            ));
        }
    }
    let mut rules = Rules {
        tree,
        sections: Vec::new(),
    };
    let local = zones.iter().any(|z| z.ports.is_none());
    for family in ["ipv4", "ipv6"] {
        rules.base(family, "input", local)?;
        rules.base(family, "forward", !zones.is_empty())?;
        rules.base(family, "output", local)?;
    }
    for to in &zones {
        for from in &zones {
            if from.name != to.name {
                rules.between(from, to)?;
            }
        }
    }
    wanted.append(&mut rules.sections);
    nat::source(tree, &mut wanted)?;
    nat::destination(tree, &zones, owner, &mut wanted)?;

    let sections = e.sections;
    let known = |s: &Section| KINDS.contains(&s.kind.as_str());
    e.replace_all(|s| known(s) && s.marked(), &wanted);
    if !owner {
        return Ok(());
    }
    for s in sections.iter().filter(|s| known(s) && !s.marked()) {
        if !s.is("enabled", "0") {
            e.option(&s.id, "enabled", &[SWITCHED_OFF]);
        }
    }
    let Some(defaults) = sections.iter().find(|s| s.kind == "defaults") else {
        return Err("[firewall] /etc/config/firewall has no 'defaults' section".into());
    };
    // what belongs to no zone is refused, unless there are no zones at all
    let policy = match zones.is_empty() {
        true => "ACCEPT",
        false => "REJECT",
    };
    let on_off = |leaf: &str| match options.and_then(|o| value(o, leaf)) {
        Some("enable") => &["1"][..],
        Some(_) => &["0"],
        None => &[],
    };
    let drop_invalid = options.is_some_and(|o| at(o, "state-policy invalid action").is_some());
    let invalid = on(filtered || drop_invalid);
    e.option(&defaults.id, "netcli", &["1"]);
    e.option(&defaults.id, "input", &[policy]);
    e.option(&defaults.id, "output", &["ACCEPT"]);
    e.option(&defaults.id, "forward", &[policy]);
    e.option(&defaults.id, "drop_invalid", invalid);
    e.option(&defaults.id, "tcp_syncookies", on_off("syn-cookies"));
    e.option(
        &defaults.id,
        "accept_redirects",
        on_off("receive-redirects"),
    );
    e.option(&defaults.id, "accept_source_route", on_off("ip-src-route"));
    e.option(&defaults.id, "flow_offloading", on(offload.is_some()));
    let hardware = offload == Some(Offload::Hardware);
    e.option(&defaults.id, "flow_offloading_hw", on(hardware));
    Ok(())
}

/// Whether one of these chains has rules for all traffic, before the zones.
fn has_base(tree: &Node, hooks: &[&str]) -> bool {
    ["ipv4", "ipv6"].iter().any(|family| {
        hooks
            .iter()
            .any(|hook| at(tree, &format!("firewall {family} {hook} filter")).is_some())
    })
}

fn is_filtered(tree: &Node) -> bool {
    at(tree, "firewall zone").is_some() || has_base(tree, &["input", "forward", "output"])
}

/// Policy between the interfaces of a zone.
fn intra_zone(zone: &Node) -> &'static [&'static str] {
    match value(zone, "intra-zone-filtering action") {
        Some("drop") => &["DROP"],
        _ => &["ACCEPT"],
    }
}

/// fw4 clamps the segment size for a whole zone.
fn mtu_fix(tree: &Node, ports: &[&str]) -> &'static [&'static str] {
    let clamped = |i: &Interface| {
        ports.contains(&i.name.as_str())
            && i.config
                .get("ip")
                .is_some_and(|ip| ip.get("adjust-mss").is_some())
    };
    on(interfaces(tree).iter().any(clamped))
}

/// Whether an earlier commit took the firewall over.
fn is_owner(sections: &[Section]) -> bool {
    sections.iter().any(|s| s.kind == "defaults" && s.marked())
}

/// What a valid firewall may still do unexpectedly.
pub fn warnings(sections: &[Section], network: &[Section], tree: &Node) -> Vec<String> {
    let mut found = Vec::new();
    if is_filtered(tree) {
        found.extend(left_out(sections, network, tree).iter().map(|name| {
            format!(
                "network '{name}' is not in the configuration, and its zone in OpenWrt's \
                 firewall is off: its clients may have no connection"
            )
        }));
    }
    let zones = instances(tree, "firewall zone");
    if zones.is_empty() {
        if is_owner(sections) && !has_base(tree, &["input", "forward"]) {
            found.push("there are no firewall zones or filters: all traffic is accepted".into());
        }
        return found;
    }
    if !zones.iter().any(|(_, z)| z.get("local-zone").is_some()) {
        found.push("no zone is the 'local-zone': access to the router is not filtered".into());
    }
    for interface in interfaces(tree) {
        let name = interface.name.as_str();
        let used = |(_, z): &(&str, &Node)| values(z, "interface").contains(&name);
        let has_address = interface.config.get("address").is_some()
            || ipv6::wants_client(interface.config)
            || interface.kind == InterfaceKind::Pppoe;
        if has_address && !interface.disabled && !zones.iter().any(used) {
            found.push(format!(
                "{name} is in no firewall zone: its traffic is refused"
            ));
        }
    }
    let offloads = |family: &str| {
        let rules = instances(tree, &format!("firewall {family} forward filter rule"));
        rules.iter().any(|(_, rule)| {
            value(rule, "action") == Some("offload") && rule.get("disable").is_none()
        })
    };
    if offloads("ipv4") != offloads("ipv6") {
        found.push("OpenWrt offloads both IPv4 and IPv6 connections, or none".into());
    }
    if ipv6::configured(tree) {
        for (to, zone) in zones {
            for (from, config) in instances(zone, "from") {
                let has = |leaf| at(config, &format!("firewall {leaf}")).is_some();
                if has("name") && !has("ipv6-name") {
                    found.push(format!(
                        "zone {to} from {from} has no 'ipv6-name': its 'default-action' applies to IPv6"
                    ));
                }
            }
        }
    }
    found
}

/// Networks that only OpenWrt knows, for example of a guest WiFi, and that had
/// a zone in its firewall.
fn left_out<'a>(sections: &[Section], network: &'a [Section], tree: &Node) -> Vec<&'a str> {
    let zones = sections.iter().filter(|s| s.kind == "zone" && !s.marked());
    let had_zone: Vec<&str> = zones
        .filter(|s| !s.is("enabled", "0"))
        .flat_map(|s| s.values("network"))
        .flat_map(|names| names.split_whitespace())
        .collect();
    let interfaces = interfaces(tree);
    let is_known = |s: &Section| {
        let own = |i: &Interface| {
            s.is("device", &i.device) || !i.member && section_name(network, tree, &i.name) == s.id
        };
        // a DHCPv6 client has a port that is told about by itself
        s.marked() || ipv6::is_client(s) || interfaces.iter().any(own)
    };
    let is_off = |s: &Section| s.is("disabled", "1") || s.is("proto", "none");
    let left = network.iter().filter(|s| {
        s.kind == "interface" && had_zone.contains(&s.id.as_str()) && !is_off(s) && !is_known(s)
    });
    left.map(|s| s.id.as_str()).collect()
}

/// The zones of the tree, checked against each other.
fn zones(tree: &Node) -> Result<Vec<Zone<'_>>, String> {
    let mut zones: Vec<Zone> = Vec::new();
    for (name, config) in instances(tree, "firewall zone") {
        let fail = |why: String| format!("[firewall zone {name}] {why}");
        let ports = values(config, "interface");
        let ports = match (config.get("local-zone").is_some(), ports.is_empty()) {
            (true, true) => None,
            (false, false) => Some(ports),
            (true, false) => {
                return Err(fail(
                    "a zone is either 'local-zone' or has interfaces".into(),
                ))
            }
            (false, true) => return Err(fail("'interface' or 'local-zone' must be set".into())),
        };
        for other in &zones {
            if ports.is_none() && other.ports.is_none() {
                return Err(fail(format!("'{}' already is the local-zone", other.name)));
            }
            let theirs = other.ports.as_deref().unwrap_or(&[]);
            if let Some(p) = ports.iter().flatten().find(|p| theirs.contains(p)) {
                return Err(fail(format!(
                    "{p} already belongs to zone '{}'",
                    other.name
                )));
            }
        }
        zones.push(Zone {
            name,
            config,
            ports,
        });
    }
    for zone in &zones {
        for (from, _) in instances(zone.config, "from") {
            if from == zone.name || !zones.iter().any(|z| z.name == from) {
                return Err(format!(
                    "[firewall zone {} from {from}] there is no other zone '{from}'",
                    zone.name
                ));
            }
        }
    }
    Ok(zones)
}

/// Seen from the router.
enum Direction {
    In,
    Out,
}

/// Policy of a zone's traffic with the router. The last rule of the pair
/// decides before it is reached; it matters if there is no local-zone.
fn policy(zones: &[Zone], zone: &Zone, direction: Direction) -> &'static str {
    let Some(local) = zones.iter().find(|z| z.ports.is_none()) else {
        return "ACCEPT";
    };
    let to = match direction {
        Direction::In => local,
        Direction::Out => zone,
    };
    if to.default_action() == "reject" {
        "REJECT"
    } else {
        "DROP"
    }
}

/// fw4's names of a protocol.
fn protocols(protocol: &str) -> &[&str] {
    match protocol {
        "tcp_udp" => &["tcp", "udp"],
        "tcp" => &["tcp"],
        "udp" => &["udp"],
        "icmp" | "icmpv6" | "ipv6-icmp" => &["icmp"],
        "igmp" => &["igmp"],
        "esp" => &["esp"],
        "ah" => &["ah"],
        "gre" => &["gre"],
        _ => &["all"],
    }
}

/// Ports are only known to fw4 for TCP and UDP; for others it ignores them,
/// which would make a rule match too much.
fn check_ports(config: &Node, paths: &[&str]) -> Result<(), String> {
    let protocol = value(config, "protocol").unwrap_or("all");
    if paths.iter().any(|p| at(config, p).is_some())
        && !["tcp", "udp", "tcp_udp"].contains(&protocol)
    {
        return Err("a port needs 'protocol' tcp, udp or tcp_udp".into());
    }
    Ok(())
}
