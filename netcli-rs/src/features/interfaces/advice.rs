//! Interface settings that are valid but do not work together.
use super::model::{
    active_rules, members, static_addresses, waits_for_peers, InterfaceKind, Member, Overview,
};
use super::uci::ipv6::{self, CLIENT_SETTINGS};
use crate::apply::Outcome;
use crate::config::address::Cidr;
use crate::config::param::in_range;
use crate::config::tree::{at, instances, value, values, Node};

pub fn advice(outcome: &Outcome) -> Vec<String> {
    let o = &Overview::of(outcome.new);
    [
        addresses(o),
        bridges(o),
        prefix_delegation(o),
        way_out(o),
        wireguard(o),
        still_running(outcome.old, o),
    ]
    .concat()
}

/// Networks that are on two interfaces.
fn addresses(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    for v6 in [false, true] {
        let mut all = static_addresses(o.tree, v6);
        all.retain(|(name, _)| !o.is_disabled(name));
        for (i, (name, a)) in all.iter().enumerate() {
            let overlaps = |(other, b): &&(String, Cidr)| {
                other != name && a.prefix == b.prefix && a.network() == b.network()
            };
            if let Some((other, _)) = all[..i].iter().find(overlaps) {
                found.push(format!(
                    "{other} and {name} have addresses in the same network: \
                     one of them will not be reachable"
                ));
            }
        }
    }
    found.dedup();
    found
}

/// VLANs that lead nowhere.
fn bridges(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let members = members(o.tree);
    for m in members.iter().filter(|m| m.vlan_aware) {
        if m.config.is_empty() {
            found.push(format!(
                "{} carries no VLAN: set 'native-vlan' or 'allowed-vlan' in \
                 'interfaces bridge {} member interface {}'",
                m.port, m.bridge, m.port
            ));
        }
    }
    for i in o.enabled() {
        let InterfaceKind::Vlan { parent, vid } = i.kind else {
            continue;
        };
        let mut ports = members.iter().filter(|m| m.bridge == parent).peekable();
        let carries = |m: &Member| {
            value(m.config, "native-vlan") == Some(vid)
                || values(m.config, "allowed-vlan")
                    .iter()
                    .any(|r| in_range(r, vid))
        };
        if ports.peek().is_some() && !ports.any(carries) {
            found.push(format!(
                "{} has no port: set 'interfaces bridge {parent} member interface <port> \
                 allowed-vlan {vid}'",
                i.name
            ));
        }
    }
    found
}

/// Delegated prefixes that reach no client.
fn prefix_delegation(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    for i in o.enabled() {
        for (_, pd) in instances(i.config, "dhcpv6-options pd") {
            let targets = values(pd, "interface");
            if targets.is_empty() {
                found.push(format!(
                    "the IPv6 prefix from {} is not used: set '{} dhcpv6-options pd 0 \
                     interface <LAN>'",
                    i.name, i.path
                ));
            }
            for to in targets {
                let advert = format!("service router-advert interface {to}");
                if o.is_disabled(to) {
                    found.push(format!(
                        "the IPv6 network for {to} is not used: {to} is disabled"
                    ));
                } else if at(o.tree, &advert).is_none()
                    && o.get(to).is_some_and(|i| !i.kind.is_tunnel())
                {
                    found.push(format!(
                        "{to} gets an IPv6 network, but its clients get no addresses: \
                         set '{advert} prefix ::/64'"
                    ));
                }
            }
        }
    }
    found
}

/// The router's own way to the internet.
fn way_out(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let is_static = at(o.tree, "protocols static route 0.0.0.0/0").is_some();
    let has_nat = !active_rules(o.tree, "nat source rule").is_empty();
    let has_uplink = !o.uplinks().is_empty();
    if has_nat && !is_static && !has_uplink {
        found.push(
            "there is no default route: set 'protocols static route 0.0.0.0/0 next-hop \
             <gateway>'"
                .into(),
        );
    }
    let learns_dns = o.enabled().any(|i| match i.kind {
        InterfaceKind::Pppoe => i.config.get("no-peer-dns").is_none(),
        _ => values(i.config, "address").contains(&"dhcp") || ipv6::wants_client(i.config),
    });
    let has_dns = ["system name-server", "service dns forwarding name-server"]
        .iter()
        .any(|path| at(o.tree, path).is_some());
    if (is_static || has_uplink) && !learns_dns && !has_dns {
        found.push("there is no DNS server: set 'system name-server <address>'".into());
    }
    found
}

/// Tunnels that nobody can connect to, or that nothing leads to.
fn wireguard(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    for i in o.enabled() {
        if i.kind != InterfaceKind::Wireguard {
            continue;
        }
        let name = i.name.as_str();
        let mut own = static_addresses(o.tree, false);
        own.extend(static_addresses(o.tree, true));
        own.retain(|(port, _)| port == name);
        let routes: Vec<Cidr> = ["route", "route6"]
            .iter()
            .flat_map(|kind| instances(o.tree, &format!("protocols static {kind}")))
            .filter(|(_, config)| leads_to(config, name, &own))
            .filter_map(|(target, _)| Cidr::parse(target))
            .collect();
        let known: Vec<Cidr> = own.iter().map(|(_, a)| *a).chain(routes).collect();
        if waits_for_peers(i.config) && i.config.get("port").is_none() {
            found.push(format!(
                "{name} has peers without 'address', but no fixed port that they could \
                 connect to: set '{} port <number>'",
                i.path
            ));
        }
        for (peer, config) in instances(i.config, "peer") {
            if config.get("disable").is_some() {
                continue;
            }
            for allowed in values(config, "allowed-ips") {
                let Some(net) = Cidr::parse(allowed).filter(|n| n.prefix > 0) else {
                    continue; // everything: the routes are a matter of choice
                };
                let meets = |k: &Cidr| {
                    let prefix = k.prefix.min(net.prefix);
                    k.v6 == net.v6
                        && Cidr { prefix, ..*k }.network() == Cidr { prefix, ..net }.network()
                };
                if !known.iter().any(meets) {
                    let kind = if net.v6 { "route6" } else { "route" };
                    found.push(format!(
                        "{name} peer {peer}: there is no route to {allowed}: set \
                         'protocols static {kind} {allowed} interface {name}'"
                    ));
                }
            }
        }
    }
    found
}

/// Whether a route goes through an interface with the addresses `own`.
fn leads_to(route: &Node, name: &str, own: &[(String, Cidr)]) -> bool {
    values(route, "interface").contains(&name)
        || instances(route, "next-hop").iter().any(|(gateway, hop)| {
            value(hop, "interface")
                .map_or(own.iter().any(|(_, a)| a.contains(gateway)), |i| i == name)
        })
}

/// Tells about interfaces that lose the setting for an address but keep the
/// client, and so an address, because of another setting.
fn still_running(old: &Node, o: &Overview) -> Vec<String> {
    let before = Overview::of(old);
    let mut found = Vec::new();
    for interface in o.enabled() {
        let Some(was) = before.get(&interface.name) else {
            continue;
        };
        let has = |setting: &&str| at(interface.config, setting).is_some();
        let removed = |s: &&str| at(was.config, s).is_some() && !has(s);
        if !CLIENT_SETTINGS[..2].iter().any(removed) {
            continue;
        }
        if let Some(reason) = CLIENT_SETTINGS.iter().find(|s| has(s)) {
            found.push(format!(
                "{} still gets an IPv6 address, because '{reason}' needs the DHCPv6 client: \
                 delete '{} {reason}' too, if you do not want it",
                interface.name, interface.path
            ));
        }
    }
    found
}
