//! Interfaces and static routes as `/etc/config/network`.
//!
//! An interface set in the tree takes over the interface section that already
//! uses the port and keeps its name, because firewall zones and the DHCP server
//! refer to interfaces by name. Options that NetCLI does not manage are left
//! alone.
//!
//! An interface of the tree becomes an `interface` section. Bridges, and
//! others with an MTU, also get a `device` section. Members of a bridge have
//! no interface section, because they have no addresses.
pub mod addresses;
mod assign;
mod devices;
pub mod ipv6;
mod pppoe;
mod routes;
mod wireguard;

pub use assign::section_name;
pub use routes::{destination, gateway};

use super::model::{
    device, interfaces, members, new_id, static_addresses, Interface, InterfaceKind, Member,
};
use crate::config::tree::{at, instances, value, values, Node};
use crate::uci::{on, owned, Edits, Section};
use assign::assign;
use pppoe::PPPOE_NAME;

/// Protocols whose sections can be taken over. A DHCPv6 client (`wan6`) shares
/// the port with its IPv4 sibling and only follows it to another device.
const TAKEN_OVER: [&str; 3] = ["static", "dhcp", "none"];

/// Administrative distances, the smallest wins; they become kernel metrics.
const STATIC_DISTANCE: &str = "1";
const DHCP_DISTANCE: &str = "210";

/// Interfaces, their devices, routes and WireGuard peers.
pub fn translate(e: &mut Edits, _: &[Section], tree: &Node) -> Result<(), String> {
    devices::check_bridges(tree)?;
    devices::dissolve_foreign_bridges(e, tree)?;
    let sections = e.sections;
    let manages_ipv6 = ipv6::managed(sections, tree);
    let mut placed = Vec::new();
    for (interface, owner) in assign(sections, tree) {
        let id = match interface.kind {
            InterfaceKind::Pppoe => pppoe::translate(e, tree, &interface, owner)?,
            InterfaceKind::Wireguard => {
                wireguard::interface(e, &interface, owner)?;
                interface.name.clone()
            }
            _ => port(e, &interface, owner, manages_ipv6)?,
        };
        placed.push((interface, id));
    }
    devices::remove_left_bridges(e, &placed);
    release_unused(e, tree, &placed, manages_ipv6);
    if manages_ipv6 {
        ipv6::translate(e, tree, &placed)?;
    }

    let devices = devices::devices(e, tree)?;
    e.replace_all(devices::is_our_device, &devices);
    let routes = routes::translate(sections, tree)?;
    wireguard::peers(e, tree)?;
    routes::replace_foreign(e, &routes);
    let is_route = |s: &Section| ["route", "route6"].contains(&s.kind.as_str());
    e.replace_all(|s| is_route(s) && s.marked(), &routes);
    Ok(())
}

/// The IPv4 side of a port, bridge or VLAN. Returns its section.
fn port(
    e: &mut Edits,
    interface: &Interface,
    owner: Option<&Section>,
    manages_ipv6: bool,
) -> Result<String, String> {
    let sections = e.sections;
    let fail = |why: String| format!("[{}] {why}", interface.path);
    let config = interface.config;
    let mut addresses = values(config, "address");
    addresses.retain(|a| *a != "dhcpv6");
    let proto = match addresses[..] {
        [] => "none",
        ["dhcp"] => "dhcp",
        _ if addresses.contains(&"dhcp") => {
            return Err(fail(
                "'dhcp' cannot be combined with other addresses".into(),
            ))
        }
        _ => "static",
    };
    addresses.retain(|a| !a.contains(':'));
    let device = interface.device.as_str();
    let id = interface.section_id(owner);
    match owner {
        Some(s) if !TAKEN_OVER.iter().any(|p| s.is("proto", p)) => {
            let proto = s.values("proto").join(" ");
            return Err(fail(format!(
                "it is used by '{}' with protocol '{proto}'",
                s.id
            )));
        }
        Some(_) if manages_ipv6 => {}
        Some(s) => {
            let old = s.values("device").first().map_or("", String::as_str);
            for follower in sections {
                if ipv6::is_client(follower) && follower.is("device", old) {
                    e.option(&follower.id, "device", &[device]);
                }
            }
        }
        // a leftover section of this name that uses another device
        None if sections.iter().any(|s| s.id == id) => {
            return Err(fail(format!("the UCI section 'network.{id}' is in use")));
        }
        None => e.create(&id, "interface"),
    }

    e.option(&id, "device", &[device]);
    e.option(&id, "netcli", &["1"]);
    e.option(&id, "proto", &[proto]);
    let ipaddr = match proto {
        "static" => &addresses[..],
        _ => &[],
    };
    e.option(&id, "ipaddr", ipaddr);
    e.option(&id, "netmask", &[]);
    e.option(&id, "broadcast", &[]);
    // a default route learned here must not beat a static one
    match proto {
        "dhcp" => e.option(&id, "metric", &[DHCP_DISTANCE]),
        _ if owner.is_some_and(|s| s.is("metric", DHCP_DISTANCE)) => {
            e.option(&id, "metric", &[]);
        }
        _ => {}
    }
    e.option(&id, "disabled", on(interface.disabled));
    Ok(id)
}

/// Shuts down or removes the interfaces that left the tree.
fn release_unused(e: &mut Edits, tree: &Node, placed: &[(Interface, String)], manages_ipv6: bool) {
    let sections = e.sections;
    let members: Vec<&str> = members(tree).iter().map(|m| m.port).collect();
    for s in sections.iter().filter(|s| s.kind == "interface") {
        let on_member = members.iter().any(|m| s.is("device", m));
        if placed.iter().any(|(_, id)| *id == s.id) {
            continue;
        }
        if s.marked() && wireguard::is_ours(s) {
            e.delete(&s.id);
            continue;
        }
        if s.marked() && !s.values(PPPOE_NAME).is_empty() {
            pppoe::release(e, s);
            continue;
        }
        if ipv6::is_client(s) {
            if manages_ipv6 {
                continue;
            }
            if on_member {
                e.option(&s.id, "netcli", &["1"]);
                e.option(&s.id, "disabled", &["1"]);
            } else if s.marked() {
                e.option(&s.id, "netcli", &[]);
                e.option(&s.id, "disabled", &[]);
            }
        } else if s.marked() && s.values("device").iter().any(|d| s.id == new_id(d)) {
            e.delete(&s.id);
        } else if s.marked() || on_member {
            // not deleted: it is OpenWrt's own, and may be taken over again
            e.option(&s.id, "netcli", &["1"]);
            e.option(&s.id, "proto", &["none"]);
            e.option(&s.id, "ipaddr", &[]);
            e.option(&s.id, "disabled", &["1"]);
        }
    }
}

/// Refuses an interface that cannot carry addresses.
pub fn check_port(tree: &Node, port: &str) -> Result<(), String> {
    match interfaces(tree).iter().find(|i| i.name == port) {
        Some(i) if i.member => Err(format!("interface {port} is a member of a bridge")),
        Some(_) => Ok(()),
        None => Err(format!("interface {port} is not configured")),
    }
}
