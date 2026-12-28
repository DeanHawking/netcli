//! Hosts with a fixed address.
use super::super::uci::has_address;
use super::*;
use crate::config::address::{address_number, Cidr};
use crate::config::tree::{instances, values, Node};

pub(super) fn import(sections: &[Section], into: &mut Import) {
    let mut left = Vec::new();
    for s in sections.iter().filter(|s| s.kind == "host") {
        let host = match twin(s, &into.tree) {
            Some(_) => Err(String::new()),
            None => host(&Options::of(s), &into.tree),
        };
        if let Err(why) = host.and_then(|h| into.set(&h)) {
            left.push((s, why));
        }
    }
    for (s, why) in left {
        // dnsmasq takes an address only once, so a commit removes the other
        match twin(s, &into.tree) {
            Some(other) => into
                .notes
                .lose(PACKAGE, s, &format!("'{other}' has the same address")),
            None => into.notes.keep(PACKAGE, s, &why),
        }
    }
}

/// The imported host that has an address of this one.
fn twin(s: &Section, tree: &Node) -> Option<String> {
    let subnets = instances(tree, "service dhcp-server shared-network-name")
        .into_iter()
        .flat_map(|(_, network)| instances(network, "subnet"));
    let mut hosts = subnets.flat_map(|(_, subnet)| instances(subnet, "static-mapping"));
    let same = |(_, host): &(&str, &Node)| {
        [("mac", "mac"), ("ip-address", "ip")]
            .iter()
            .any(|(leaf, option)| has_address(s, option, &values(host, leaf)))
    };
    hosts.find(same).map(|(name, _)| name.to_string())
}

/// A fixed address. One that says more stays in OpenWrt.
fn host(o: &Options, tree: &Node) -> Result<Settings, String> {
    let name = o.one("name").ok_or("it has no 'name'")?;
    let ip = o.one("ip").ok_or("it has no 'ip'")?;
    let macs = o.all("mac");
    let [mac] = macs[..] else {
        return Err("it needs exactly one 'mac'".into());
    };
    let has_dns = o.is_on("dns", false);
    o.all_read()?;
    let mut settings = Settings::default();
    for (network, config) in instances(tree, "service dhcp-server shared-network-name") {
        for (subnet, config) in instances(config, "subnet") {
            if !Cidr::parse(subnet).is_some_and(|net| net.contains(ip)) {
                continue;
            }
            let hosts = instances(config, "static-mapping");
            if hosts.iter().any(|(other, _)| *other == name) {
                return Err("another one has the same name".into());
            }
            let path = format!(
                "service dhcp-server shared-network-name {network} subnet {subnet} \
                 static-mapping {name}"
            );
            settings.add(&format!("{path} mac"), mac);
            settings.add(&format!("{path} ip-address"), ip);
            if has_dns {
                settings.add(&format!("{HOST_NAME} {name} inet"), ip);
            }
            return Ok(settings);
        }
    }
    let known = address_number(ip).is_some();
    Err(match known {
        true => format!("no imported DHCP server has {ip}"),
        false => format!("ip '{ip}'"),
    })
}
