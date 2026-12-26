//! What clients of the DHCP servers and of the router advertisements will miss.
use super::uci::port_of;
use crate::apply::Outcome;
use crate::config::address::{address_number, Cidr};
use crate::config::tree::{at, instances, value, values};
use crate::features::interfaces::{static_addresses, Overview};

pub fn advice(outcome: &Outcome) -> Vec<String> {
    let o = &Overview::of(outcome.new);
    [dhcp(o), router_advert(o), dhcpv6(o)].concat()
}

/// What clients of the DHCP server will miss.
fn dhcp(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let addresses = static_addresses(o.tree, false);
    let networks = instances(o.tree, "service dhcp-server shared-network-name");
    for (name, network) in networks {
        for (subnet, config) in instances(network, "subnet") {
            let Some(net) = Cidr::parse(subnet) else {
                continue;
            };
            let inside = |(_, a): &&(String, Cidr)| net.has(a);
            let Some((port, _)) = addresses.iter().find(inside) else {
                continue;
            };
            let place = format!("dhcp-server {name}");
            if o.is_disabled(port) {
                found.push(format!("{place} does not work: {port} is disabled"));
                continue;
            }
            let own = |ip: &str| {
                let ip = address_number(ip).map(|(a, _)| a);
                addresses.iter().any(|(_, a)| Some(a.address) == ip)
            };
            match value(config, "option default-router") {
                None => found.push(format!(
                    "{place}: the clients get no gateway: set 'option default-router'"
                )),
                Some(ip) if !own(ip) => found.push(format!(
                    "{place}: 'default-router {ip}' is not an address of this router"
                )),
                Some(_) => {}
            }
            let dns = values(config, "option name-server");
            if dns.is_empty() {
                found.push(format!(
                    "{place}: the clients get no DNS server: set 'option name-server'"
                ));
            }
        }
    }
    found
}

/// Interfaces that get a delegated network.
fn delegated<'a>(o: &Overview<'a>) -> Vec<&'a str> {
    o.enabled()
        .flat_map(|i| instances(i.config, "dhcpv6-options pd"))
        .flat_map(|(_, pd)| values(pd, "interface"))
        .collect()
}

/// Advertisements with nothing in them.
fn router_advert(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    let delegated = delegated(o);
    let served = dhcpv6_ports(o);
    for (port, config) in instances(o.tree, "service router-advert interface") {
        let place = format!("router-advert on {port}");
        if o.is_disabled(port) {
            found.push(format!("{place} does not work: {port} is disabled"));
            continue;
        }
        let mut own = static_addresses(o.tree, true);
        own.retain(|(name, _)| name == port);
        let prefix = values(config, "prefix").first().copied().unwrap_or("::/64");
        if !delegated.contains(&port) {
            let within = |net: Cidr| own.iter().any(|(_, a)| net.has(a));
            if own.is_empty() {
                found.push(format!(
                    "{place} has no network to advertise: {port} needs a static IPv6 address, \
                     or 'dhcpv6-options pd 0 interface {port}' on the WAN"
                ));
            } else if prefix != "::/64" && !Cidr::parse(prefix).is_some_and(within) {
                found.push(format!(
                    "{place} advertises nothing: {port} has no address in {prefix}"
                ));
            }
        }
        let flags = ["managed-flag", "other-config-flag"];
        let flag = flags.iter().find(|f| config.get(f).is_some());
        if let Some(flag) = flag.filter(|_| !served.iter().any(|(p, _)| p == port)) {
            found.push(format!(
                "{place}: '{flag}' sends the clients to DHCPv6, but there is no \
                 'service dhcpv6-server' for {port}"
            ));
        }
    }
    found
}

/// The ports with a DHCPv6 server, and whether it has fixed addresses.
fn dhcpv6_ports(o: &Overview) -> Vec<(String, bool)> {
    let mut found = Vec::new();
    let networks = instances(o.tree, "service dhcpv6-server shared-network-name");
    for (_, network) in networks {
        for (subnet, config) in instances(network, "subnet") {
            let port = port_of(o.tree, network, subnet);
            found.extend(port.map(|p| (p, config.get("static-mapping").is_some())));
        }
    }
    found
}

/// Clients only ask a DHCPv6 server if router advertisements say so.
fn dhcpv6(o: &Overview) -> Vec<String> {
    let mut found = Vec::new();
    for (port, fixed) in dhcpv6_ports(o) {
        let advert = format!("service router-advert interface {port}");
        let flag = |name: &str| at(o.tree, &format!("{advert} {name}")).is_some();
        let missing = match () {
            _ if o.is_disabled(&port) => {
                found.push(format!(
                    "dhcpv6-server on {port} does not work: {port} is disabled"
                ));
                continue;
            }
            _ if at(o.tree, &advert).is_none() => format!("{advert} prefix ::/64"),
            _ if flag("managed-flag") => continue,
            _ if fixed => format!("{advert} managed-flag"),
            _ if flag("other-config-flag") => continue,
            _ => format!("{advert} other-config-flag"),
        };
        found.push(format!(
            "clients on {port} will not ask the dhcpv6-server: set '{missing}'"
        ));
    }
    found
}
