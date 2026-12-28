//! `/etc/config/network` as settings of the tree.
//!
//! An interface is taken as a whole or not at all. Options that `translate`
//! leaves alone may stay behind: they go on working.
mod bridges;
mod ipv6;
mod networks;
mod ports;
mod pppoe;
mod routes;
mod wireguard;
mod wireless;

pub use networks::{network, Network};
pub use wireless::wireless_names;

use super::model::interfaces;
use super::uci::{gateway, ipv6 as uci6};
use crate::uci::{Import, Notes, Options, Present, Section, Settings};
use bridges::bridges;
use ports::Place;
use routes::Routes;

const PACKAGE: &str = "network";

/// An interface as it can be set in the tree.
struct Found {
    /// `br0`
    name: String,
    /// `interfaces bridge br0`
    path: String,
    /// What it needs to exist, or all of it.
    settings: Settings,
}

/// An interface section that is in the tree now.
struct Taken<'a> {
    section: &'a Section,
    options: Options<'a>,
    /// As in `Found`.
    name: String,
    path: String,
}

pub fn import(present: &Present, into: &mut Import) {
    let network = present.sections(PACKAGE);
    let bridges = bridges(network, into);
    let wireless = wireless::networks(network, present.sections("wireless"));
    let place = Place {
        network,
        bridges,
        wireless,
    };
    let mut routes = Routes::default();
    let taken = sections(&place, &mut routes, into);
    devices(&place, &taken, into);
    ipv6::import(present, &taken, into);
    for t in &taken {
        leftovers(t, &mut routes, into);
    }
    routes.import(network, &taken, into);

    let known = [
        "interface",
        "device",
        "bridge-vlan",
        "globals",
        "route",
        "route6",
    ];
    for s in network {
        let is_peer = s.kind.starts_with("wireguard_");
        if !known.contains(&s.kind.as_str()) && !is_peer {
            into.notes.keep(PACKAGE, s, "");
        }
    }
}

/// The interface sections without their IPv6 side.
fn sections<'a>(place: &Place<'a>, routes: &mut Routes, into: &mut Import) -> Vec<Taken<'a>> {
    // PPPoE and WireGuard come last: they refer to ports and to routes
    let rank = |s: &Section| match s.values("proto").first().map(String::as_str) {
        Some("pppoe") => 1,
        Some("wireguard") => 2,
        _ => 0,
    };
    let is_own = |s: &&Section| s.kind == "interface" && !s.is("device", "lo");
    let all = place.network.iter().filter(is_own);
    let mut sorted: Vec<&Section> = all.filter(|s| !uci6::is_client(s)).collect();
    sorted.sort_by_key(|s| rank(s));

    let mut taken: Vec<Taken> = Vec::new();
    for section in sorted {
        let options = Options::of(section);
        let mut with_peers = routes.clone();
        let found = match rank(section) {
            1 => pppoe::connection(&options, place, &taken),
            2 => wireguard::tunnel(&options, place.network, &mut with_peers),
            _ => ports::port(&options, place, &taken),
        };
        match found.and_then(|f| into.set(&f.settings).map(|()| f)) {
            Ok(Found { name, path, .. }) => {
                *routes = with_peers;
                taken.push(Taken {
                    section,
                    options,
                    name,
                    path,
                });
            }
            Err(why) => into.notes.keep(PACKAGE, section, &why),
        }
    }
    taken
}

/// MTUs, and what bridges lose.
fn devices(place: &Place, taken: &[Taken], into: &mut Import) {
    let used = |name: &str| interfaces(&into.tree).iter().any(|i| i.name == name);
    for settings in place.devices(used) {
        // an MTU that NetCLI does not know stays in OpenWrt's section
        let _ = into.set(&settings);
    }
    for bridge in &place.bridges {
        if !bridge.lost.is_empty() && taken.iter().any(|t| t.name == bridge.new) {
            into.notes
                .lose(PACKAGE, bridge.section, &bridge.lost.join(", "));
        }
    }
}

/// The options that are left when an interface is in the tree.
fn leftovers(t: &Taken, routes: &mut Routes, into: &mut Import) {
    let is_static = t.section.is("proto", "static");
    if let Some(gateway) = gateway(t.section, false) {
        let route = routes.via(gateway, t, false);
        if let Err(why) = route.and_then(|r| into.set(&r)) {
            into.notes
                .keep(PACKAGE, t.section, &format!("gateway: {why}"));
        }
    }
    let lost: &[&'static str] = match t.section.is("proto", "dhcp") {
        true => &["metric", "broadcast", "ipaddr", "netmask"],
        false => &["broadcast"],
    };
    for option in lost {
        if !t.section.values(option).is_empty() {
            into.notes.lose(PACKAGE, t.section, option);
        }
    }
    t.options.skip(lost);
    t.options.skip(&["proto"]);
    if is_static {
        t.options.skip(&["gateway", "metric"]);
    }
    into.notes.keep_rest(PACKAGE, &t.options);
}
