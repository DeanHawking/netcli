//! WireGuard tunnels. netifd's protocol handler names the device like the
//! section, and finds the peers by the type of their sections.
use super::*;

/// Whether a section is a tunnel.
pub fn is_ours(s: &Section) -> bool {
    s.kind == "interface" && s.is("proto", "wireguard")
}

/// The tunnel itself, without its peers.
pub fn interface(
    e: &mut Edits,
    interface: &Interface,
    owner: Option<&Section>,
) -> Result<(), String> {
    let fail = |why: String| format!("[{}] {why}", interface.path);
    let id = interface.name.as_str();
    let config = interface.config;
    let addresses = values(config, "address");
    if addresses.iter().any(|a| a.starts_with("dhcp")) {
        return Err(fail("a tunnel needs a static address".into()));
    }
    for leaf in ["address", "private-key", "peer"] {
        if values(config, leaf).is_empty() {
            return Err(fail(format!("'{leaf}' must be set")));
        }
    }
    if owner.is_none() {
        if e.sections.iter().any(|s| s.id == id) {
            return Err(fail(format!("the UCI section 'network.{id}' is in use")));
        }
        e.create(id, "interface");
    }
    let mut mark = values(config, "fwmark");
    mark.retain(|m| *m != "0");
    for (name, values) in [
        ("netcli", &["1"][..]),
        ("proto", &["wireguard"]),
        ("private_key", &values(config, "private-key")),
        ("addresses", &addresses),
        ("listen_port", &values(config, "port")),
        ("fwmark", &mark),
        ("mtu", &[value(config, "mtu").unwrap_or("1420")]),
        ("disabled", on(interface.disabled)),
    ] {
        e.option(id, name, values);
    }
    Ok(())
}

/// A section for each peer.
pub fn peers(e: &mut Edits, tree: &Node) -> Result<(), String> {
    let mut wanted = Vec::new();
    for (interface, config) in instances(tree, "interfaces wireguard") {
        let mut keys = Vec::new();
        for (name, peer) in instances(config, "peer") {
            let fail =
                |why: String| format!("[interfaces wireguard {interface} peer {name}] {why}");
            let Some(key) = value(peer, "public-key") else {
                return Err(fail("'public-key' must be set".into()));
            };
            if keys.contains(&key) {
                return Err(fail("another peer has the same 'public-key'".into()));
            }
            keys.push(key);
            let allowed = values(peer, "allowed-ips");
            if allowed.is_empty() {
                return Err(fail("'allowed-ips' must be set".into()));
            }
            if peer.get("address").is_some() != peer.get("port").is_some() {
                return Err(fail(
                    "'address' needs 'port', and 'port' needs 'address'".into(),
                ));
            }
            wanted.push(owned(
                format!("netcli_{interface}_peer{}", keys.len()),
                &format!("wireguard_{interface}"),
                &[
                    ("description", &[name]),
                    ("public_key", &[key]),
                    ("preshared_key", &values(peer, "preshared-key")),
                    ("allowed_ips", &allowed),
                    ("endpoint_host", &values(peer, "address")),
                    ("endpoint_port", &values(peer, "port")),
                    (
                        "persistent_keepalive",
                        &values(peer, "persistent-keepalive"),
                    ),
                    ("disabled", on(peer.get("disable").is_some())),
                ],
            ));
        }
    }
    let is_peer = |s: &Section| s.kind.starts_with("wireguard_");
    // a peer that is not in the tree must not get in
    for s in e.sections.iter().filter(|s| is_peer(s) && !s.marked()) {
        if wanted.iter().any(|w| w.kind == s.kind) {
            e.option(&s.id, "disabled", &["1"]);
        }
    }
    e.replace_all(|s| is_peer(s) && s.marked(), &wanted);
    Ok(())
}
