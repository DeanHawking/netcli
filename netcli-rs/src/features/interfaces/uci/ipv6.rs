//! IPv6 on the interfaces: static addresses, SLAAC, DHCPv6, prefix delegation.
//!
//! OpenWrt does IPv6 by itself. NetCLI leaves that alone until the tree has
//! some IPv6 setting; from then on the tree decides.
//!
//! netifd runs the DHCPv6 client, which also does SLAAC, as an interface of
//! its own on the same device, like OpenWrt's `wan6`.
use super::*;

/// On the interface sections once IPv6 is NetCLI's.
const MARK: &str = "netcli6";

/// Suffix of the sections made here. No VLAN has a section of such a name.
const SUFFIX: &str = "_ipv6";

/// The suffix up to 0.2.10, when VLAN 6 took the same name.
const OLD_SUFFIX: &str = "_6";

/// Whether a section is a DHCPv6 client.
pub fn is_client(s: &Section) -> bool {
    s.kind == "interface" && s.is("proto", "dhcpv6")
}

/// Whether the tree has an IPv6 setting for interfaces or services.
pub fn configured(tree: &Node) -> bool {
    let on = |i: &Interface| {
        wants_client(i.config) || values(i.config, "address").iter().any(|a| a.contains(':'))
    };
    interfaces(tree).iter().any(on)
        || at(tree, "service router-advert").is_some()
        || at(tree, "service dhcpv6-server").is_some()
}

/// Whether IPv6 is configured by NetCLI. `network`: sections of that package.
pub fn managed(network: &[Section], tree: &Node) -> bool {
    configured(tree) || network.iter().any(|s| s.is(MARK, "1"))
}

/// Settings that need netifd's DHCPv6 client.
pub const CLIENT_SETTINGS: [&str; 3] = [
    "address dhcpv6",
    "ipv6 address autoconf",
    "dhcpv6-options pd",
];

/// Whether an interface needs netifd's DHCPv6 client.
pub fn wants_client(config: &Node) -> bool {
    CLIENT_SETTINGS.iter().any(|s| at(config, s).is_some())
}

/// A network out of a delegated prefix.
struct Delegated {
    to: String,
    hint: String,
    host: String,
    client: String,
}

/// Clients, addresses and delegated networks. `placed`: the interfaces of the tree and their sections.
pub fn translate(e: &mut Edits, tree: &Node, placed: &[(Interface, String)]) -> Result<(), String> {
    let sections = e.sections;
    let mut kept = Vec::new();
    let mut delegated = Vec::new();
    let mut devices = Vec::new();
    for (interface, id) in placed {
        let config = interface.config;
        let device = match interface.kind {
            InterfaceKind::Pppoe => format!("@{id}"),
            _ => interface.device.clone(),
        };
        let owner = sections.iter().find(|s| s.id == *id);
        let old = owner.and_then(|s| s.values("device").first());
        let new_id = format!("{id}{SUFFIX}");
        let outdated = |s: &Section| s.marked() && s.id.ends_with(OLD_SUFFIX);
        let mut candidates = sections.iter().filter(|s| is_client(s) && !outdated(s));
        let client = candidates.clone().find(|s| s.is("device", &device));
        let client = client.or_else(|| {
            let not_ppp = interface.kind != InterfaceKind::Pppoe;
            candidates.find(|s| s.id == new_id || not_ppp && old.is_some_and(|d| s.is("device", d)))
        });
        devices.extend(old.cloned());
        devices.push(device.clone());
        if !wants_client(config) {
            continue;
        }

        let client_id = client.map_or(new_id, |s| s.id.clone());
        if client.is_none() {
            e.create(&client_id, "interface");
        }
        let prefix = prefix_delegation(tree, interface, &client_id, &mut delegated)?;
        let address = match values(config, "address").contains(&"dhcpv6") {
            true => "try",
            false => "none",
        };
        let flag = |path: &str, value: &'static str| match at(config, path) {
            Some(_) => vec![value],
            None => vec![],
        };
        let options = [
            ("netcli", vec!["1"]),
            ("proto", vec!["dhcpv6"]),
            ("device", vec![device.as_str()]),
            ("reqaddress", vec![address]),
            ("reqprefix", vec![prefix]),
            ("norelease", flag("dhcpv6-options no-release", "1")),
            ("peerdns", flag("no-peer-dns", "0")),
            ("defaultroute", flag("no-default-route", "0")),
            ("disabled", on(interface.disabled).to_vec()),
        ];
        for (name, values) in &options {
            e.option(&client_id, name, values);
        }
        kept.push(client_id);
    }

    for (interface, id) in placed {
        let from = delegated.iter().find(|d| d.to == interface.name);
        let from = from.map(|d| [&d.hint, &d.host, &d.client].map(|s| vec![s.as_str()]));
        let [hint, host, client] = from.unwrap_or_default();
        let assign: &[&str] = if hint.is_empty() { &[] } else { &["64"] };
        let mut addresses = values(interface.config, "address");
        // WireGuard has its own option for all addresses
        let elsewhere = interface.kind == InterfaceKind::Wireguard;
        addresses.retain(|a| a.contains(':') && !elsewhere);
        for (name, values) in [
            (MARK, &["1"][..]),
            ("ip6addr", &addresses),
            ("ip6assign", assign),
            ("ip6hint", &hint),
            ("ip6ifaceid", &host),
            ("ip6class", &client),
        ] {
            e.option(id, name, values);
        }
    }

    let members = members(tree);
    for s in sections.iter().filter(|s| is_client(s)) {
        let ours = s.marked()
            || s.values("device")
                .iter()
                .any(|d| devices.contains(d) || members.iter().any(|m| m.port == d));
        if kept.contains(&s.id) || !ours {
            continue;
        }
        let made_here = [SUFFIX, OLD_SUFFIX].iter().any(|end| s.id.ends_with(end));
        if s.marked() && made_here {
            e.delete(&s.id);
        } else {
            e.option(&s.id, "netcli", &["1"]);
            e.option(&s.id, "disabled", &["1"]);
        }
    }
    Ok(())
}

/// Returns the length to ask for and collects who gets what.
fn prefix_delegation<'a>(
    tree: &Node,
    interface: &Interface<'a>,
    client: &str,
    delegated: &mut Vec<Delegated>,
) -> Result<&'a str, String> {
    let Some((_, pd)) = instances(interface.config, "dhcpv6-options pd").pop() else {
        return Ok("no");
    };
    let length = value(pd, "length").unwrap_or("64");
    let networks = 1 << (64 - length.parse::<u32>().unwrap_or(64));
    for (to, target) in instances(pd, "interface") {
        let fail = |why: String| {
            Err(format!(
                "[{} dhcpv6-options pd 0 interface {to}] {why}",
                interface.path
            ))
        };
        if let Err(why) = check_port(tree, to) {
            return fail(why);
        }
        if delegated.iter().any(|d| d.to == to) {
            return fail("it already gets a network".into());
        }
        let number = |leaf| value(target, leaf).and_then(|v| v.parse::<u64>().ok());
        let sla = number("sla-id").unwrap_or(0);
        if sla >= networks {
            return fail(format!(
                "a prefix of length {length} has no network with 'sla-id' {sla}"
            ));
        }
        let hint = format!("{sla:x}");
        if delegated
            .iter()
            .any(|d| d.client == client && d.hint == hint)
        {
            return fail("another interface has the same 'sla-id'".into());
        }
        delegated.push(Delegated {
            to: to.into(),
            hint,
            host: number("address").map_or("eui64".into(), |n| {
                std::net::Ipv6Addr::from(u128::from(n)).to_string()
            }),
            client: client.into(),
        });
    }
    Ok(length)
}
