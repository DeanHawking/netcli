//! What a rule matches.
use super::*;

/// What a rule matches, as options of a fw4 rule.
#[derive(Clone, Default)]
pub(super) struct Match {
    pub(super) options: BTreeMap<&'static str, Vec<String>>,
    /// One fw4 rule only takes one device.
    pub(super) devices: Option<(Side, Vec<String>)>,
}

/// The interface a device match looks at.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    In,
    Out,
}

impl Match {
    fn set(&mut self, option: &'static str, values: Vec<String>) {
        if !values.is_empty() {
            self.options.insert(option, values);
        }
    }

    /// What both match, or `None` if that is nothing.
    pub(super) fn and(&self, other: &Match) -> Result<Option<Match>, String> {
        let mut both = self.clone();
        for (option, theirs) in &other.options {
            let Some(ours) = both.options.get_mut(option) else {
                both.options.insert(option, theirs.clone());
                continue;
            };
            let negated = |values: &[String]| values.iter().all(|v| v.starts_with('!'));
            if ours == theirs {
            } else if *option == "proto" {
                ours.retain(|p| theirs.contains(p));
                if ours.is_empty() {
                    return Ok(None);
                }
            } else if LISTS.contains(option) && (negated(ours) || negated(theirs)) {
                ours.extend(theirs.iter().cloned());
            } else {
                return Err(format!(
                    "this rule and the one that jumps here both set '{option}'; only one may"
                ));
            }
        }
        both.devices = match (both.devices, &other.devices) {
            (Some((a, mut ours)), Some((b, theirs))) if a == *b => {
                ours.retain(|d| theirs.contains(d));
                if ours.is_empty() {
                    return Ok(None);
                }
                Some((a, ours))
            }
            (Some(_), Some(_)) => return Err(ONE_DEVICE.into()),
            (ours, theirs) => ours.or_else(|| theirs.clone()),
        };
        Ok(Some(both))
    }
}

/// Options where fw4 takes the values with `!` as a condition of their own.
const LISTS: [&str; 5] = ["src_ip", "dest_ip", "src_port", "dest_port", "src_mac"];

const ONE_DEVICE: &str = "a rule takes 'inbound-interface' or 'outbound-interface', not both";

fn words(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| v.to_string()).collect()
}

/// Translates what the rules of a tree match.
pub(super) struct Matcher<'a> {
    pub(super) tree: &'a Node,
}

impl Matcher<'_> {
    /// `None` if the rule never matches, because a group is empty.
    pub(super) fn matches(&self, family: &str, rule: &Node) -> Result<Option<Match>, String> {
        check_ports(
            rule,
            &[
                "source port",
                "source group port-group",
                "destination port",
                "destination group port-group",
            ],
        )?;
        let protocol = value(rule, "protocol").unwrap_or("all");
        if rule.get("icmp").is_some() && protocol != "icmp" {
            return Err("'icmp' needs 'protocol icmp'".into());
        }
        if rule.get("icmpv6").is_some() && !["icmpv6", "ipv6-icmp"].contains(&protocol) {
            return Err("'icmpv6' needs 'protocol icmpv6'".into());
        }
        let mut found = Match::default();
        if protocols(protocol) != ["all"] {
            found.set("proto", words(protocols(protocol)));
        }
        let mut icmp = values(rule, "icmp type-name");
        icmp.extend(value(rule, "icmpv6 type-name").map(icmpv6_type));
        found.set("icmp_type", words(&icmp));

        if !self.ends(family, rule, &mut found)? || !self.devices(rule, &mut found)? {
            return Ok(None);
        }

        for (path, option) in [("limit rate", "limit"), ("limit burst", "limit_burst")] {
            found.set(option, words(&values(rule, path)));
        }
        if found.options.contains_key("limit_burst") && !found.options.contains_key("limit") {
            return Err("'limit burst' needs 'limit rate'".into());
        }
        period(rule, &mut found);
        Ok(Some(found))
    }

    /// Addresses, ports and their groups. Returns whether the rule can match.
    fn ends(&self, family: &str, rule: &Node, found: &mut Match) -> Result<bool, String> {
        let v6 = family == "ipv6";
        let addresses = if v6 {
            "ipv6-address-group"
        } else {
            "address-group"
        };
        let networks = if v6 {
            "ipv6-network-group"
        } else {
            "network-group"
        };
        for (side, ip, port) in [
            ("source", "src_ip", "src_port"),
            ("destination", "dest_ip", "dest_port"),
        ] {
            let Some(side) = rule.get(side) else {
                continue;
            };
            for (option, plain, groups) in [
                (
                    ip,
                    "address",
                    &[
                        ("address-group", addresses, "address"),
                        ("network-group", networks, "network"),
                    ][..],
                ),
                (port, "port", &[("port-group", "port-group", "port")]),
                (
                    "src_mac",
                    "mac-address",
                    &[("mac-group", "mac-group", "mac-address")],
                ),
            ] {
                let mut set = Vec::new();
                if let Some(v) = value(side, plain) {
                    set.push(plain);
                    found.set(option, words(&v.split(',').collect::<Vec<_>>()));
                }
                for (leaf, kind, member) in groups {
                    let Some(name) = value(side, &format!("group {leaf}")) else {
                        continue;
                    };
                    set.push(leaf);
                    let (not, name) = match name.strip_prefix('!') {
                        Some(name) => ("!", name),
                        None => ("", name),
                    };
                    let members = self.group(kind, member, name)?;
                    if members.is_empty() && not.is_empty() {
                        return Ok(false);
                    }
                    let members = members.iter().map(|m| format!("{not}{m}")).collect();
                    found.set(option, members);
                }
                if let [a, b, ..] = set[..] {
                    return Err(format!("'{a}' and '{b}' cannot be used together"));
                }
            }
        }
        Ok(true)
    }

    /// The interfaces. Returns whether the rule can match.
    fn devices(&self, rule: &Node, found: &mut Match) -> Result<bool, String> {
        for (leaf, side) in [
            ("inbound-interface", Side::In),
            ("outbound-interface", Side::Out),
        ] {
            let Some(config) = rule.get(leaf) else {
                continue;
            };
            let names = match (value(config, "name"), value(config, "group")) {
                (Some(_), Some(_)) => {
                    return Err(format!("'{leaf}' takes either a name or a group"));
                }
                (Some(name), None) => vec![name.to_string()],
                (None, Some(group)) => self.group("interface-group", "interface", group)?,
                (None, None) => continue,
            };
            if found.devices.is_some() {
                return Err(ONE_DEVICE.into());
            }
            if names.is_empty() {
                return Ok(false);
            }
            let devices = names.iter().map(|n| device(self.tree, n)).collect();
            found.devices = Some((side, devices));
        }
        Ok(true)
    }

    /// The members of a group and of those it includes.
    fn group(&self, kind: &str, member: &str, name: &str) -> Result<Vec<String>, String> {
        let mut names = vec![name];
        let mut found: Vec<String> = Vec::new();
        let mut next = 0;
        while let Some(name) = names.get(next).copied() {
            next += 1;
            let Some(config) = at(self.tree, &format!("firewall group {kind} {name}")) else {
                return Err(format!("there is no 'firewall group {kind} {name}'"));
            };
            for m in values(config, member) {
                if !found.iter().any(|f| f == m) {
                    found.push(m.into());
                }
            }
            for other in values(config, "include") {
                if !names.contains(&other) {
                    names.push(other);
                }
            }
        }
        Ok(found)
    }
}

/// `time`: from when to when a rule applies.
fn period(rule: &Node, found: &mut Match) {
    for (date, time, date_option, time_option) in [
        (
            "time startdate",
            "time starttime",
            "start_date",
            "start_time",
        ),
        ("time stopdate", "time stoptime", "stop_date", "stop_time"),
    ] {
        // with a date the time belongs to that day, without one to every day
        match (value(rule, date), value(rule, time)) {
            (Some(date), Some(time)) => {
                found.set(date_option, vec![format!("{date}T{time}")]);
            }
            (Some(date), None) => found.set(date_option, words(&[date])),
            (None, Some(time)) => found.set(time_option, words(&[time])),
            (None, None) => {}
        }
    }
    if let Some(days) = value(rule, "time weekdays") {
        found.set("weekdays", vec![days.replace(',', " ")]);
    }
}

/// fw4's name, or number, of an ICMPv6 type.
fn icmpv6_type(name: &str) -> &str {
    match name {
        "mld-listener-query" => "130",
        "mld-listener-report" => "131",
        "mld-listener-reduction" => "132",
        "nd-router-solicit" => "133",
        "nd-router-advert" => "134",
        "nd-neighbor-solicit" => "135",
        "nd-neighbor-advert" => "136",
        "nd-redirect" => "137",
        "mld2-listener-report" => "143",
        "parameter-problem" => "4",
        same => same,
    }
}
