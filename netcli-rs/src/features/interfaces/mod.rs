//! Ports, bridges, VLANs, PPPoE, WireGuard, the addresses of WiFi networks and
//! static routes: all that is in `/etc/config/network`.
//!
//! Other features ask here which interfaces there are.
mod advice;
mod check;
mod clients;
mod commands;
mod import;
mod model;
mod protocols;
mod routes;
mod show;
#[cfg(test)]
mod test_rig;
#[cfg(test)]
mod tests;
mod tree;
mod uci;

pub use import::{network, wireless_names, Network};
pub use model::{
    active_rules, device, interfaces, members, static_addresses, waits_for_peers, Interface,
    InterfaceKind, Overview,
};
pub use uci::{check_port, ipv6, section_name};

use crate::apply::{Need, Service};
use crate::config::tree::{values, Node};
use crate::registry::Feature;
use crate::system::runner::Env;
use crate::uci::Package;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    tree: &[tree::TREE, protocols::TREE],
    packages: &[Package::new(
        "network",
        &["addresses", "allowed_ips", "ports"],
        uci::translate,
    )],
    services: &[Service {
        reloaded: renew_tunnels,
        ..Service::new("network", &["network", "wireless"])
    }],
    // protocols of netifd, which looks for them when it starts
    needs: &[
        Need {
            node: "interfaces pppoe",
            file: "lib/netifd/proto/ppp.sh",
            package: "ppp-mod-pppoe",
            reboot: true,
        },
        Need {
            node: "interfaces wireguard",
            file: "lib/netifd/proto/wireguard.sh",
            package: "wireguard-tools",
            reboot: true,
        },
    ],
    check: check::check,
    advice: advice::advice,
    import: import::import,
    ..Feature::NONE
};

/// netifd does not notice when only the peers of a tunnel changed. This makes
/// it read them again, without interrupting the tunnel.
fn renew_tunnels(env: &Env, tree: &Node) {
    for name in values(tree, "interfaces wireguard") {
        let object = format!("network.interface.{name}");
        // fails if it is down, and then there is nothing to renew
        let argv = ["ubus", "call", &object, "renew"];
        env.runner.run_shielded(&argv, "");
    }
}
