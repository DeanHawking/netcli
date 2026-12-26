//! The commands about the servers of a network and their clients.
use super::leases;
use crate::cli::command::SessionAction::Restart;
use crate::cli::command::{command, Call, Command};
use crate::output::Done;
use crate::show::{plain, table, ubus};

// dnsmasq is both the DHCP and the DNS server, odhcpd the DHCPv6 server and the
// router advertisements
pub const COMMANDS: &[Command] = &[
    command!(["reset" "dns" "forwarding" "all"], "Empty the cache of the DNS server", Run(empty_cache)),
    command!(["restart" "dhcp" "server"], "Restart the DHCP server", Session(Restart("service dhcp-server", "dnsmasq"))),
    command!(["restart" "dhcpv6" "server"], "Restart the DHCPv6 server", Session(Restart("service dhcpv6-server", "odhcpd"))),
    command!(["restart" "dns" "forwarding"], "Restart the DNS server", Session(Restart("service dns forwarding", "dnsmasq"))),
    command!(["restart" "router-advert"], "Restart the router advertisements", Session(Restart("service router-advert", "odhcpd"))),
    command!(["show" "dhcp" "server" "leases"], "Show addresses given out by the DHCP server", Run(leases4)),
    command!(["show" "dhcpv6" "server" "leases"], "Show addresses given out by the DHCPv6 server", Run(leases6)),
];

/// Reloading makes dnsmasq drop its cache.
fn empty_cache(c: &Call) -> Done {
    plain(c.env, &["/etc/init.d/dnsmasq", "reload"])
}

/// The file exists as soon as dnsmasq serves DHCP.
fn leases4(c: &Call) -> Done {
    table(c.env, &["cat", "/tmp/dhcp.leases"], leases::leases)
}

fn leases6(c: &Call) -> Done {
    ubus(c.env, "dhcp", "ipv6leases", leases::leases6)
}
