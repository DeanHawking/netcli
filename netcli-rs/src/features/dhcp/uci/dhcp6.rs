//! odhcpd: router advertisements and DHCPv6.
use super::Pools;
use crate::config::address::{address_number, Cidr};
use crate::config::tree::{instances, value, values, Node};
use crate::features::interfaces::{check_port, ipv6, section_name, static_addresses};
use crate::uci::{owned, Edits, Section};
use std::collections::BTreeMap;

/// On the `dhcp` sections whose IPv6 options are set from the tree.
const MARK: &str = "netcli6";

/// Options of router advertisements that are flags in the tree.
pub const RA_FLAGS: [&str; 2] = ["ra_flags", "ra_slaac"];

/// Those that have a value there, and where.
pub const RA_OPTIONS: [(&str, &str); 5] = [
    ("ra_lifetime", "default-lifetime"),
    ("ra_preference", "default-preference"),
    ("ra_mininterval", "interval min"),
    ("ra_maxinterval", "interval max"),
    ("ra_mtu", "link-mtu"),
];

/// What one interface offers.
#[derive(Default)]
struct Service<'a> {
    advert: Option<&'a Node>,
    dhcpv6: bool,
    dns: Vec<&'a str>,
    search: Vec<&'a str>,
}

/// Configures the services and returns the fixed leases.
pub fn translate(
    e: &mut Edits,
    pools: &mut Pools,
    network: &[Section],
    tree: &Node,
) -> Result<Vec<Section>, String> {
    if !ipv6::managed(network, tree) {
        return Ok(Vec::new());
    }
    let mut services: BTreeMap<String, Service> = BTreeMap::new();
    for (port, config) in instances(tree, "service router-advert interface") {
        let service = services.entry(port.to_string()).or_default();
        service.advert = Some(config);
        service.dns = values(config, "name-server");
        service.search = values(config, "dnssl");
    }
    let mappings = dhcpv6(tree, &mut services)?;

    let mut used = Vec::new();
    for (port, service) in &services {
        let fail = |why: String| format!("[service router-advert interface {port}] {why}");
        check_port(tree, port).map_err(fail)?;
        let id = pools.section(e, &section_name(network, tree, port));
        if pools.is_new(&id) && !has_dhcp(tree, port) {
            e.option(&id, "dhcpv4", &["disabled"]);
        }
        e.option(&id, MARK, &["1"]);
        e.option(&id, "ignore", &[]);
        let dhcpv6 = if service.dhcpv6 { "server" } else { "disabled" };
        e.option(&id, "dhcpv6", &[dhcpv6]);
        // no prefixes for further routers: the tree has no setting for it
        e.option(&id, "dhcpv6_pd", &["0"]);
        e.option(&id, "dns", &service.dns);
        // otherwise odhcpd announces the router itself
        let itself: &[&str] = if service.dns.is_empty() { &["0"] } else { &[] };
        e.option(&id, "dns_service", itself);
        e.option(&id, "domain", &service.search);
        match service.advert {
            Some(config) => advert(e, &id, config).map_err(fail)?,
            None => e.option(&id, "ra", &["disabled"]),
        }
        used.push(id);
    }
    for s in e.sections.iter().filter(|s| s.kind == "dhcp") {
        for option in ["ra", "dhcpv6"] {
            if !used.contains(&s.id) && !s.values(option).is_empty() {
                e.option(&s.id, option, &["disabled"]);
            }
        }
    }
    Ok(mappings)
}

/// Whether the tree has an IPv4 DHCP server on the port.
fn has_dhcp(tree: &Node, port: &str) -> bool {
    let subnets: Vec<Cidr> = instances(tree, "service dhcp-server shared-network-name")
        .iter()
        .flat_map(|(_, c)| values(c, "subnet"))
        .filter_map(Cidr::parse)
        .collect();
    static_addresses(tree, false)
        .iter()
        .any(|(p, a)| p == port && subnets.iter().any(|s| s.has(a)))
}

/// Options of the router advertisements.
fn advert(e: &mut Edits, id: &str, config: &Node) -> Result<(), String> {
    let prefixes = instances(config, "prefix");
    let [(prefix, prefix_config)] = prefixes[..] else {
        return Err("exactly one 'prefix' must be set; ::/64 stands for all".into());
    };
    let mut flags = Vec::new();
    for (leaf, flag) in [
        ("managed-flag", "managed-config"),
        ("other-config-flag", "other-config"),
    ] {
        if config.get(leaf).is_some() {
            flags.push(flag);
        }
    }
    if flags.is_empty() {
        flags.push("none");
    }
    let number = |path| value(config, path).and_then(|v| v.parse::<u32>().ok());
    let max = number("interval max").unwrap_or(600);
    if number("interval min").is_some_and(|min| min * 4 > max * 3) {
        return Err("'interval min' can be at most 3/4 of 'interval max'".into());
    }
    let slaac = match prefix_config.get("no-autonomous-flag") {
        Some(_) => "0",
        None => "1",
    };
    let filter: &[&str] = if prefix == "::/64" { &[] } else { &[prefix] };
    e.option(id, "ra", &["server"]);
    e.option(id, "ra_flags", &flags);
    e.option(id, "ra_slaac", &[slaac]);
    e.option(id, "prefix_filter", filter);
    for (option, path) in RA_OPTIONS {
        e.option(id, option, &values(config, path));
    }
    Ok(())
}

/// The interface that a subnet of a shared network is served on.
pub fn port_of(tree: &Node, network: &Node, subnet: &str) -> Option<String> {
    if let Some(port) = value(network, "interface") {
        return Some(port.into());
    }
    let net = Cidr::parse(subnet)?;
    let addresses = static_addresses(tree, true);
    let own = addresses.into_iter().find(|(_, a)| net.has(a));
    own.map(|(port, _)| port)
}

/// Collects what DHCPv6 offers on each interface and returns the fixed leases.
fn dhcpv6<'a>(
    tree: &'a Node,
    services: &mut BTreeMap<String, Service<'a>>,
) -> Result<Vec<Section>, String> {
    let mut mappings = Vec::new();
    for (name, config) in instances(tree, "service dhcpv6-server shared-network-name") {
        for (subnet, subnet_config) in instances(config, "subnet") {
            let fail = |why: String| {
                format!("[service dhcpv6-server shared-network-name {name} subnet {subnet}] {why}")
            };
            let net = Cidr::parse(subnet).ok_or_else(|| fail("invalid subnet".into()))?;
            let port = port_of(tree, config, subnet).ok_or_else(|| {
                fail("no interface has an address in this subnet; set 'interface'".into())
            })?;
            let service = services.entry(port).or_default();
            service.dhcpv6 = true;
            for (list, path) in [
                (&mut service.dns, "option name-server"),
                (&mut service.search, "option domain-search"),
            ] {
                for v in values(subnet_config, path) {
                    if !list.contains(&v) {
                        list.push(v);
                    }
                }
            }
            let mut used = Vec::new();
            for (host, mapping) in instances(subnet_config, "static-mapping") {
                let (Some(duid), Some(ip)) =
                    (value(mapping, "duid"), value(mapping, "ipv6-address"))
                else {
                    return Err(fail(format!(
                        "static-mapping {host} needs 'duid' and 'ipv6-address'"
                    )));
                };
                if !net.contains(ip) {
                    return Err(fail(format!(
                        "static-mapping {host}: {ip} is not in the subnet"
                    )));
                }
                let address = address_number(ip).map(|(a, _)| a);
                if used.contains(&address) {
                    return Err(fail(format!("static-mapping {host}: {ip} is used twice")));
                }
                used.push(address);
                // odhcpd combines the host part with the networks of the interface
                let host_part = address.map_or(0, |a| a as u64);
                mappings.push(owned(
                    format!("netcli_host6_{}", mappings.len() + 1),
                    "host",
                    &[
                        ("name", &[host]),
                        ("duid", &[&duid.replace(':', "")]),
                        ("hostid", &[&format!("{host_part:x}")]),
                    ],
                ));
            }
        }
    }
    Ok(mappings)
}
