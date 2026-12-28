//! `rule` and `forwarding` sections as rules of the tree.
use super::*;

/// ICMPv6 that the kernel counts to known connections or takes for invalid. A
/// rule that accepts it does nothing.
const NEVER_NEW: [&str; 7] = [
    "bad-header",
    "destination-unreachable",
    "echo-reply",
    "packet-too-big",
    "parameter-problem",
    "time-exceeded",
    "unknown-header-type",
];

/// ICMPv6 that NetCLI accepts between a zone and the router by itself.
const IMPLIED: [&str; 7] = [
    "130/0",
    "131/0",
    "143/0",
    "neighbour-advertisement",
    "neighbour-solicitation",
    "router-advertisement",
    "router-solicitation",
];

/// A rule may stand for many of the tree, but not for hundreds.
const MOST: usize = 32;

/// Where packets come from or go to.
#[derive(Clone, PartialEq)]
pub(super) enum Side {
    Router,
    Zone(String),
    AnyZone,
}

impl Side {
    fn is(&self, end: End) -> bool {
        match (self, end) {
            (Side::Router, None) => true,
            (Side::Zone(name), Some(zone)) => name == zone.name,
            (Side::AnyZone, Some(_)) => true,
            _ => false,
        }
    }

    fn zone(name: &str, zones: &[Zone]) -> Result<Side, String> {
        match name {
            "*" => Ok(Side::AnyZone),
            _ if zones.iter().any(|z| z.name == name) => Ok(Side::Zone(name.into())),
            _ => Err(format!("there is no zone '{name}'")),
        }
    }
}

/// What a rule says, below its number.
#[derive(Clone, Default)]
pub(super) struct Lines(Vec<(&'static str, String)>);

impl Lines {
    pub(super) fn add(&mut self, path: &'static str, value: &str) {
        self.0.push((path, value.into()));
    }

    pub(super) fn write(&self, rule: &str, out: &mut Settings) {
        for (path, value) in &self.0 {
            match value.as_str() {
                "" => out.flag(&format!("{rule} {path}")),
                value => out.add(&format!("{rule} {path}"), value),
            }
        }
    }
}

/// A section of fw4 as rules for one or both address families.
pub(super) struct Rule {
    src: Side,
    dest: Side,
    /// Accepts all that is left.
    pub(super) is_everything: bool,
    lines: Vec<(&'static str, Lines)>,
}

impl Rule {
    pub(super) fn accept(src: Side, dest: Side, lines: Lines) -> Rule {
        Rule {
            src,
            dest,
            is_everything: false,
            lines: vec![("ipv4", lines)],
        }
    }

    pub(super) fn is_between(&self, from: End, to: End) -> bool {
        self.src.is(from) && self.dest.is(to)
    }

    pub(super) fn is_for_all(&self) -> bool {
        let own = |side: &Side| matches!(side, Side::Zone(_));
        match self.src {
            Side::Router => !own(&self.dest),
            _ => !own(&self.src),
        }
    }

    pub(super) fn settings(&self, family: &'static str) -> impl Iterator<Item = &Lines> {
        let own = self.lines.iter().filter(move |(f, _)| *f == family);
        own.map(|(_, lines)| lines)
    }
}

/// All rules in the order of fw4: forwardings behind the rules.
#[derive(Default)]
pub(super) struct Rules(pub(super) Vec<Rule>);

impl Rules {
    pub(super) fn forwarding(&mut self, s: &Section, zones: &[Zone]) -> Result<(), String> {
        let o = Options::of(s);
        if !o.is_on("enabled", true) {
            return Ok(());
        }
        let side = |name| Side::zone(o.one(name).unwrap_or_default(), zones);
        let (src, dest) = (side("src")?, side("dest")?);
        let families = families(&o)?;
        o.skip(&["name"]);
        o.all_read()?;
        self.0.push(Rule {
            src,
            dest,
            is_everything: true,
            lines: families.iter().map(|f| (*f, Lines::default())).collect(),
        });
        Ok(())
    }

    pub(super) fn read(
        &mut self,
        s: &Section,
        zones: &[Zone],
        into: &Import,
    ) -> Result<(), String> {
        let o = Options::of(s);
        let side = |name| match o.one(name) {
            Some(zone) => Side::zone(zone, zones).map(Some),
            None => Ok(None),
        };
        let (src, dest) = match (side("src")?, side("dest")?) {
            (Some(src), Some(dest)) => (src, dest),
            (Some(src), None) => (src, Side::Router),
            (None, Some(dest)) => (Side::Router, dest),
            (None, None) => (Side::Router, Side::AnyZone),
        };
        if src == dest && src != Side::AnyZone {
            return Err("a rule within one zone".into());
        }
        let action = o.one("target").map(str::to_lowercase);
        let action = match action.as_deref() {
            Some(known @ ("accept" | "reject" | "drop")) => known,
            _ => return Err("its 'target' is not accept, reject or drop".into()),
        };
        let mut common = Lines::default();
        common.add("action", action);
        let name = o.one("name").and_then(|n| description(n, into));
        if let Some(name) = name {
            common.add("description", name);
        }
        if !o.is_on("enabled", true) {
            common.add("disable", "");
        }
        limits(&o, &mut common)?;

        let to_router = src == Side::Router || dest == Side::Router;
        let mut lines = Vec::new();
        let given = families(&o)?;
        let addresses = [
            ("src_ip", "source address"),
            ("dest_ip", "destination address"),
        ];
        let addresses = addresses.map(|(option, path)| (path, o.all(option)));
        for family in given {
            let is_ours = |a: &&str| a.contains(':') == (*family == "ipv6");
            let mut ends = Vec::new();
            for (path, all) in &addresses {
                let own: Vec<&str> = all.iter().copied().filter(is_ours).collect();
                if own.is_empty() && !all.is_empty() {
                    // only for the other family
                    ends.clear();
                    break;
                }
                ends.push((*path, own));
            }
            if ends.is_empty() {
                continue;
            }
            ends.push(("source mac-address", o.all("src_mac")));
            let accepts = action == "accept";
            for mut one in packets(&o, family, accepts, to_router)? {
                one.0.splice(0..0, common.0.iter().cloned());
                let mut all = vec![one];
                for (path, values) in &ends {
                    all = each(all, path, values)?;
                }
                lines.extend(all.into_iter().map(|l| (*family, l)));
            }
        }
        o.all_read()?;
        if lines.len() > MOST {
            return Err("it would become too many rules".into());
        }
        // here, so that one that is not possible does not cost all others
        for (family, one) in &lines {
            let mut settings = Settings::default();
            one.write(&format!("firewall {family} name x rule 10"), &mut settings);
            into.fits(&settings)?;
        }
        let is_everything = false;
        self.0.push(Rule {
            src,
            dest,
            is_everything,
            lines,
        });
        Ok(())
    }
}

/// A name of OpenWrt, if it can be a description.
pub(super) fn description<'a>(name: &'a str, into: &Import) -> Option<&'a str> {
    let mut settings = Settings::default();
    settings.add("nat source rule 10 description", name);
    into.fits(&settings).is_ok().then_some(name)
}

/// A rule of the tree matches one address, one of OpenWrt a list.
fn each(rules: Vec<Lines>, path: &'static str, values: &[&str]) -> Result<Vec<Lines>, String> {
    if values.is_empty() {
        return Ok(rules);
    }
    if values.len() > 1 && values.iter().any(|v| v.starts_with('!')) {
        return Err(format!("several values with '!' for {path}"));
    }
    let with = |rule: &Lines, value: &str| {
        let mut rule = rule.clone();
        rule.add(path, value);
        rule
    };
    let all = rules.iter().flat_map(|r| values.iter().map(|v| with(r, v)));
    Ok(all.collect())
}

fn families(o: &Options) -> Result<&'static [&'static str], String> {
    match o.one("family").map(str::to_lowercase).as_deref() {
        None | Some("any" | "*") => Ok(&["ipv4", "ipv6"]),
        Some("ipv4" | "4" | "inet") => Ok(&["ipv4"]),
        Some("ipv6" | "6" | "inet6") => Ok(&["ipv6"]),
        Some(other) => Err(format!("family '{other}'")),
    }
}

/// The protocols of a section in the words of the tree. Without `proto` fw4
/// takes TCP and UDP.
pub(super) fn protocols(o: &Options) -> Result<Vec<&'static str>, String> {
    let given = o.all("proto");
    if given.is_empty() {
        return Ok(vec!["tcp_udp"]);
    }
    let mut found = Vec::new();
    for name in given {
        let name = name.to_lowercase();
        let word = match name.as_str() {
            "all" | "any" | "*" => "all",
            "tcpudp" => "tcp_udp",
            "tcp" | "6" => "tcp",
            "udp" | "17" => "udp",
            "icmp" | "1" => "icmp",
            "icmpv6" | "ipv6-icmp" | "58" => "icmpv6",
            "igmp" | "2" => "igmp",
            "esp" | "50" => "esp",
            "ah" | "51" => "ah",
            "gre" | "47" => "gre",
            _ => return Err(format!("protocol '{name}'")),
        };
        found.push(word);
    }
    if found.contains(&"tcp") && found.contains(&"udp") {
        found.retain(|p| !["tcp", "udp"].contains(p));
        found.push("tcp_udp");
    }
    Ok(found)
}

/// Protocol, ports and ICMP types: a rule for each that the tree has to tell
/// apart.
fn packets(
    o: &Options,
    family: &str,
    accepts: bool,
    to_router: bool,
) -> Result<Vec<Lines>, String> {
    let v6 = family == "ipv6";
    let types = o.all("icmp_type");
    let ports = [
        ("src_port", "source port"),
        ("dest_port", "destination port"),
    ];
    let mut given = Vec::new();
    for (option, path) in ports {
        if let Some(list) = port_list(&o.all(option))? {
            given.push((path, list));
        }
    }
    let mut found = Vec::new();
    for protocol in protocols(o)? {
        let mut lines = Lines::default();
        match protocol {
            "icmp" | "icmpv6" => {
                if protocol == "icmpv6" && !v6 {
                    continue;
                }
                lines.add("protocol", if v6 { "icmpv6" } else { "icmp" });
                if types.is_empty() {
                    found.push(lines);
                    continue;
                }
                for name in &types {
                    let is_there = NEVER_NEW.contains(name)
                        || to_router && (IMPLIED.contains(name) || is_number_of_implied(name));
                    if v6 && accepts && is_there {
                        continue;
                    }
                    let path = if v6 {
                        "icmpv6 type-name"
                    } else {
                        "icmp type-name"
                    };
                    let mut one = lines.clone();
                    one.add(path, if v6 { icmpv6(name) } else { name });
                    found.push(one);
                }
                continue;
            }
            "igmp" if v6 => continue,
            "tcp" | "udp" | "tcp_udp" => {
                lines.add("protocol", protocol);
                for (path, list) in &given {
                    lines.add(path, list);
                }
            }
            "all" => {}
            _ => lines.add("protocol", protocol),
        }
        found.push(lines);
    }
    Ok(found)
}

/// `130` is the same as `130/0`.
fn is_number_of_implied(name: &str) -> bool {
    IMPLIED.iter().any(|i| i.strip_suffix("/0") == Some(name))
}

/// The name that the tree has for an ICMPv6 type of fw4.
fn icmpv6(name: &str) -> &str {
    match name.strip_suffix("/0").unwrap_or(name) {
        "130" => "mld-listener-query",
        "131" => "mld-listener-report",
        "132" => "mld-listener-reduction",
        "143" => "mld2-listener-report",
        "router-solicitation" => "nd-router-solicit",
        "router-advertisement" => "nd-router-advert",
        "neighbour-solicitation" => "nd-neighbor-solicit",
        "neighbour-advertisement" => "nd-neighbor-advert",
        same => same,
    }
}

/// `80,8000-8010`
pub(super) fn port_list(ports: &[&str]) -> Result<Option<String>, String> {
    if ports.iter().any(|p| p.starts_with('!')) {
        return Err("ports with '!'".into());
    }
    let ports: Vec<String> = ports.iter().map(|p| p.replace(':', "-")).collect();
    Ok((!ports.is_empty()).then(|| ports.join(",")))
}

/// How often and when a rule applies, and whether it logs.
fn limits(o: &Options, lines: &mut Lines) -> Result<(), String> {
    if let Some(limit) = o.one("limit") {
        let (number, unit) = limit.split_once('/').unwrap_or((limit, "second"));
        let units = ["second", "minute", "hour", "day"];
        let unit = units
            .iter()
            .find(|u| u.starts_with(unit) && !unit.is_empty());
        let unit = unit.ok_or(format!("limit '{limit}'"))?;
        lines.add("limit rate", &format!("{number}/{unit}"));
        if let Some(burst) = o.one("limit_burst") {
            lines.add("limit burst", burst);
        }
    }
    for (option, path) in [
        ("start_date", "time startdate"),
        ("stop_date", "time stopdate"),
        ("start_time", "time starttime"),
        ("stop_time", "time stoptime"),
    ] {
        if let Some(value) = o.one(option) {
            lines.add(path, value);
        }
    }
    let days = o.all("weekdays");
    if !days.is_empty() {
        let names = [
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
            "Sunday",
        ];
        let full = |day: &&str| {
            let day = day.to_lowercase();
            let is_it = |n: &&&str| day.len() >= 3 && n.to_lowercase().starts_with(&day);
            names.iter().find(is_it).copied()
        };
        let days: Option<Vec<&str>> = days.iter().map(full).collect();
        let days = days.ok_or("weekdays")?;
        lines.add("time weekdays", &days.join(","));
    }
    let log = o.one("log").is_some_and(|text| !text.is_empty());
    if log && o.is_on("log", true) {
        lines.add("log", "");
    }
    Ok(())
}
