//! The `device` sections: bridges with their VLANs, and MTUs.
use super::*;
use crate::config::interfaces::is_wireless;
use std::collections::BTreeSet;

/// Of a port without `mtu`.
const DEFAULT_MTU: u32 = 1500;

/// Each VLAN of a bridge is a UCI section.
const MAX_BRIDGE_VLANS: usize = 256;

/// Whether a device section was made by NetCLI.
pub(super) fn is_our_device(s: &Section) -> bool {
    ["device", "bridge-vlan"].contains(&s.kind.as_str()) && s.id.starts_with("netcli_")
}

/// Whether a device section is a bridge of somebody else.
pub(super) fn is_foreign_bridge(s: &Section) -> bool {
    s.is("type", "bridge") && !is_our_device(s)
}

/// Refuses bridges that netifd could not set up as asked.
pub(super) fn check_bridges(tree: &Node) -> Result<(), String> {
    let interfaces = interfaces(tree);
    let members = members(tree);
    for (i, member) in members.iter().enumerate() {
        let port = member.port;
        let fail = |why: String| {
            let bridge = member.bridge;
            Err(format!(
                "[interfaces bridge {bridge} member interface {port}] {why}"
            ))
        };
        if let Some(other) = members[..i].iter().find(|m| m.port == port) {
            return fail(format!("it already is a member of {}", other.bridge));
        }
        let configured = interfaces.iter().find(|i| i.name == port);
        if configured.is_some_and(|i| i.config.get("address").is_some()) {
            return fail("it has an 'address' of its own".into());
        }
        let is_source = |i: &&Interface| value(i.config, "source-interface") == Some(port);
        if let Some(i) = interfaces.iter().find(is_source) {
            return fail(format!("it is the source-interface of {}", i.name));
        }
        if is_wireless(port) && configured.is_none() {
            return fail(format!("{port} is not configured"));
        }
        if is_wireless(port) && member.vlan_aware {
            if member.config.get("allowed-vlan").is_some() {
                return fail("a WiFi network can only be in one VLAN: use 'native-vlan'".into());
            }
            if member.config.get("native-vlan").is_none() {
                return fail("'native-vlan' must be set: the VLAN of the WiFi network".into());
            }
            let network = member.network();
            if !interfaces.iter().any(|i| i.name == network) {
                return fail(format!("{network} is not configured"));
            }
        }
        if configured.is_none() && port.contains('.') {
            return fail("this VLAN is not configured".into());
        }
        let vlans = ["allowed-vlan", "native-vlan"];
        if member.vlan_aware {
            if configured.is_some_and(|i| i.config.get("vif").is_some()) {
                return fail("it has VLAN subinterfaces ('vif')".into());
            }
        } else if vlans.iter().any(|v| member.config.get(v).is_some()) {
            return fail("VLAN options need 'enable-vlan' on the bridge".into());
        }
    }
    for (bridge, config) in instances(tree, "interfaces bridge") {
        let vifs = values(config, "vif");
        if config.get("enable-vlan").is_none() && !vifs.is_empty() {
            return Err(format!(
                "[interfaces bridge {bridge}] 'vif' needs 'enable-vlan'"
            ));
        }
        if vifs.contains(&"1") {
            return Err(format!(
                "[interfaces bridge {bridge} vif 1] VLAN 1 is the bridge itself"
            ));
        }
    }
    Ok(())
}

/// Bridges that are not NetCLI's lose their ports to the tree: either all of
/// them, or the commit is refused.
pub(super) fn dissolve_foreign_bridges(e: &mut Edits, tree: &Node) -> Result<(), String> {
    let sections = e.sections;
    let interfaces = interfaces(tree);
    let members = members(tree);
    let used = |port: &str| {
        interfaces.iter().any(|i| i.name == port) || members.iter().any(|m| m.port == port)
    };
    for bridge in sections.iter().filter(|s| is_foreign_bridge(s)) {
        let ports = bridge.values("ports");
        let name = bridge.values("name").first().map_or("", String::as_str);
        let Some(port) = ports.iter().find(|p| used(p)) else {
            if used(name) {
                e.delete(&bridge.id);
            }
            continue;
        };
        if let Some(other) = ports.iter().find(|p| !used(p)) {
            return Err(format!(
                "[interfaces ethernet {port}] the port shares bridge '{name}' with {other}, \
                 which is not configured here"
            ));
        }
        let vlan = format!("{name}.");
        let uses_vlan = |s: &&Section| {
            s.values("device").iter().any(|d| d.starts_with(&vlan))
                || s.is("device", name) && s.kind == "bridge-vlan"
        };
        if let Some(s) = sections.iter().filter(|s| !s.marked()).find(uses_vlan) {
            return Err(format!(
                "[interfaces ethernet {port}] '{}' uses VLANs of bridge '{name}'",
                s.id
            ));
        }
        e.delete(&bridge.id);
    }
    Ok(())
}

/// Bridges without ports whose interface now is on another one.
pub(super) fn remove_left_bridges(e: &mut Edits, placed: &[(Interface, String)]) {
    let sections = e.sections;
    let empty = |s: &&Section| is_foreign_bridge(s) && s.values("ports").is_empty();
    for bridge in sections.iter().filter(empty) {
        let name = bridge.values("name").first().map_or("", String::as_str);
        let mut users = sections
            .iter()
            .filter(|s| s.kind == "interface" && s.is("device", name))
            .peekable();
        let moved = |s: &Section| placed.iter().any(|(i, id)| *id == s.id && i.device != name);
        if users.peek().is_some() && users.all(moved) {
            e.delete(&bridge.id);
        }
    }
}

/// The `device` sections: bridges, and what has an MTU of its own.
pub(super) fn devices(e: &mut Edits, tree: &Node) -> Result<Vec<Section>, String> {
    let sections = e.sections;
    // netifd also gives the MTU of a PPPoE interface to the port below it,
    // unless the port has a section
    let pppoe = instances(tree, "interfaces pppoe");
    let below_mtu = |name: &str| {
        let on = |c: &Node| value(c, "source-interface") == Some(name);
        pppoe.iter().any(|(_, c)| on(c) && c.get("mtu").is_some())
    };
    let interfaces = interfaces(tree);
    let mtu_of = |name: &str| {
        let config = interfaces.iter().find(|i| i.name == name)?.config;
        value(config, "mtu")?.parse::<u32>().ok()
    };
    let mut wanted = Vec::new();
    for interface in &interfaces {
        let name = interface.name.as_str();
        let id = format!("netcli_{}", new_id(name));
        let mtu = values(interface.config, "mtu");
        let named: (&str, &[&str]) = ("name", &[name]);
        if interface.kind.is_tunnel() {
            continue;
        }
        if let InterfaceKind::Bridge { .. } = interface.kind {
            bridge(interface, &id, tree, &mut wanted)?;
            continue;
        }
        if let InterfaceKind::Vlan { parent, vid } = interface.kind {
            // the kernel would refuse it, and nobody would notice
            if mtu_of(name) > Some(mtu_of(parent).unwrap_or(DEFAULT_MTU)) {
                return Err(format!(
                    "[{}] 'mtu' cannot be larger than that of {parent}",
                    interface.path
                ));
            }
            if !mtu.is_empty() || below_mtu(name) {
                let vlan: [(&str, &[&str]); 3] =
                    [("type", &["8021q"]), ("ifname", &[parent]), ("vid", &[vid])];
                let options = [&[named, ("mtu", &mtu)], &vlan[..]].concat();
                wanted.push(owned(id, "device", &options));
            }
            continue;
        }
        let foreign = sections
            .iter()
            .find(|s| s.kind == "device" && !is_our_device(s) && s.is("name", name));
        if let Some(d) = foreign {
            e.option(&d.id, "mtu", &mtu);
        } else if !mtu.is_empty() || below_mtu(name) {
            wanted.push(owned(id, "device", &[named, ("mtu", &mtu)]));
        }
    }
    Ok(wanted)
}

/// The device of a bridge and its VLANs.
fn bridge(
    interface: &Interface,
    id: &str,
    tree: &Node,
    out: &mut Vec<Section>,
) -> Result<(), String> {
    let name = interface.name.as_str();
    let interfaces = interfaces(tree);
    let disabled = |port: &str| interfaces.iter().any(|i| i.name == port && i.disabled);
    let members: Vec<Member> = members(tree)
        .into_iter()
        // netifd adds WiFi by itself
        .filter(|m| m.bridge == name && !disabled(m.port) && !is_wireless(m.port))
        .collect();
    let ports: Vec<&str> = members.iter().map(|m| m.port).collect();
    let vlan_aware = interface.kind == InterfaceKind::Bridge { vlan_aware: true };
    out.push(owned(
        id.to_string(),
        "device",
        &[
            ("name", &[name]),
            ("type", &["bridge"]),
            ("ports", &ports),
            // a bridge without ports exists nevertheless
            ("bridge_empty", &["1"]),
            ("vlan_filtering", on(vlan_aware)),
            ("stp", on(interface.config.get("stp").is_some())),
            ("mtu", &values(interface.config, "mtu")),
        ],
    ));
    if !vlan_aware {
        return Ok(());
    }

    let mut allowed = Vec::new();
    for member in &members {
        let mut vlans = BTreeSet::new();
        for range in values(member.config, "allowed-vlan") {
            let (first, last) = range.split_once('-').unwrap_or((range, range));
            if let (Ok(first), Ok(last)) = (first.parse::<u32>(), last.parse::<u32>()) {
                vlans.extend(first..=last);
            }
        }
        let native = value(member.config, "native-vlan").and_then(|v| v.parse::<u32>().ok());
        vlans.extend(native);
        allowed.push((member.port, vlans, native));
    }
    // 1 is the bridge itself, see `Interface::device`
    let mut all = BTreeSet::from([1]);
    let vifs = values(interface.config, "vif");
    all.extend(vifs.iter().filter_map(|v| v.parse::<u32>().ok()));
    all.extend(allowed.iter().flat_map(|(_, vlans, _)| vlans));
    if all.len() > MAX_BRIDGE_VLANS {
        return Err(format!(
            "[interfaces bridge {name}] more than {MAX_BRIDGE_VLANS} VLANs are not supported"
        ));
    }
    for vlan in all {
        let ports: Vec<String> = allowed
            .iter()
            .filter(|(_, vlans, _)| vlans.contains(&vlan))
            .map(|(port, _, native)| match *native == Some(vlan) {
                true => format!("{port}:u*"),
                false => format!("{port}:t"),
            })
            .collect();
        let ports: Vec<&str> = ports.iter().map(String::as_str).collect();
        out.push(owned(
            format!("{id}_vlan{vlan}"),
            "bridge-vlan",
            &[
                ("device", &[name]),
                ("vlan", &[&vlan.to_string()]),
                ("ports", &ports),
            ],
        ));
    }
    Ok(())
}
