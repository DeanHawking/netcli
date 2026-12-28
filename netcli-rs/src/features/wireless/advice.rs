//! WiFi settings that are valid but do not work together.
use super::uci::{is_station, wireless};
use crate::apply::Outcome;
use crate::config::tree::{at, instances, value, Node};
use crate::features::interfaces::members;

pub fn advice(outcome: &Outcome) -> Vec<String> {
    let tree = outcome.new;
    let mut found = Vec::new();
    let members = members(tree);
    for i in wireless(tree).iter().filter(|i| !i.disabled) {
        let (name, path) = (&i.name, &i.path);
        let radio = value(i.config, "radio").unwrap_or_default();
        if at(tree, &format!("system wireless radio {radio} disable")).is_some() {
            found.push(format!("{name} is off, because {radio} is disabled"));
        }
        let is_station = is_station(i.config);
        if i.config.get("security").is_none() && !is_station {
            found.push(format!(
                "{name} is open to everybody: set '{path} security passphrase'"
            ));
        }
        let has_address = ["address", "ipv6", "dhcpv6-options"]
            .iter()
            .any(|o| i.config.get(o).is_some());
        if !has_address && !members.iter().any(|m| m.port == *name) {
            found.push(match is_station {
                true => format!("{name} gets no address: set '{path} address dhcp'"),
                false => format!(
                    "the clients of {name} reach nothing: set 'interfaces bridge <bridge> \
                     member interface {name}', or an 'address' for a network of its own"
                ),
            });
        }
    }
    found.extend(bands(outcome.old, tree));
    found
}

/// Nobody knows any more which band OpenWrt had chosen.
fn bands(old: &Node, new: &Node) -> Vec<String> {
    let path = |radio: &str| format!("system wireless radio {radio} band");
    let was_set = instances(old, "system wireless radio").into_iter();
    let was_set = was_set.filter(|(_, c)| c.get("band").is_some());
    was_set
        .filter(|(radio, _)| at(new, &path(radio)).is_none())
        .map(|(radio, c)| {
            let band = value(c, "band").unwrap_or_default();
            format!("{radio} stays in the band {band} until you set another one")
        })
        .collect()
}
