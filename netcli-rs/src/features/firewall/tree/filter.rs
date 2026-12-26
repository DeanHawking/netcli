//! `firewall`: zones, rule sets, groups.
use super::*;

pub const TREE: Schema = node(
    "firewall",
    "Firewall",
    &[
        tag(
            "flowtable",
            "Connections that go past the firewall once they are accepted",
            ParamType::Label,
            &[
                DESCRIPTION,
                multi(
                    "interface",
                    "Interface of the connections",
                    ParamType::InterfaceName,
                ),
                leaf(
                    "offload",
                    "Method (default software)",
                    ParamType::OneOf(&[
                        ("hardware", "By the network chip; if it cannot, software"),
                        ("software", "By the kernel"),
                    ]),
                ),
            ],
        ),
        node(
            "global-options",
            "Options for all traffic",
            &[
                leaf(
                    "ip-src-route",
                    "Accept source-routed packets (default disable)",
                    SWITCH,
                ),
                leaf(
                    "receive-redirects",
                    "Accept ICMP redirects (default disable)",
                    SWITCH,
                ),
                node(
                    "state-policy",
                    "What to do with known connections",
                    &[
                        node(
                            "established",
                            "Packets of known connections",
                            &[leaf(
                                "action",
                                "Action",
                                ParamType::OneOf(&[("accept", "Accept")]),
                            )],
                        ),
                        node(
                            "invalid",
                            "Packets that fit no connection",
                            &[leaf(
                                "action",
                                "Action",
                                ParamType::OneOf(&[("drop", "Drop silently")]),
                            )],
                        ),
                        node(
                            "related",
                            "Connections opened by known ones",
                            &[leaf(
                                "action",
                                "Action",
                                ParamType::OneOf(&[("accept", "Accept")]),
                            )],
                        ),
                    ],
                ),
                leaf(
                    "syn-cookies",
                    "Protect against SYN floods (default enable)",
                    SWITCH,
                ),
            ],
        ),
        node(
            "group",
            "Groups for use in rules",
            &[
                tag(
                    "address-group",
                    "IPv4 addresses",
                    ParamType::Label,
                    &[
                        multi("address", "Member", ParamType::Ipv4),
                        DESCRIPTION,
                        INCLUDE,
                    ],
                ),
                tag(
                    "interface-group",
                    "Interfaces",
                    ParamType::Label,
                    &[
                        DESCRIPTION,
                        INCLUDE,
                        multi("interface", "Member", ParamType::InterfaceName),
                    ],
                ),
                tag(
                    "ipv6-address-group",
                    "IPv6 addresses",
                    ParamType::Label,
                    &[
                        multi("address", "Member", ParamType::Ipv6),
                        DESCRIPTION,
                        INCLUDE,
                    ],
                ),
                tag(
                    "ipv6-network-group",
                    "IPv6 networks",
                    ParamType::Label,
                    &[
                        DESCRIPTION,
                        INCLUDE,
                        multi("network", "Member", ParamType::Subnet6),
                    ],
                ),
                tag(
                    "mac-group",
                    "MAC addresses",
                    ParamType::Label,
                    &[
                        DESCRIPTION,
                        INCLUDE,
                        multi("mac-address", "Member", ParamType::Mac),
                    ],
                ),
                tag(
                    "network-group",
                    "IPv4 networks",
                    ParamType::Label,
                    &[
                        DESCRIPTION,
                        INCLUDE,
                        multi("network", "Member", ParamType::Subnet),
                    ],
                ),
                tag(
                    "port-group",
                    "Ports",
                    ParamType::Label,
                    &[
                        DESCRIPTION,
                        INCLUDE,
                        multi("port", "Member", ParamType::Port),
                    ],
                ),
            ],
        ),
        node(
            "ipv4",
            "IPv4 rules",
            &[
                node("forward", "Traffic through the router", &[FILTER]),
                node("input", "Traffic to the router", &[FILTER]),
                tag(
                    "name",
                    "Rule set, used by zones",
                    ParamType::Label,
                    RULE_SET,
                ),
                node("output", "Traffic from the router", &[FILTER]),
            ],
        ),
        node(
            "ipv6",
            "IPv6 rules",
            &[
                node("forward", "Traffic through the router", &[FILTER6]),
                node("input", "Traffic to the router", &[FILTER6]),
                tag(
                    "name",
                    "Rule set, used by zones",
                    ParamType::Label,
                    RULE_SET6,
                ),
                node("output", "Traffic from the router", &[FILTER6]),
            ],
        ),
        tag("zone", "Firewall zone", ParamType::Label, ZONE),
    ],
);

const ACTIONS: Choices = &[
    ("accept", "Accept matching packets"),
    ("drop", "Drop matching packets silently"),
    ("reject", "Refuse matching packets with an error"),
];

const SWITCH: ParamType = ParamType::OneOf(&[("disable", "Disable"), ("enable", "Enable")]);

const PROTOCOL6: ParamType = ParamType::OneOf(&[
    ("ah", "IPsec authentication header"),
    ("all", "All protocols"),
    ("esp", "IPsec encapsulation"),
    ("gre", "Tunnels (GRE)"),
    ("icmpv6", "Internet control messages"),
    ("ipv6-icmp", "Internet control messages"),
    ("tcp", "TCP"),
    ("tcp_udp", "TCP and UDP"),
    ("udp", "UDP"),
]);

const INCLUDE: Schema = multi("include", "Members of another group, too", ParamType::Label);

const INBOUND: Schema = node(
    "inbound-interface",
    "Interface the packets come in on",
    &[
        leaf("group", "Interfaces in a group", ParamType::Label),
        leaf("name", "Interface", ParamType::InterfaceName),
    ],
);

const OUTBOUND: Schema = node(
    "outbound-interface",
    "Interface the packets leave on",
    &[
        leaf("group", "Interfaces in a group", ParamType::Label),
        leaf("name", "Interface", ParamType::InterfaceName),
    ],
);

const JUMP_TARGET: Schema = leaf("jump-target", "Rule set to continue with", ParamType::Label);

const DEFAULT_LOG: Schema = flag(
    "default-log",
    "Log packets that the default action applies to",
);

const LOG: Schema = flag("log", "Log matching packets");

const LIMIT: Schema = node(
    "limit",
    "Match only this often",
    &[
        leaf(
            "burst",
            "Packets that may exceed the rate",
            ParamType::Number(1, 65_535, &[("<1-65535>", "Packets")]),
        ),
        leaf("rate", "Rate", ParamType::Rate),
    ],
);

const TIME: Schema = node(
    "time",
    "When the rule applies",
    &[
        leaf("startdate", "First day", ParamType::Date),
        leaf("starttime", "From this time", ParamType::Time),
        leaf("stopdate", "Last day", ParamType::Date),
        leaf("stoptime", "Until this time", ParamType::Time),
        leaf("weekdays", "Only on these days", ParamType::Weekdays),
    ],
);

const SET_ACTIONS: Choices = &[
    ("accept", "Accept matching packets"),
    ("continue", "Go on where the rule set was called"),
    ("drop", "Drop matching packets silently"),
    ("reject", "Refuse matching packets with an error"),
    ("return", "Go on where the rule set was called"),
];

const RULE_ACTIONS: Choices = &[
    ("accept", "Accept matching packets"),
    ("drop", "Drop matching packets silently"),
    ("jump", "Go on with the rule set 'jump-target'"),
    (
        "offload",
        "Take connections past the firewall, see 'offload-target'",
    ),
    ("reject", "Refuse matching packets with an error"),
];

const BASE_ACTION: Schema = leaf(
    "default-action",
    "Action if no rule matches (default accept)",
    ParamType::OneOf(ACTIONS),
);

const SET_ACTION: Schema = leaf(
    "default-action",
    "Action if no rule matches (default drop)",
    ParamType::OneOf(SET_ACTIONS),
);

const RULE: Schema = tag("rule", "Rule", RULE_NUMBER, FIREWALL_RULE);

const FILTER: Schema = node(
    "filter",
    "Rules, applied before the zones",
    &[BASE_ACTION, DEFAULT_LOG, DESCRIPTION, RULE],
);

const RULE_SET: &[Schema] = &[SET_ACTION, DEFAULT_LOG, DESCRIPTION, RULE];

const RULE6: Schema = tag("rule", "Rule", RULE_NUMBER, FIREWALL_RULE6);

const FILTER6: Schema = node(
    "filter",
    "Rules, applied before the zones",
    &[BASE_ACTION, DEFAULT_LOG, DESCRIPTION, RULE6],
);

const RULE_SET6: &[Schema] = &[SET_ACTION, DEFAULT_LOG, DESCRIPTION, RULE6];

const STATE: Schema = multi(
    "state",
    "Connection state to match",
    ParamType::OneOf(&[
        ("established", "Packets of known connections"),
        ("invalid", "Packets that fit no connection"),
        ("new", "First packets of a connection"),
        ("related", "Connections opened by known ones"),
    ]),
);

const OFFLOAD_TARGET: Schema = leaf(
    "offload-target",
    "Flowtable of 'action offload'",
    ParamType::Label,
);

const FIREWALL_RULE: &[Schema] = &[
    leaf(
        "action",
        "What to do with matching packets",
        ParamType::OneOf(RULE_ACTIONS),
    ),
    DESCRIPTION,
    node("destination", "Destination to match", DESTINATION),
    DISABLE_ENTRY,
    node(
        "icmp",
        "ICMP message to match",
        &[leaf(
            "type-name",
            "Message type",
            ParamType::OneOf(ICMP_TYPES),
        )],
    ),
    INBOUND,
    JUMP_TARGET,
    LIMIT,
    LOG,
    OFFLOAD_TARGET,
    OUTBOUND,
    leaf("protocol", "Protocol to match (default all)", PROTOCOL),
    node("source", "Source to match", SOURCE),
    STATE,
    TIME,
];

const FIREWALL_RULE6: &[Schema] = &[
    leaf(
        "action",
        "What to do with matching packets",
        ParamType::OneOf(RULE_ACTIONS),
    ),
    DESCRIPTION,
    node("destination", "Destination to match", DESTINATION6),
    DISABLE_ENTRY,
    node(
        "icmpv6",
        "ICMPv6 message to match",
        &[leaf(
            "type-name",
            "Message type",
            ParamType::OneOf(ICMPV6_TYPES),
        )],
    ),
    INBOUND,
    JUMP_TARGET,
    LIMIT,
    LOG,
    OFFLOAD_TARGET,
    OUTBOUND,
    leaf("protocol", "Protocol to match (default all)", PROTOCOL6),
    node("source", "Source to match", SOURCE6),
    STATE,
    TIME,
];

/// What packets are sent to, and where they come from.
const DESTINATION: &[Schema] = &[ADDRESS, DESTINATION_GROUPS, PORTS];
const DESTINATION6: &[Schema] = &[ADDRESS6, DESTINATION_GROUPS, PORTS];
const SOURCE: &[Schema] = &[ADDRESS, SOURCE_GROUPS, MAC, PORTS];
const SOURCE6: &[Schema] = &[ADDRESS6, SOURCE_GROUPS, MAC, PORTS];

const ADDRESS: Schema = leaf("address", "Address or network", ParamType::AddressMatch);
const ADDRESS6: Schema = leaf("address", "Address or network", ParamType::AddressMatch6);
const MAC: Schema = leaf("mac-address", "MAC address", ParamType::MacMatch);
const PORTS: Schema = leaf(
    "port",
    "Ports; needs protocol tcp, udp or tcp_udp",
    ParamType::PortList,
);

const DESTINATION_GROUPS: Schema = node(
    "group",
    "Groups to match",
    &[ADDRESS_GROUP, NETWORK_GROUP, PORT_GROUP],
);
const SOURCE_GROUPS: Schema = node(
    "group",
    "Groups to match",
    &[ADDRESS_GROUP, MAC_GROUP, NETWORK_GROUP, PORT_GROUP],
);
const ADDRESS_GROUP: Schema = leaf(
    "address-group",
    "Addresses in a group",
    ParamType::GroupMatch,
);
const MAC_GROUP: Schema = leaf(
    "mac-group",
    "MAC addresses in a group",
    ParamType::GroupMatch,
);
const NETWORK_GROUP: Schema = leaf(
    "network-group",
    "Networks in a group",
    ParamType::GroupMatch,
);
const PORT_GROUP: Schema = leaf("port-group", "Ports in a group", ParamType::GroupMatch);

/// The names that fw4 knows, too.
const ICMP_TYPES: Choices = &[
    ("destination-unreachable", "Type 3"),
    ("echo-reply", "Type 0, answer to a ping"),
    ("echo-request", "Type 8, ping"),
    ("parameter-problem", "Type 12"),
    ("redirect", "Type 5"),
    ("router-advertisement", "Type 9"),
    ("router-solicitation", "Type 10"),
    ("source-quench", "Type 4"),
    ("time-exceeded", "Type 11"),
    ("timestamp-reply", "Type 14"),
    ("timestamp-request", "Type 13"),
];

const ICMPV6_TYPES: Choices = &[
    ("destination-unreachable", "Type 1"),
    ("echo-reply", "Type 129, answer to a ping"),
    ("echo-request", "Type 128, ping"),
    ("mld-listener-query", "Type 130"),
    ("mld-listener-reduction", "Type 132"),
    ("mld-listener-report", "Type 131"),
    ("mld2-listener-report", "Type 143"),
    ("nd-neighbor-advert", "Type 136"),
    ("nd-neighbor-solicit", "Type 135"),
    ("nd-redirect", "Type 137"),
    ("nd-router-advert", "Type 134"),
    ("nd-router-solicit", "Type 133"),
    ("packet-too-big", "Type 2"),
    ("parameter-problem", "Type 4"),
    ("time-exceeded", "Type 3"),
];

const ZONE: &[Schema] = &[
    leaf(
        "default-action",
        "Traffic into this zone that no rule set handles (default drop)",
        ParamType::OneOf(&[
            ("drop", "Drop silently"),
            ("reject", "Refuse with an error"),
        ]),
    ),
    DEFAULT_LOG,
    DESCRIPTION,
    tag(
        "from",
        "Zone the traffic comes from",
        ParamType::Label,
        &[node(
            "firewall",
            "Filter for this traffic",
            &[
                leaf("ipv6-name", "IPv6 rule set", ParamType::Label),
                leaf("name", "IPv4 rule set", ParamType::Label),
            ],
        )],
    ),
    multi(
        "interface",
        "Interface of the zone",
        ParamType::InterfaceName,
    ),
    node(
        "intra-zone-filtering",
        "Traffic between interfaces of this zone",
        &[leaf(
            "action",
            "Action (default accept)",
            ParamType::OneOf(&[("accept", "Accept"), ("drop", "Drop silently")]),
        )],
    ),
    flag("local-zone", "This zone is the router itself"),
];
