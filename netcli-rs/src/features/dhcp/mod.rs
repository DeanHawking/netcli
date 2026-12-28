//! DNS, DHCP and router advertisements: what the hosts of a network ask the
//! router for.
mod advice;
mod commands;
mod import;
mod leases;
mod restart;
mod tree;
mod uci;

use crate::apply::Service;
use crate::registry::Feature;
use crate::uci::Package;

pub const FEATURE: Feature = Feature {
    commands: commands::COMMANDS,
    tree: tree::TREE,
    packages: &[Package::new(
        "dhcp",
        &["dhcp_option", "dns", "domain", "ra_flags", "server"],
        uci::translate,
    )],
    services: &[
        Service {
            watched: true,
            ..Service::new("dnsmasq", &["dhcp", "system"])
        },
        Service {
            watched: true,
            restart_for: restart::is_needed,
            ..Service::new("odhcpd", &["dhcp", "network", "system"])
        },
    ],
    advice: advice::advice,
    import: import::import,
    ..Feature::NONE
};
