//! `interfaces`: ports, bridges, PPPoE and WireGuard, and what a WiFi network
//! has in common with them.
use crate::config::common::{DESCRIPTION, DISABLE_ENTRY, PORT_NUMBER};
use crate::config::param::ParamType;
use crate::config::schema::{flag, leaf, multi, node, tag, Schema};

/// Of a route: the smallest wins.
pub const DISTANCE: ParamType = ParamType::Number(1, 255, &[("<1-255>", "Distance")]);

pub const TREE: Schema = node(
    "interfaces",
    "Network interfaces",
    &[
        tag("bridge", "Bridge", ParamType::BridgeName, BRIDGE),
        tag(
            "ethernet",
            "Ethernet interface",
            ParamType::EthernetName,
            ETHERNET,
        ),
        tag("pppoe", "PPPoE client", ParamType::PppoeName, PPPOE),
        tag(
            "wireguard",
            "WireGuard tunnel",
            ParamType::WireguardName,
            WIREGUARD,
        ),
        tag(
            "wireless",
            "WiFi network",
            ParamType::WirelessName,
            WIRELESS,
        ),
    ],
);

const DHCPV6_OPTIONS: Schema = node(
    "dhcpv6-options",
    "DHCPv6 client",
    &[
        flag("no-release", "Keep the addresses when the connection ends"),
        tag(
            "pd",
            "Prefix delegation: networks from the provider",
            ParamType::Number(0, 0, &[("0", "The only delegation supported")]),
            PREFIX_DELEGATION,
        ),
    ],
);

const PREFIX_DELEGATION: &[Schema] = &[
    tag(
        "interface",
        "Interface that gets a network",
        ParamType::InterfaceName,
        &[
            leaf(
                "address",
                "Host part of the address there (default EUI-64)",
                ParamType::Number(
                    1,
                    4_294_967_295,
                    &[("<1-4294967295>", "1 gives an address that ends in ::1")],
                ),
            ),
            leaf(
                "sla-id",
                "Number of the network within the prefix (default 0)",
                ParamType::Number(0, 65_535, &[("<0-65535>", "Number")]),
            ),
        ],
    ),
    leaf(
        "length",
        "Prefix length to ask for (default 64)",
        ParamType::Number(32, 64, &[("<32-64>", "Prefix length")]),
    ),
];

const IPV6: Schema = node(
    "ipv6",
    "IPv6 parameters",
    &[node(
        "address",
        "How to get an address",
        &[flag("autoconf", "From router advertisements (SLAAC)")],
    )],
);

const DISABLE: Schema = flag("disable", "Administratively disable the interface");

const ADDRESS: Schema = multi("address", "IP address", ParamType::InterfaceAddress);

const MTU: Schema = leaf(
    "mtu",
    "Largest packet",
    ParamType::Number(68, 9000, &[("<68-9000>", "MTU in bytes")]),
);

const VLANS: Schema = tag("vif", "VLAN on this interface", VLAN_ID, VIF);

pub const VLAN_ID: ParamType = ParamType::Number(1, 4094, &[("<1-4094>", "VLAN number")]);

const ETHERNET: &[Schema] = &[
    ADDRESS,
    DESCRIPTION,
    DHCPV6_OPTIONS,
    DISABLE,
    IPV6,
    MTU,
    VLANS,
];

const BRIDGE: &[Schema] = &[
    ADDRESS,
    DESCRIPTION,
    DHCPV6_OPTIONS,
    DISABLE,
    flag(
        "enable-vlan",
        "Tell VLANs apart; the bridge itself is in VLAN 1",
    ),
    IPV6,
    node(
        "member",
        "Ports of the bridge",
        &[tag(
            "interface",
            "Port",
            ParamType::BridgeMember,
            BRIDGE_PORT,
        )],
    ),
    MTU,
    flag("stp", "Avoids loops between bridges (STP)"),
    VLANS,
];

const PPPOE: &[Schema] = &[
    leaf(
        "access-concentrator",
        "Connect only to the access concentrator of this name",
        ParamType::Word,
    ),
    node(
        "authentication",
        "Account at the provider",
        &[
            leaf("password", "Password", ParamType::Text),
            leaf("username", "User name", ParamType::Text),
        ],
    ),
    leaf(
        "default-route-distance",
        "Distance of the default route (default 1)",
        DISTANCE,
    ),
    DESCRIPTION,
    DHCPV6_OPTIONS,
    DISABLE,
    leaf(
        "host-uniq",
        "Host-Uniq tag that the provider expects",
        ParamType::HostUniq,
    ),
    node(
        "ip",
        "IPv4 parameters",
        &[leaf(
            "adjust-mss",
            "Limit the segment size of TCP connections",
            ParamType::OneOf(&[("clamp-mss-to-pmtu", "To what fits the MTU of the path")]),
        )],
    ),
    IPV6,
    leaf(
        "mtu",
        "Largest packet (default 1492)",
        ParamType::Number(68, 1500, &[("<68-1500>", "MTU in bytes")]),
    ),
    flag("no-default-route", "Do not install a default route"),
    flag("no-peer-dns", "Do not use the DNS servers of the provider"),
    leaf(
        "service-name",
        "Connect only to access concentrators that offer this service",
        ParamType::Word,
    ),
    leaf(
        "source-interface",
        "Interface the modem is connected to",
        ParamType::InterfaceName,
    ),
];

/// The rest is in `features/wireless`.
const WIRELESS: &[Schema] = &[ADDRESS, DESCRIPTION, DHCPV6_OPTIONS, DISABLE, IPV6];

const WIREGUARD: &[Schema] = &[
    ADDRESS,
    DESCRIPTION,
    DISABLE,
    leaf(
        "fwmark",
        "Mark of the encrypted packets",
        ParamType::Number(0, 4_294_967_295, &[("<0-4294967295>", "Number, 0: none")]),
    ),
    leaf(
        "mtu",
        "Largest packet (default 1420)",
        ParamType::Number(68, 9000, &[("<68-9000>", "MTU in bytes")]),
    ),
    tag(
        "peer",
        "Other end of the tunnel",
        ParamType::Word,
        WIREGUARD_PEER,
    ),
    leaf("port", "UDP port to listen on", PORT_NUMBER),
    leaf(
        "private-key",
        "Private key of this router",
        ParamType::WireguardKey,
    ),
];

const WIREGUARD_PEER: &[Schema] = &[
    leaf(
        "address",
        "IP address of the peer; it must connect by itself if not set",
        ParamType::Ip,
    ),
    multi(
        "allowed-ips",
        "Addresses behind the peer; routes to them are not made from this",
        ParamType::AnySubnet,
    ),
    DESCRIPTION,
    DISABLE_ENTRY,
    leaf(
        "persistent-keepalive",
        "Send something this often, to stay reachable behind NAT",
        ParamType::Number(1, 65_535, &[("<1-65535>", "Seconds")]),
    ),
    leaf("port", "UDP port of the peer", PORT_NUMBER),
    leaf(
        "preshared-key",
        "Additional key that both ends share",
        ParamType::WireguardKey,
    ),
    leaf(
        "public-key",
        "Public key of the peer",
        ParamType::WireguardKey,
    ),
];

const BRIDGE_PORT: &[Schema] = &[
    multi(
        "allowed-vlan",
        "VLAN carried with a tag",
        ParamType::VlanRange,
    ),
    leaf(
        "native-vlan",
        "VLAN carried without a tag",
        ParamType::Number(1, 4094, &[("<1-4094>", "VLAN number")]),
    ),
];

const VIF: &[Schema] = &[ADDRESS, DESCRIPTION, DHCPV6_OPTIONS, DISABLE, IPV6, MTU];
