//! `service` for the hosts of a network, and the names that the router knows.
use crate::config::common::{service, system, DESCRIPTION};
use crate::config::param::ParamType;
use crate::config::schema::{flag, leaf, multi, node, tag, Schema};

pub const TREE: &[Schema] = &[
    service(&[
        node(
            "dhcp-server",
            "DHCP server",
            &[tag(
                "shared-network-name",
                "DHCP network",
                ParamType::Label,
                &[
                    DESCRIPTION,
                    tag("subnet", "Subnet served", ParamType::Subnet, DHCP_SUBNET),
                ],
            )],
        ),
        node(
            "dhcpv6-server",
            "DHCPv6 server",
            &[tag(
                "shared-network-name",
                "DHCPv6 network",
                ParamType::Label,
                DHCPV6_NETWORK,
            )],
        ),
        node(
            "dns",
            "Domain name service",
            &[node(
                "forwarding",
                "DNS forwarding",
                &[
                    leaf(
                        "cache-size",
                        "Number of cached answers (default 1000)",
                        ParamType::Number(0, 10_000, &[("<0-10000>", "Entries")]),
                    ),
                    multi(
                        "name-server",
                        "Forward queries only to this server",
                        ParamType::Ip,
                    ),
                ],
            )],
        ),
        node(
            "router-advert",
            "Tells hosts their IPv6 network and router",
            &[tag(
                "interface",
                "Interface to advertise on",
                ParamType::InterfaceName,
                ROUTER_ADVERT,
            )],
        ),
    ]),
    system(&[
        multi(
            "name-server",
            "DNS server used by the system",
            ParamType::Ip,
        ),
        node(
            "static-host-mapping",
            "Local host names",
            &[tag(
                "host-name",
                "Host name",
                ParamType::DomainName,
                &[
                    multi("alias", "Further name", ParamType::DomainName),
                    multi("inet", "IP address", ParamType::Ip),
                ],
            )],
        ),
    ]),
];

const DNS6: Schema = multi("name-server", "DNS server for the clients", ParamType::Ipv6);

const ROUTER_ADVERT: &[Schema] = &[
    leaf(
        "default-lifetime",
        "Seconds that clients may use this router (default 2700)",
        ParamType::Number(0, 9000, &[("<0-9000>", "Seconds, 0: not a default router")]),
    ),
    leaf(
        "default-preference",
        "Preference among several routers",
        ParamType::OneOf(&[
            ("high", "Preferred"),
            ("low", "Only if there is no other"),
            ("medium", "Normal (default)"),
        ]),
    ),
    multi(
        "dnssl",
        "Domain in which clients look up short names",
        ParamType::DomainName,
    ),
    node(
        "interval",
        "Time between advertisements",
        &[
            leaf(
                "max",
                "Longest time (default 600)",
                ParamType::Number(4, 1800, &[("<4-1800>", "Seconds")]),
            ),
            leaf(
                "min",
                "Shortest time (default 200)",
                ParamType::Number(3, 1350, &[("<3-1350>", "Seconds")]),
            ),
        ],
    ),
    leaf(
        "link-mtu",
        "MTU for the clients",
        ParamType::Number(1280, 9000, &[("<1280-9000>", "MTU in bytes")]),
    ),
    flag("managed-flag", "Clients get addresses by DHCPv6"),
    DNS6,
    flag(
        "other-config-flag",
        "Clients get other parameters by DHCPv6",
    ),
    tag(
        "prefix",
        "Network to advertise, ::/64 for all networks of the interface",
        ParamType::Subnet6,
        &[flag(
            "no-autonomous-flag",
            "Clients must not make up addresses of their own",
        )],
    ),
];

const DHCPV6_NETWORK: &[Schema] = &[
    DESCRIPTION,
    leaf(
        "interface",
        "Interface of the clients",
        ParamType::InterfaceName,
    ),
    tag(
        "subnet",
        "Subnet served",
        ParamType::Subnet6,
        &[
            node(
                "option",
                "DHCPv6 options",
                &[
                    multi(
                        "domain-search",
                        "Domain in which clients look up short names",
                        ParamType::DomainName,
                    ),
                    DNS6,
                ],
            ),
            tag(
                "static-mapping",
                "Fixed address for a host",
                ParamType::Hostname,
                &[
                    leaf(
                        "duid",
                        "DHCP unique identifier of the host",
                        ParamType::Duid,
                    ),
                    leaf("ipv6-address", "IPv6 address", ParamType::Ipv6),
                ],
            ),
        ],
    ),
];

const DHCP_SUBNET: &[Schema] = &[
    DESCRIPTION,
    leaf(
        "lease",
        "Lease time in seconds (default 86400)",
        ParamType::Number(120, 31_536_000, &[("<120-31536000>", "Seconds")]),
    ),
    node(
        "option",
        "DHCP options",
        &[
            leaf("default-router", "Gateway for the clients", ParamType::Ipv4),
            leaf(
                "domain-name",
                "Domain of the clients",
                ParamType::DomainName,
            ),
            multi("name-server", "DNS server for the clients", ParamType::Ipv4),
        ],
    ),
    tag(
        "range",
        "Addresses to give out",
        ParamType::Word,
        &[
            leaf("start", "First address", ParamType::Ipv4),
            leaf("stop", "Last address", ParamType::Ipv4),
        ],
    ),
    tag(
        "static-mapping",
        "Fixed address for a host",
        ParamType::Hostname,
        &[
            DESCRIPTION,
            leaf("ip-address", "IPv4 address", ParamType::Ipv4),
            leaf(
                "mac",
                "The host is known by this MAC address",
                ParamType::Mac,
            ),
        ],
    ),
    leaf(
        "subnet-id",
        "Accepted, but not used",
        ParamType::Number(1, 4_294_967_294, &[("<1-4294967294>", "Number")]),
    ),
];
