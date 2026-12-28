//! dnsmasq: DNS forwarding, local host names and the DHCP server.
mod dhcp6;

pub use dhcp6::{port_of, RA_FLAGS, RA_OPTIONS};

use crate::config::address::{address_number, Cidr};
use crate::config::tree::{instances, value, values, Node};
use crate::features::interfaces::{section_name, static_addresses};
use crate::uci::{on, owned, Edits, Section};
use std::collections::BTreeSet;
use std::net::IpAddr;

/// On the section of dnsmasq once its servers come from the tree.
const SERVERS: &str = "netcli_servers";

const DEFAULT_LEASE: &str = "86400";

/// DNS and DHCP for IPv4, then those for IPv6.
pub fn translate(e: &mut Edits, network: &[Section], tree: &Node) -> Result<(), String> {
    dns(e, tree)?;
    let hosts = host_names(tree)?;
    replace_foreign(e, "domain", |old| {
        let same = |new: &Section| {
            let (mut new, own) = (new.options.iter(), old.options.len() + 1);
            new.len() == own && new.all(|(o, v)| o == "netcli" || old.values(o) == v)
        };
        hosts.iter().any(same)
    });
    e.replace_all(|s| s.kind == "domain" && s.marked(), &hosts);
    let mut pools = Pools::default();
    let mut mappings = servers(e, &mut pools, network, tree)?;
    mappings.append(&mut dhcp6::translate(e, &mut pools, network, tree)?);
    // dnsmasq does not start with an address given twice
    replace_foreign(e, "host", |old| {
        let mut new = mappings.iter();
        new.any(|new| {
            let same = |option| {
                let new: Vec<&str> = new.values(option).iter().map(String::as_str).collect();
                has_address(old, option, &new)
            };
            same("mac") || same("ip")
        })
    });
    e.replace_all(|s| s.kind == "host" && s.marked(), &mappings);
    Ok(())
}

/// Whether an option of a `host` section has one of these MAC or IP addresses.
pub fn has_address(host: &Section, option: &str, addresses: &[&str]) -> bool {
    let own = host.values(option).iter();
    own.flat_map(|v| v.split_whitespace())
        .any(|a| addresses.iter().any(|b| a.eq_ignore_ascii_case(b)))
}

/// Removes sections of others that the tree has now.
fn replace_foreign(e: &mut Edits, kind: &str, is_in_tree: impl Fn(&Section) -> bool) {
    let foreign = |s: &&Section| s.kind == kind && !s.marked();
    for s in e.sections.iter().filter(foreign).filter(|s| is_in_tree(s)) {
        e.delete(&s.id);
    }
}

/// The `dhcp` sections that this commit adds.
#[derive(Default)]
pub struct Pools(Vec<String>);

impl Pools {
    /// The section for the interface section `interface`.
    pub fn section(&mut self, e: &mut Edits, interface: &str) -> String {
        let mut pools = e.sections.iter().filter(|s| s.kind == "dhcp");
        if let Some(s) = pools.find(|s| s.is("interface", interface)) {
            return s.id.clone();
        }
        let id = format!("netcli_{interface}");
        if !self.0.contains(&id) {
            e.create(&id, "dhcp");
            e.option(&id, "interface", &[interface]);
            self.0.push(id.clone());
        }
        id
    }

    /// Whether this commit adds the section.
    pub fn is_new(&self, id: &str) -> bool {
        self.0.iter().any(|p| p == id)
    }
}

/// The servers that dnsmasq asks. The router asks dnsmasq, so its own servers
/// belong here, too. Entries for one domain (`/lan/10.0.0.1`) are not ours.
fn dns(e: &mut Edits, tree: &Node) -> Result<(), String> {
    let own = values(tree, "service dns forwarding name-server");
    let mut wanted = own.clone();
    for server in values(tree, "system name-server") {
        if !wanted.contains(&server) {
            wanted.push(server);
        }
    }
    let cache = value(tree, "service dns forwarding cache-size");
    let Some(s) = e.sections.iter().find(|s| s.kind == "dnsmasq") else {
        return match wanted.is_empty() && cache.is_none() {
            true => Ok(()),
            false => Err("[service dns] /etc/config/dhcp has no section for dnsmasq".into()),
        };
    };
    if !wanted.is_empty() || s.is(SERVERS, "1") {
        let foreign = s.values("server").iter().map(String::as_str);
        let all: Vec<&str> = foreign
            .filter(|v| v.parse::<IpAddr>().is_err())
            .chain(wanted)
            .collect();
        e.option(&s.id, "server", &all);
        e.option(&s.id, SERVERS, &["1"]);
    }

    // these two had values before NetCLI; go back to OpenWrt's defaults only
    // if they were set from the tree
    let set_here = s.marked();
    if own.is_empty() && cache.is_none() && !set_here {
        return Ok(());
    }
    e.option(&s.id, "netcli", &["1"]);
    // servers learned by DHCP are only used if none are given here
    e.option(&s.id, "noresolv", on(!own.is_empty()));
    e.option(&s.id, "cachesize", &[cache.unwrap_or("1000")]);
    Ok(())
}

/// Local names that dnsmasq answers for.
fn host_names(tree: &Node) -> Result<Vec<Section>, String> {
    let mut found = Vec::new();
    for (host, config) in instances(tree, "system static-host-mapping host-name") {
        if config.get("inet").is_none() {
            return Err(format!(
                "[system static-host-mapping host-name {host}] needs an address: 'inet'"
            ));
        }
        for name in [host].into_iter().chain(values(config, "alias")) {
            for ip in values(config, "inet") {
                let id = format!("netcli_domain{}", found.len() + 1);
                found.push(owned(id, "domain", &[("name", &[name]), ("ip", &[ip])]));
            }
        }
    }
    Ok(found)
}

/// Configures the address pools and returns the fixed leases.
fn servers(
    e: &mut Edits,
    pools: &mut Pools,
    network: &[Section],
    tree: &Node,
) -> Result<Vec<Section>, String> {
    let mut mappings = Vec::new();
    let mut managed = Vec::new();
    let networks = instances(tree, "service dhcp-server shared-network-name");
    let subnets = networks.iter().flat_map(|(name, config)| {
        let subnets = instances(config, "subnet");
        subnets.into_iter().map(move |(s, c)| (*name, s, c))
    });
    for (name, subnet, config) in subnets {
        let place = format!("[service dhcp-server shared-network-name {name} subnet {subnet}]");
        let fail = |why: String| format!("{place} {why}");
        let Some(net) = Cidr::parse(subnet) else {
            return Err(fail("invalid subnet".into()));
        };

        // dnsmasq serves the network of the first address of an interface
        let addresses = static_addresses(tree, false);
        let Some((port, address)) = addresses
            .iter()
            .find(|(_, a)| a.prefix == net.prefix && net.has(a))
        else {
            return Err(fail("no interface has an address in this subnet".into()));
        };
        if addresses.iter().find(|(p, _)| p == port).map(|(_, a)| a) != Some(address) {
            return Err(fail(format!(
                "only the first address of {port} can have a DHCP server"
            )));
        }

        let inside = |ip: &str| {
            let (number, _) = address_number(ip)?;
            net.contains(ip).then_some(number)
        };
        let ranges = instances(config, "range");
        let range = match ranges[..] {
            [] => None,
            [(n, range)] => {
                let bound = |name: &str| value(range, name).and_then(inside);
                match (bound("start"), bound("stop")) {
                    (Some(start), Some(stop)) if start <= stop => {
                        Some((start - net.network(), stop - start + 1))
                    }
                    _ => {
                        return Err(fail(format!(
                        "range {n} needs a 'start' and a 'stop' inside the subnet, in this order"
                    )))
                    }
                }
            }
            _ => return Err(fail("only one range is supported".into())),
        };

        let interface = &section_name(network, tree, port);
        let id = &pools.section(e, interface);
        managed.push(id.to_string());

        // an option that is not in the tree must not be sent, so dnsmasq is
        // told to leave out its defaults for the router and the name server
        let list = |number: &str, name: &str| {
            let mut words = vec![number];
            words.extend(values(config, &format!("option {name}")));
            words.join(",")
        };
        let mut options = vec![list("3", "default-router"), list("6", "name-server")];
        if let Some(domain) = value(config, "option domain-name") {
            options.push(format!("15,{domain}"));
        }
        let options: Vec<&str> = options.iter().map(String::as_str).collect();
        // without a range only the hosts with a static mapping are served
        let (start, limit) = range.unwrap_or((1, 1));
        let fixed_only: &[&str] = if range.is_none() { &["0"] } else { &[] };

        e.option(id, "netcli", &["1"]);
        e.option(id, "ignore", &[]);
        e.option(id, "dhcpv4", &["server"]);
        // otherwise dnsmasq gives way to any other DHCP server it hears
        e.option(id, "force", &["1"]);
        e.option(id, "start", &[&start.to_string()]);
        e.option(id, "limit", &[&limit.to_string()]);
        e.option(id, "dynamicdhcpv4", fixed_only);
        let lease = value(config, "lease").unwrap_or(DEFAULT_LEASE);
        e.option(id, "leasetime", &[lease]);
        e.option(id, "dhcp_option", &options);

        let mut used = BTreeSet::new();
        for (host, mapping) in instances(config, "static-mapping") {
            let (Some(mac), Some(ip)) = (value(mapping, "mac"), value(mapping, "ip-address"))
            else {
                return Err(fail(format!(
                    "static-mapping {host} needs 'mac' and 'ip-address'"
                )));
            };
            if inside(ip).is_none() {
                return Err(fail(format!(
                    "static-mapping {host}: {ip} is not in the subnet"
                )));
            }
            // dnsmasq does not start with an address given twice
            for v in [ip.to_string(), mac.to_lowercase()] {
                if used.contains(&v) {
                    return Err(fail(format!("static-mapping {host}: {v} is used twice")));
                }
                used.insert(v);
            }
            let id = format!("netcli_host{}", mappings.len() + 1);
            let options: [(&str, &[&str]); 3] = [("name", &[host]), ("mac", &[mac]), ("ip", &[ip])];
            mappings.push(owned(id, "host", &options));
        }
    }
    let mut sorted = managed.clone();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() < managed.len() {
        return Err("[service dhcp-server] a subnet is configured twice".into());
    }
    for s in e.sections {
        if s.kind == "dhcp" && s.marked() && !managed.contains(&s.id) {
            e.option(&s.id, "dhcpv4", &["disabled"]);
        }
    }
    Ok(mappings)
}
