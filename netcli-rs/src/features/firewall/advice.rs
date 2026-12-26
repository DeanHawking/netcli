//! What the firewall refuses although other settings need it, and parts of it
//! that do nothing.
use super::reach::{chain_accepts, reaches_from_others, reaches_router, Packet};
use crate::apply::Outcome;
use crate::config::address::{address_number, Cidr};
use crate::config::tree::{at, instances, value, values, Node};
use crate::features::interfaces::{
    active_rules, static_addresses, waits_for_peers, Interface, InterfaceKind, Overview,
};

pub fn advice(outcome: &Outcome) -> Vec<String> {
    let o = &Overview::of(outcome.new);
    [
        dhcp(o),
        nat(o),
        wireguard(o),
        access(o),
        refused(o),
        unknown_interfaces(o),
        unused(o),
    ]
    .concat()
}

/// DHCP servers that the clients cannot ask, or whose DNS server they cannot.
fn dhcp(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let addresses = static_addresses(o.tree, false);
    for (name, network) in instances(o.tree, "service dhcp-server shared-network-name") {
        for (subnet, config) in instances(network, "subnet") {
            let port = Cidr::parse(subnet).and_then(|net| o.within(&net));
            let Some(port) = port.filter(|port| !o.is_disabled(port)) else {
                continue;
            };
            let own = |ip: &&str| {
                let ip = address_number(ip).map(|(a, _)| a);
                addresses.iter().any(|(_, a)| Some(a.address) == ip)
            };
            let place = format!("dhcp-server {name}");
            if !reaches_router(o, &port, "udp", 67) {
                found.push(format!(
                    "{place} does not work: the firewall refuses DHCP (udp port 67) from {port}"
                ));
            } else if values(config, "option name-server").iter().any(own)
                && !reaches_router(o, &port, "udp", 53)
            {
                found.push(format!(
                    "{place}: the firewall refuses DNS (udp port 53) from {port}, \
                     but the clients are told to ask this router"
                ));
            }
        }
    }
    found
}

/// NAT that is missing, or on the wrong interface.
fn nat(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let mut translated = Vec::new();
    for (number, rule) in active_rules(o.tree, "nat source rule") {
        let Some(port) = value(rule, "outbound-interface name") else {
            continue;
        };
        translated.push(port);
        let Some(i) = o.get(port) else {
            continue;
        };
        let has_ipv4 = values(i.config, "address")
            .iter()
            .any(|a| *a == "dhcp" || a.contains('.'));
        if i.disabled || i.kind == InterfaceKind::Pppoe || has_ipv4 {
            continue;
        }
        let above = |p: &&Interface| value(p.config, "source-interface") == Some(port);
        let hint = match o.all.iter().find(above) {
            Some(p) => format!(": set 'outbound-interface name {}'", p.name),
            None => String::new(),
        };
        found.push(format!(
            "nat source rule {number} does nothing: {port} has no IPv4 address{hint}"
        ));
    }
    let serves = at(o.tree, "service dhcp-server shared-network-name").is_some();
    for i in o.uplinks() {
        if serves && !translated.contains(&i.name.as_str()) {
            found.push(format!(
                "clients cannot reach the internet through {}: no 'nat source rule' has \
                 'outbound-interface name {}'",
                i.name, i.name
            ));
        }
    }
    found
}

/// Tunnels whose peers cannot connect.
fn wireguard(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    for i in o.enabled().filter(|i| i.kind == InterfaceKind::Wireguard) {
        let name = i.name.as_str();
        let port = value(i.config, "port").and_then(|p| p.parse().ok());
        let Some(port) = port.filter(|_| waits_for_peers(i.config)) else {
            continue;
        };
        if !reaches_from_others(o, name, "udp", port) {
            found.push(format!(
                "peers cannot connect to {name}: the firewall refuses udp port {port} \
                 from everywhere"
            ));
        }
    }
    found
}

/// Services that the firewall hides from everybody.
fn access(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(ssh) = at(o.tree, "service ssh") {
        let mut ports = values(ssh, "port");
        if ports.is_empty() {
            ports.push("22");
        }
        let open = |p: &&str| {
            p.parse()
                .is_ok_and(|p| reaches_from_others(o, "", "tcp", p))
        };
        if !ports.iter().any(open) {
            found.push(format!(
                "SSH is closed: the firewall refuses tcp port {} from everywhere",
                ports.join(", ")
            ));
        }
    }
    if let Some(port) = value(o.tree, "service ntp interface") {
        if !reaches_router(o, port, "udp", 123) {
            found.push(format!(
                "ntp does not work for {port}: the firewall refuses udp port 123 from it"
            ));
        }
    }
    found
}

/// Interfaces that are named somewhere but not configured.
fn unknown_interfaces(o: &Overview) -> Vec<String> {
    let mut named: Vec<(String, &str)> = Vec::new();
    for (zone, config) in instances(o.tree, "firewall zone") {
        let ports = values(config, "interface");
        named.extend(ports.iter().map(|p| (format!("firewall zone {zone}"), *p)));
    }
    for (group, config) in instances(o.tree, "firewall group interface-group") {
        let place = format!("firewall group interface-group {group}");
        let ports = values(config, "interface");
        named.extend(ports.iter().map(|p| (place.clone(), *p)));
    }
    let mut rules = vec![
        "nat source rule".to_string(),
        "nat destination rule".to_string(),
    ];
    for family in ["ipv4", "ipv6"] {
        for hook in ["input", "forward", "output"] {
            rules.push(format!("firewall {family} {hook} filter rule"));
        }
        for name in values(o.tree, &format!("firewall {family} name")) {
            rules.push(format!("firewall {family} name {name} rule"));
        }
    }
    for path in &rules {
        for (number, rule) in active_rules(o.tree, path) {
            for side in ["inbound-interface", "outbound-interface"] {
                let port = value(rule, &format!("{side} name"));
                named.extend(port.map(|p| (format!("{path} {number}"), p)));
            }
        }
    }
    named.retain(|(_, port)| o.get(port).is_none());
    let message = |(place, port)| format!("{place} uses {port}, which is not configured");
    named.into_iter().map(message).collect()
}

/// Parts of the firewall that nothing refers to.
fn unused(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let zones = instances(o.tree, "firewall zone");
    for (family, leaf) in [("ipv4", "name"), ("ipv6", "ipv6-name")] {
        let sets = instances(o.tree, &format!("firewall {family} name"));
        let mut used: Vec<&str> = zones
            .iter()
            .flat_map(|(_, zone)| instances(zone, "from"))
            .filter_map(|(_, from)| value(from, &format!("firewall {leaf}")))
            .collect();
        let chains = ["input", "forward", "output"]
            .iter()
            .filter_map(|hook| at(o.tree, &format!("firewall {family} {hook} filter")));
        for rules in chains.chain(sets.iter().map(|(_, set)| *set)) {
            let rules = instances(rules, "rule");
            used.extend(rules.iter().filter_map(|(_, r)| value(r, "jump-target")));
        }
        for (name, _) in sets.iter().filter(|(name, _)| !used.contains(name)) {
            found.push(format!(
                "firewall {family} name {name} does nothing: set it in 'firewall zone <to> \
                 from <zone> firewall {leaf}', or jump to it"
            ));
        }
    }
    let offloads = |table: &str| {
        ["ipv4", "ipv6"].iter().any(|family| {
            let rules = active_rules(o.tree, &format!("firewall {family} forward filter rule"));
            let mut targets = rules.iter().filter_map(|(_, r)| value(r, "offload-target"));
            targets.any(|t| t == table)
        })
    };
    for table in values(o.tree, "firewall flowtable") {
        if !offloads(table) {
            found.push(format!(
                "firewall flowtable {table} does nothing: a 'forward filter rule' needs \
                 'action offload' and 'offload-target {table}'"
            ));
        }
    }
    found
}

/// Interfaces for clients from which nothing is forwarded.
fn refused(o: &Overview) -> Vec<String> {
    let nat = active_rules(o.tree, "nat source rule");
    let is_outside = |i: &Interface| {
        let to = |(_, r): &(&str, &Node)| value(r, "outbound-interface name") == Some(&i.name);
        nat.iter().any(to) || o.uplinks().iter().any(|u| u.name == i.name)
    };
    let mut found = Vec::new();
    for i in o.enabled().filter(|i| !is_outside(i)) {
        let from = i.name.as_str();
        let packet = Packet {
            from,
            service: None,
        };
        if i.config.get("address").is_some() && !chain_accepts(o, "forward", &packet) {
            found.push(format!(
                "{from} is closed: no rule of 'firewall ipv4 forward filter' accepts traffic \
                 from it{}",
                group_hint(o, from)
            ));
        }
    }
    found
}

/// How to add an interface to the group that the rules accept.
fn group_hint(o: &Overview, name: &str) -> String {
    let rules = active_rules(o.tree, "firewall ipv4 forward filter rule");
    let accepts = |r: &&(&str, &Node)| value(r.1, "action") == Some("accept");
    let mut groups = rules
        .iter()
        .filter(accepts)
        .filter_map(|(_, r)| value(r, "inbound-interface group"));
    groups.next().map_or(String::new(), |group| {
        format!(": set 'firewall group interface-group {group} interface {name}'")
    })
}
