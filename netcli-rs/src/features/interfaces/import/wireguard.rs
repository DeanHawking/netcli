//! WireGuard tunnels. One is taken only with all of its peers: a commit would
//! shut out those that are not in the tree.
use super::*;
use crate::config::address::Cidr;
use std::net::IpAddr;

const DEFAULT_PORT: &str = "51820";

pub(super) fn tunnel(
    o: &Options,
    network: &[Section],
    routes: &mut Routes,
) -> Result<Found, String> {
    let name = o.section.id.clone();
    let path = format!("interfaces wireguard {name}");
    let mut settings = Settings::default();
    for option in ["private_key", "addresses"] {
        if o.section.values(option).is_empty() {
            return Err(format!("it has no '{option}'"));
        }
    }
    for (option, leaf) in [
        ("private_key", "private-key"),
        ("listen_port", "port"),
        ("mtu", "mtu"),
    ] {
        if let Some(value) = o.one(option) {
            settings.add(&format!("{path} {leaf}"), value);
        }
    }
    for address in o.all("addresses") {
        settings.add(&format!("{path} address"), &with_prefix(address));
    }
    if let Some(mark) = o.one("fwmark") {
        let number = match mark.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).ok(),
            None => mark.parse().ok(),
        };
        let number = number.ok_or(format!("fwmark '{mark}'"))?;
        settings.add(&format!("{path} fwmark"), &number.to_string());
    }
    if o.is_on("disabled", false) {
        settings.flag(&format!("{path} disable"));
    }
    let kind = format!("wireguard_{name}");
    let mut names = Vec::new();
    let mut keys = Vec::new();
    for s in network.iter().filter(|s| s.kind == kind) {
        let label = s.label(PACKAGE);
        let key = s.values("public_key");
        if key.is_empty() || keys.contains(&key) {
            return Err(format!("{label}: it needs a 'public_key' of its own"));
        }
        keys.push(key);
        let mut peer_name = word(s.values("description").first().map_or("", String::as_str));
        let mut number = names.len();
        while peer_name.is_empty() || names.contains(&peer_name) {
            number += 1;
            peer_name = format!("peer{number}");
        }
        let peer = peer(s, &format!("{path} peer {peer_name}"), &name, routes);
        settings.append(peer.map_err(|why| format!("{label}: {why}"))?);
        names.push(peer_name);
    }
    if names.is_empty() {
        return Err("it has no peers".into());
    }
    Ok(Found {
        name,
        path,
        settings,
    })
}

fn peer(s: &Section, path: &str, tunnel: &str, routes: &mut Routes) -> Result<Settings, String> {
    let o = Options::of(s);
    let mut settings = Settings::default();
    // LuCI notes the key of the other side to show it as a QR code
    o.skip(&["description", "private_key"]);
    for (option, leaf) in [
        ("public_key", "public-key"),
        ("preshared_key", "preshared-key"),
        ("endpoint_host", "address"),
        ("persistent_keepalive", "persistent-keepalive"),
    ] {
        let value = o.one(option).filter(|v| !v.is_empty() && *v != "0");
        if let Some(value) = value {
            settings.add(&format!("{path} {leaf}"), value);
        }
    }
    let port = o.one("endpoint_port").unwrap_or(DEFAULT_PORT);
    if o.one("endpoint_host").is_some_and(|h| !h.is_empty()) {
        settings.add(&format!("{path} port"), port);
    }
    let is_off = o.is_on("disabled", false);
    if is_off {
        settings.flag(&format!("{path} disable"));
    }
    let has_routes = o.is_on("route_allowed_ips", false) && !is_off;
    let allowed = o.all("allowed_ips");
    if allowed.is_empty() {
        return Err("it has no 'allowed_ips'".into());
    }
    for net in allowed {
        let net = network_of(net);
        settings.add(&format!("{path} allowed-ips"), &net);
        if has_routes {
            settings.append(routes.behind(&net, tunnel)?);
        }
    }
    o.all_read()?;
    Ok(settings)
}

/// An address alone stands for one host.
fn with_prefix(address: &str) -> String {
    match (address.contains('/'), address.contains(':')) {
        (true, _) => address.into(),
        (_, true) => format!("{address}/128"),
        _ => format!("{address}/32"),
    }
}

/// What a peer may use. WireGuard itself takes `10.0.0.2/24` for `10.0.0.0/24`.
fn network_of(net: &str) -> String {
    let net = with_prefix(net);
    let Some(cidr) = Cidr::parse(&net) else {
        return net;
    };
    let address = match cidr.v6 {
        true => IpAddr::V6(cidr.network().into()),
        false => IpAddr::V4((cidr.network() as u32).into()),
    };
    format!("{address}/{}", cidr.prefix)
}

/// A description as a name.
fn word(text: &str) -> String {
    let known = |c: char| c.is_ascii_alphanumeric() || "_.-".contains(c);
    let text: String = text
        .chars()
        .map(|c| if known(c) { c } else { '-' })
        .collect();
    text.trim_matches('-').into()
}
