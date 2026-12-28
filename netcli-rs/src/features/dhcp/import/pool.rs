//! What a network offers its hosts: DHCP, DHCPv6 and router advertisements.
use super::super::uci::{RA_FLAGS, RA_OPTIONS};
use super::*;
use crate::config::address::Cidr;
use crate::features::interfaces::{ipv6, network, static_addresses, Network};
use std::net::Ipv4Addr;

pub(super) fn import(present: &Present, into: &mut Import) {
    let interfaces = present.sections("network");
    let sections = present.sections(PACKAGE).iter();
    let mut served = Vec::new();
    for s in sections.filter(|s| s.kind == "dhcp") {
        let id = s.values("interface").first().map_or("", String::as_str);
        let network = match served.contains(&id) {
            true => Err("a second one for this network".into()),
            false => match network(interfaces, &into.tree, id) {
                Network::Interface(port) => Ok(port),
                Network::Nothing => continue,
                Network::Missing => Err(format!("network '{id}' is not imported")),
            },
        };
        served.push(id);
        pool(s, id, network, into);
    }
}

/// `port`: the network's interface in the tree, or why
/// there is none.
fn pool(s: &Section, id: &str, port: Result<String, String>, into: &mut Import) {
    let o = Options::of(s);
    let offers = |option| o.one(option).is_some_and(|mode| mode != "disabled");
    let (ra, dhcpv6) = (offers("ra"), offers("dhcpv6"));
    let dhcpv4 = o.one("dhcpv4") != Some("disabled");
    o.skip(&["interface"]);
    if o.is_on("ignore", false) || !(ra || dhcpv6 || dhcpv4) {
        return;
    }
    let has_ipv6 = ipv6::configured(&into.tree);
    let port = match port {
        Ok(port) => port,
        Err(why) => {
            into.notes.keep(PACKAGE, s, &why);
            if has_ipv6 && (ra || dhcpv6) {
                into.notes
                    .lose(PACKAGE, s, "router advertisements and DHCPv6");
            }
            return;
        }
    };
    let addresses = static_addresses(&into.tree, false);
    let address = addresses.iter().find(|(p, _)| *p == port).map(|(_, a)| a);
    if let (true, Some(address)) = (dhcpv4, address) {
        let mut lost = Vec::new();
        let found = dhcp(&o, id, address, &mut lost);
        match found.and_then(|settings| into.set(&settings)) {
            Ok(()) => lost
                .iter()
                .for_each(|what| into.notes.lose(PACKAGE, s, what)),
            Err(why) => into.notes.keep(PACKAGE, s, &format!("DHCP: {why}")),
        }
    }
    if has_ipv6 && (ra || dhcpv6) {
        let mut lost = Vec::new();
        let settings = advertisements(&o, &port, id, (ra, dhcpv6), &mut lost);
        if let Err(why) = into.set(&settings) {
            lost = vec![format!("router advertisements and DHCPv6: {why}")];
        }
        lost.iter()
            .for_each(|what| into.notes.lose(PACKAGE, s, what));
    }
    o.skip(&["force", "instance", "netcli6"]);
    o.skip(&RA_FLAGS);
    for (option, _) in RA_OPTIONS {
        o.skip(&[option]);
    }
    into.notes.keep_rest(PACKAGE, &o);
}

fn dhcp(o: &Options, id: &str, own: &Cidr, lost: &mut Vec<String>) -> Result<Settings, String> {
    let number = |option, default: u128| match o.one(option) {
        Some(n) => n.parse().map_err(|_| format!("{option} '{n}'")),
        None => Ok(default),
    };
    let size = 1u128 << (32 - own.prefix);
    let (start, limit) = (number("start", 100)?, number("limit", 150)?);
    let last = (start + limit).min(size.saturating_sub(1));
    if start == 0 || last <= start {
        return Err(format!("start {start} is outside of the network"));
    }
    let ip = |n: u128| Ipv4Addr::from((own.network() + n) as u32).to_string();
    let router = Ipv4Addr::from(own.address as u32).to_string();
    let subnet = format!("{}/{}", ip(0), own.prefix);
    let path = format!("service dhcp-server shared-network-name {id} subnet {subnet}");
    let mut settings = Settings::default();
    settings.flag(&path);
    if o.is_on("dynamicdhcp", true) && o.is_on("dynamicdhcpv4", true) {
        settings.add(&format!("{path} range 0 start"), &ip(start));
        settings.add(&format!("{path} range 0 stop"), &ip(last - 1));
    }
    let lease = o.one("leasetime").unwrap_or("12h");
    let lease = seconds(lease).ok_or(format!("leasetime '{lease}'"))?;
    settings.add(&format!("{path} lease"), &lease.to_string());

    let mut routers = vec![router.as_str()];
    let mut servers = vec![router.as_str()];
    let mut domain = None;
    for option in o.all("dhcp_option") {
        let mut words = option.split(',');
        let number = words.next().unwrap_or_default();
        let words: Vec<&str> = words.collect();
        match (number, &words[..]) {
            ("3", [] | [_]) => routers = words,
            ("6", _) => servers = words,
            ("15", [name]) => domain = Some(*name),
            _ => lost.push(format!("dhcp_option {option}")),
        }
    }
    // 0.0.0.0 stands for the router itself
    let real = |ip: &str| {
        if ip == "0.0.0.0" {
            router.clone()
        } else {
            ip.into()
        }
    };
    for (leaf, values) in [("default-router", routers), ("name-server", servers)] {
        for ip in values {
            settings.add(&format!("{path} option {leaf}"), &real(ip));
        }
    }
    if let Some(name) = domain {
        settings.add(&format!("{path} option domain-name"), name);
    }
    Ok(settings)
}

/// `12h` in seconds.
fn seconds(time: &str) -> Option<u32> {
    let number = time.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let unit = match &time[number.len()..] {
        "" | "s" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86_400,
        "w" => 604_800,
        _ => return None,
    };
    number.parse::<u32>().ok()?.checked_mul(unit)
}

/// Router advertisements and DHCPv6.
fn advertisements(
    o: &Options,
    port: &str,
    id: &str,
    (ra, dhcpv6): (bool, bool),
    lost: &mut Vec<String>,
) -> Settings {
    let mut settings = Settings::default();
    if dhcpv6 {
        let path = format!("service dhcpv6-server shared-network-name {id}");
        settings.add(&format!("{path} interface"), port);
        settings.flag(&format!("{path} subnet ::/64"));
    }
    if ra {
        let path = format!("service router-advert interface {port}");
        let flags = o.all("ra_flags");
        let has = |flag: &str| flags.contains(&flag);
        if has("managed-config") {
            settings.flag(&format!("{path} managed-flag"));
        }
        // what odhcpd does if nothing is said
        if has("other-config") || flags.is_empty() {
            settings.flag(&format!("{path} other-config-flag"));
        }
        settings.flag(&format!("{path} prefix ::/64"));
        if !o.is_on("ra_slaac", true) {
            settings.flag(&format!("{path} prefix ::/64 no-autonomous-flag"));
        }
        for (option, leaf) in RA_OPTIONS {
            if let Some(value) = o.one(option) {
                settings.add(&format!("{path} {leaf}"), value);
            }
        }
        for (option, leaf) in [("dns", "name-server"), ("domain", "dnssl")] {
            for value in o.all(option) {
                settings.add(&format!("{path} {leaf}"), value);
            }
        }
    }
    if o.all("dns").is_empty() && o.is_on("dns_service", true) {
        lost.push("the router as DNS server under an IPv6 address".into());
    }
    for option in ["prefix_filter", "dns_service", "dhcpv6_pd"] {
        if let Some(value) = o.one(option) {
            lost.push(format!("{option} {value}"));
        }
    }
    settings
}
