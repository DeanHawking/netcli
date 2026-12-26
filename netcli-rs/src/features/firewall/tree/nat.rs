//! `nat`: masquerading and port forwarding.
use super::*;

pub const TREE: Schema = node(
    "nat",
    "Translation of addresses (NAT)",
    &[
        node(
            "destination",
            "Destination NAT (port forwarding)",
            &[tag("rule", "Rule", RULE_NUMBER, DESTINATION_NAT)],
        ),
        node(
            "source",
            "Source NAT",
            &[tag("rule", "Rule", RULE_NUMBER, SOURCE_NAT)],
        ),
    ],
);

const NAT_ENDPOINT: &[Schema] = &[
    leaf("address", "Address or network", ParamType::AddressMatch),
    leaf(
        "port",
        "Port or range; needs protocol tcp, udp or tcp_udp",
        ParamType::Port,
    ),
];

const DESTINATION_NAT: &[Schema] = &[
    DESCRIPTION,
    node("destination", "Destination to match", NAT_ENDPOINT),
    DISABLE_ENTRY,
    node(
        "inbound-interface",
        "Interface the packets come in on",
        &[leaf("name", "Interface", ParamType::InterfaceName)],
    ),
    leaf("protocol", "Protocol to match (default all)", PROTOCOL),
    node("source", "Source to match", NAT_ENDPOINT),
    node(
        "translation",
        "New destination",
        &[
            leaf("address", "IPv4 address", ParamType::Ipv4),
            leaf("port", "Port", ParamType::Port),
        ],
    ),
];

const SOURCE_NAT: &[Schema] = &[
    DESCRIPTION,
    node("destination", "Destination to match", NAT_ENDPOINT),
    DISABLE_ENTRY,
    flag("exclude", "Do not translate matching packets"),
    node(
        "outbound-interface",
        "Interface the packets leave on",
        &[leaf("name", "Interface", ParamType::InterfaceName)],
    ),
    leaf("protocol", "Protocol to match (default all)", PROTOCOL),
    node("source", "Source to match", NAT_ENDPOINT),
    node(
        "translation",
        "New source",
        &[leaf("address", "IPv4 address", ParamType::Translation)],
    ),
];
