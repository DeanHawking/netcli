//! `protocols`: static routes.
use super::tree::DISTANCE;
use crate::config::common::DESCRIPTION;
use crate::config::param::ParamType;
use crate::config::schema::{flag, leaf, node, tag, Schema};

pub const TREE: Schema = node(
    "protocols",
    "Routing",
    &[node(
        "static",
        "Static routes",
        &[
            tag("route", "IPv4 route", ParamType::Subnet, ROUTE),
            tag("route6", "IPv6 route", ParamType::Subnet6, ROUTE6),
        ],
    )],
);

const BLACKHOLE: Schema = flag("blackhole", "Silently drop packets to this network");

const ROUTE_DISTANCE: Schema = leaf(
    "distance",
    "Administrative distance, lower wins (default 1)",
    DISTANCE,
);

const ROUTE_INTERFACE: Schema = tag(
    "interface",
    "Route through an interface, without a gateway",
    ParamType::InterfaceName,
    &[ROUTE_DISTANCE],
);

const NEXT_HOP: &[Schema] = &[
    ROUTE_DISTANCE,
    leaf(
        "interface",
        "Interface of the gateway",
        ParamType::InterfaceName,
    ),
];

const ROUTE: &[Schema] = &[
    BLACKHOLE,
    DESCRIPTION,
    ROUTE_INTERFACE,
    tag("next-hop", "Gateway", ParamType::Ipv4, NEXT_HOP),
];

const ROUTE6: &[Schema] = &[
    BLACKHOLE,
    DESCRIPTION,
    ROUTE_INTERFACE,
    tag("next-hop", "Gateway", ParamType::Ipv6, NEXT_HOP),
];
