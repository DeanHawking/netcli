//! The commands about interfaces, their clients, neighbours and routes.
use super::clients;
use super::routes;
use super::show::{self, View, Which};
use super::tree::VLAN_ID;
use crate::cli::command::{command, Call, Command, Rest, Token};
use crate::cli::options::{flag, value, Options, LAST};
use crate::cli::parser::Match;
use crate::config::address::Family;
use crate::config::interfaces::is_kind;
use crate::config::param::ParamType;
use crate::output::Done;
use crate::show::{plain, table};

const fn interface(ty: ParamType) -> Token {
    Token::Param {
        name: "interface",
        ty,
    }
}

const ETHERNET: Token = interface(ParamType::EthernetName);
const BRIDGE: Token = interface(ParamType::BridgeName);
const PPPOE: Token = interface(ParamType::PppoeName);
const WG: Token = interface(ParamType::WireguardName);
const WLAN: Token = interface(ParamType::WirelessName);
const INTERFACE: Token = interface(ParamType::InterfaceName);

const VLAN: Token = Token::Param {
    name: "vif",
    ty: VLAN_ID,
};

const STATE: Token = Token::Param {
    name: "state",
    ty: ParamType::OneOf(&[
        ("reachable", "Has answered lately"),
        ("stale", "Has not been needed lately"),
        ("failed", "Does not answer"),
        ("permanent", "Entered by hand"),
    ]),
};

const CAPTURE: Token = Token::Rest(Rest::Options(CAPTURE_OPTIONS));

const CAPTURE_OPTIONS: Options = Options(&[
    flag("dump", &["-A"], "Print the content as text"),
    value(
        "filter",
        &[LAST],
        ParamType::Filter,
        "Only packets that match a pcap filter",
    ),
    flag("hexdump", &["-X"], "Print the content in hexadecimal"),
    flag("numeric", &["-nn"], "Do not look up names"),
    value(
        "save",
        &["-w"],
        ParamType::Path,
        "Write the packets to a file",
    ),
    flag("verbose", &["-vvv", "-ne"], "Print more details"),
]);

pub const COMMANDS: &[Command] = &[
    command!(["connect" "interface" PPPOE], "Bring up a PPPoE connection", Run(connect)),
    command!(["disconnect" "interface" PPPOE], "Take down a PPPoE connection", Run(disconnect)),
    command!(["generate" "pki" "wireguard" "key-pair"], "Generate a private and a public key", Run(key_pair)),
    command!(["generate" "pki" "wireguard" "key-pair" "install" "interface" WG], "Generate keys and show how to use them", Run(key_pair)),
    command!(["generate" "pki" "wireguard" "preshared-key"], "Generate a preshared key", Run(preshared_key)),
    command!(["monitor" "traffic" "interface" INTERFACE], "Show the packets on an interface until Ctrl-C", Watch(capture)),
    command!(["monitor" "traffic" "interface" INTERFACE CAPTURE], "Show the packets on an interface until Ctrl-C", Watch(capture)),
    command!(["release" "dhcp" "interface" INTERFACE], "Release the lease of the DHCP client", Run(|c| release(c, Family::V4))),
    command!(["release" "dhcpv6" "interface" INTERFACE], "Release the lease of the DHCPv6 client", Run(|c| release(c, Family::V6))),
    command!(["renew" "dhcp" "interface" INTERFACE], "Renew the lease of the DHCP client", Run(|c| renew(c, Family::V4))),
    command!(["renew" "dhcpv6" "interface" INTERFACE], "Renew the lease of the DHCPv6 client", Run(|c| renew(c, Family::V6))),
    command!(["show" "arp"], "Show the ARP table", Run(|c| neighbors(c, Family::V4))),
    command!(["show" "arp" "interface" INTERFACE], "Only of this interface", Run(|c| neighbors(c, Family::V4))),
    command!(["show" "dhcp" "client" "leases"], "Show what the DHCP clients received", Run(client_leases)),
    command!(["show" "dhcp" "client" "leases" "interface" INTERFACE], "Only of this interface", Run(client_leases)),
    command!(["show" "interfaces"], "Show the interfaces and their addresses", Run(|c| interfaces(c, View::Summary))),
    command!(["show" "interfaces" "bridge"], "Show the bridges", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "bridge" "detail"], "Show everything about them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "bridge" BRIDGE], "Show everything about one of them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "bridge" BRIDGE "brief"], "Only status and addresses", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "bridge" BRIDGE "vif" VLAN], "Show a VLAN on it", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "bridge" BRIDGE "vif" VLAN "brief"], "Only status and addresses", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "counters"], "Show the traffic of all interfaces", Run(|c| interfaces(c, View::Counters))),
    command!(["show" "interfaces" "detail"], "Show everything about all interfaces", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "ethernet"], "Show the Ethernet interfaces", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "ethernet" "detail"], "Show everything about them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "ethernet" ETHERNET], "Show everything about one of them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "ethernet" ETHERNET "brief"], "Only status and addresses", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "ethernet" ETHERNET "physical"], "Show speed, driver and link modes", Run(|c| interfaces(c, View::Physical))),
    command!(["show" "interfaces" "ethernet" ETHERNET "vif" VLAN], "Show a VLAN on it", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "ethernet" ETHERNET "vif" VLAN "brief"], "Only status and addresses", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "json"], "Show interface status as raw JSON", Run(interfaces_json)),
    command!(["show" "interfaces" "pppoe"], "Show the PPPoE interfaces", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "pppoe" "detail"], "Show everything about them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "pppoe" PPPOE], "Show everything about one of them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "wireguard"], "Show the WireGuard interfaces", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "wireguard" "detail"], "Show everything about them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "wireguard" WG], "Show everything about one of them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "wireguard" WG "allowed-ips"], "Show the networks behind each peer", Run(wireguard_part)),
    command!(["show" "interfaces" "wireguard" WG "endpoints"], "Show the addresses of the peers", Run(wireguard_part)),
    command!(["show" "interfaces" "wireguard" WG "peers"], "Show the public keys of the peers", Run(wireguard_part)),
    command!(["show" "interfaces" "wireguard" WG "public-key"], "Show the public key of the tunnel", Run(wireguard_part)),
    command!(["show" "interfaces" "wireguard" WG "summary"], "Show the tunnel, its peers and their handshakes", Run(wireguard)),
    command!(["show" "interfaces" "wireless"], "Show the WiFi networks", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "interfaces" "wireless" "detail"], "Show everything about them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "wireless" WLAN], "Show everything about one of them", Run(|c| interfaces(c, View::Detail))),
    command!(["show" "interfaces" "wireless" WLAN "brief"], "Only status and addresses", Run(|c| interfaces(c, View::Brief))),
    command!(["show" "ip" "neighbors"], "Show the ARP table", Run(|c| neighbors(c, Family::V4))),
    command!(["show" "ip" "neighbors" "interface" INTERFACE], "Only of this interface", Run(|c| neighbors(c, Family::V4))),
    command!(["show" "ip" "neighbors" "state" STATE], "Only those in this state", Run(|c| neighbors(c, Family::V4))),
    command!(["show" "ip" "route"], "Show the IPv4 routing table", Run(|c| routes(c, Family::V4))),
    command!(["show" "ipv6" "neighbors"], "Show the IPv6 neighbor table", Run(|c| neighbors(c, Family::V6))),
    command!(["show" "ipv6" "neighbors" "interface" INTERFACE], "Only of this interface", Run(|c| neighbors(c, Family::V6))),
    command!(["show" "ipv6" "neighbors" "state" STATE], "Only those in this state", Run(|c| neighbors(c, Family::V6))),
    command!(["show" "ipv6" "route"], "Show the IPv6 routing table", Run(|c| routes(c, Family::V6))),
];

/// `show interfaces [<kind> [<name> [vif <number>]]] ...`
fn interfaces(c: &Call, view: View) -> Done {
    let name = c.command.param("interface");
    let name = name.map(|name| match c.command.param("vif") {
        Some(vid) => format!("{name}.{vid}"),
        None => name.to_string(),
    });
    let which = match (&name, c.command.command.tokens.get(2)) {
        (Some(name), _) => Which::One(name),
        (None, Some(Token::Literal(kind))) if is_kind(kind) => Which::Kind(kind),
        _ => Which::All,
    };
    show::show(c.env, &c.tree(), &which, view)
}

fn interfaces_json(c: &Call) -> Done {
    plain(c.env, &["ubus", "call", "network.interface", "dump"])
}

fn connect(c: &Call) -> Done {
    clients::connect(c.env, &c.tree(), c.param("interface"))
}

fn disconnect(c: &Call) -> Done {
    clients::disconnect(c.env, &c.tree(), c.param("interface"))
}

fn renew(c: &Call, family: Family) -> Done {
    clients::renew(c.env, &c.tree(), c.param("interface"), family)
}

fn release(c: &Call, family: Family) -> Done {
    clients::release(c.env, &c.tree(), c.param("interface"), family)
}

fn client_leases(c: &Call) -> Done {
    clients::leases(c.env, c.command.param("interface"))
}

/// The option of `ip` for a family.
fn option(family: Family) -> &'static str {
    match family {
        Family::V4 => "-4",
        Family::V6 => "-6",
    }
}

fn routes(c: &Call, family: Family) -> Done {
    let argv = ["ip", option(family), "route", "show"];
    table(c.env, &argv, |text| routes::routes(text, family))
}

fn neighbors(c: &Call, family: Family) -> Done {
    let mut argv = vec!["ip", option(family), "neigh", "show"];
    let state = c.command.param("state");
    argv.extend(state.into_iter().flat_map(|s| ["nud", s]));
    let interface = c.command.param("interface");
    table(c.env, &argv, |text| routes::neighbors(text, interface))
}

/// Line by line, for filters behind the command.
fn capture(m: &Match, _: bool) -> Result<Vec<String>, String> {
    let interface = m.param("interface").unwrap_or_default();
    let mut argv = ["tcpdump", "-l", "-i", interface]
        .map(String::from)
        .to_vec();
    argv.extend(CAPTURE_OPTIONS.arguments(&m.rest)?);
    Ok(argv)
}

fn wireguard(c: &Call) -> Done {
    plain(c.env, &["wg", "show", c.param("interface")])
}

/// `wg` names the parts like the commands.
fn wireguard_part(c: &Call) -> Done {
    let part = match c.command.command.tokens.last() {
        Some(Token::Literal(part)) => part,
        _ => "",
    };
    plain(c.env, &["wg", "show", c.param("interface"), part])
}

fn preshared_key(c: &Call) -> Done {
    plain(c.env, &["wg", "genpsk"])
}

/// Generates a private key and works out the public one.
fn key_pair(c: &Call) -> Done {
    let private = c.env.runner.run(&["wg", "genkey"]);
    if !private.success {
        return Err(private.stderr);
    }
    let public = c
        .env
        .runner
        .run_shielded(&["wg", "pubkey"], &private.stdout);
    if !public.success {
        return Err(public.stderr);
    }
    let (private, public) = (private.stdout.trim(), public.stdout.trim());
    Ok(match c.command.param("interface") {
        None => format!("Private key: {private}\nPublic key: {public}\n"),
        Some(name) => format!(
            "In configuration mode, enter:\n\
             set interfaces wireguard {name} private-key {private}\n\n\
             Public key for the other end: {public}\n"
        ),
    })
}
