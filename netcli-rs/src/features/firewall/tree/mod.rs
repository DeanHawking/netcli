//! `firewall` and `nat`.
mod filter;
mod nat;

use crate::config::common::{DESCRIPTION, DISABLE_ENTRY};
use crate::config::param::{Choices, ParamType};
use crate::config::schema::{flag, leaf, multi, node, tag, Schema};

pub const TREE: &[Schema] = &[filter::TREE, nat::TREE];

const RULE_NUMBER: ParamType = ParamType::Number(
    1,
    999_999,
    &[("<1-999999>", "Rule number; rules apply in this order")],
);

const PROTOCOL: ParamType = ParamType::OneOf(&[
    ("ah", "IPsec authentication header"),
    ("all", "All protocols"),
    ("esp", "IPsec encapsulation"),
    ("gre", "Tunnels (GRE)"),
    ("icmp", "Internet control messages"),
    ("igmp", "Multicast groups (IGMP)"),
    ("tcp", "TCP"),
    ("tcp_udp", "TCP and UDP"),
    ("udp", "UDP"),
]);
