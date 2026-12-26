//! Rule sets, base chains and jumps as rules of fw4, in the order it applies
//! them.
use super::matches::{Match, Matcher, Side};
use super::*;

/// What IPv6 needs even where the default is to drop: neighbour discovery,
/// router advertisements, path MTU, multicast listeners, DHCPv6 replies.
const ICMPV6: [&str; 12] = [
    "destination-unreachable",
    "packet-too-big",
    "time-exceeded",
    "bad-header",
    "unknown-header-type",
    "router-solicitation",
    "neighbour-solicitation",
    "router-advertisement",
    "neighbour-advertisement",
    "130/0",
    "131/0",
    "143/0",
];

/// Where packets come from and go to, for the rules in one of fw4's chains.
struct Flow<'a> {
    /// For `show firewall`.
    from: &'a str,
    to: &'a str,
    src: Option<&'a str>,
    dest: Option<&'a str>,
}

impl<'a> Flow<'a> {
    pub(super) fn between(from: &'a Zone, to: &'a Zone) -> Flow<'a> {
        Flow {
            from: from.name,
            to: to.name,
            src: from.ports.as_ref().map(|_| from.name),
            dest: to.ports.as_ref().map(|_| to.name),
        }
    }

    fn hook(name: &str) -> Flow<'static> {
        let (from, to, src, dest) = match name {
            "input" => ("any", "router", Some("*"), None),
            "output" => ("router", "any", None, Some("*")),
            _ => ("any", "any", Some("*"), Some("*")),
        };
        Flow {
            from,
            to,
            src,
            dest,
        }
    }
}

/// Jumps are written out, so a few of them can make a lot of rules.
const MAX_RULES: usize = 4000;

/// Collects the rules in the order fw4 applies them.
pub(super) struct Rules<'a> {
    pub(super) tree: &'a Node,
    pub(super) sections: Vec<Section>,
}

impl Rules<'_> {
    /// `name` is how `show firewall` recognizes the rule, see `render.rs`.
    fn add(&mut self, flow: &Flow, name: &str, options: &[(&str, &[&str])]) {
        let name = format!("{} {} {name}", flow.from, flow.to);
        let all: [(&str, &[&str]); 3] = [
            ("name", &[&name]),
            ("src", flow.src.as_slice()),
            ("dest", flow.dest.as_slice()),
        ];
        let id = format!("netcli_rule{}", self.sections.len() + 1);
        let options = [&all, options].concat();
        self.sections.push(owned(id, "rule", &options));
    }

    /// Adds a rule for each device that `matches` names.
    fn verdict(
        &mut self,
        flow: &Flow,
        family: &str,
        name: &str,
        matches: &Match,
        action: &str,
        log: Option<String>,
    ) -> Result<(), String> {
        let has = |options: [&str; 2]| options.iter().any(|o| matches.options.contains_key(*o));
        if has(["start_date", "stop_date"]) && has(["start_time", "stop_time"]) {
            // `nft list` 1.1.6 crashes on such a rule
            return Err(
                "a time needs a date on the same end, or no dates at all: OpenWrt cannot \
                 combine a period with hours of the day"
                    .into(),
            );
        }
        let lists: Vec<(&str, Vec<&str>)> = matches
            .options
            .iter()
            .map(|(option, values)| (*option, values.iter().map(String::as_str).collect()))
            .collect();
        let log: Vec<&str> = log.as_deref().into_iter().collect();
        let family = [family];
        let mut options: Vec<(&str, &[&str])> =
            vec![("family", &family), ("log", &log), ("proto", &["all"])];
        options.extend(lists.iter().map(|(option, values)| (*option, &values[..])));
        let target = [target(action)];
        options.push(("target", &target));
        match &matches.devices {
            None => self.add(flow, name, &options),
            Some((side, devices)) => {
                let direction: &[&str] = match side {
                    Side::In => &["in"],
                    Side::Out => &["out"],
                };
                for device in devices {
                    let device = [device.as_str()];
                    let more: [(&str, &[&str]); 2] =
                        [("device", &device), ("direction", direction)];
                    self.add(flow, name, &[&options, &more[..]].concat());
                }
            }
        }
        if self.sections.len() > MAX_RULES {
            return Err("the jumps between rule sets make too many rules".into());
        }
        Ok(())
    }

    /// The rules for traffic from one zone to another.
    pub(super) fn between(&mut self, from: &Zone, to: &Zone) -> Result<(), String> {
        self.pair(from, to, "ipv4", "name")?;
        self.pair(from, to, "ipv6", "ipv6-name")
    }

    /// The same for one address family.
    fn pair(&mut self, from: &Zone, to: &Zone, family: &str, leaf: &str) -> Result<(), String> {
        let flow = Flow::between(from, to);
        let from_config = at(to.config, &format!("from {}", from.name));
        let set = from_config.and_then(|c| value(c, &format!("firewall {leaf}")));
        let mut default = to.default_action();
        let mut log = to.config.get("default-log").is_some();
        let mut label = format!("zone_{}", to.name);
        if let Some(set) = set {
            let Some(config) = at(self.tree, &format!("firewall {family} name {set}")) else {
                return Err(format!(
                    "[firewall zone {} from {}] there is no 'firewall {family} name {set}'",
                    to.name, from.name
                ));
            };
            self.set(&flow, family, set, config, &Match::default(), &[set])?;
            default = match value(config, "default-action").unwrap_or("drop") {
                // nothing after the rule set would refuse it
                "continue" | "return" => "accept",
                action => action,
            };
            log = config.get("default-log").is_some();
            label = set.into();
        }
        let set = set.unwrap_or("-");
        self.last(&flow, family, set, &label, default, log)
    }

    /// The default action of a chain.
    fn last(
        &mut self,
        flow: &Flow,
        family: &str,
        set: &str,
        label: &str,
        action: &str,
        log: bool,
    ) -> Result<(), String> {
        let local = flow.src.is_none() || flow.dest.is_none();
        if family == "ipv6" && action != "accept" && local {
            let common: [(&str, &[&str]); 2] = [("family", &["ipv6"]), ("target", &["ACCEPT"])];
            let icmp = [("proto", &["icmp"][..]), ("icmp_type", &ICMPV6)];
            self.add(flow, "- ipv6-icmp", &[common, icmp].concat());
            let port: &[&str] = match flow.dest {
                None => &["546"],
                Some(_) => &["547"],
            };
            let dhcp = [("proto", &["udp"][..]), ("dest_port", port)];
            self.add(flow, "- ipv6-dhcp", &[common, dhcp].concat());
        }
        let log = log.then(|| default_prefix(family, label, action));
        let name = format!("{set} default");
        self.verdict(flow, family, &name, &Match::default(), action, log)
    }

    /// `firewall ipv4 forward filter` and the like. These apply before the
    /// zones; `zoned` tells that zones follow.
    pub(super) fn base(&mut self, family: &str, hook: &str, zoned: bool) -> Result<(), String> {
        let path = format!("firewall {family} {hook} filter");
        let Some(config) = at(self.tree, &path) else {
            return Ok(());
        };
        let start = self.sections.len();
        let flow = Flow::hook(hook);
        let short = match hook {
            "input" => "INP",
            "output" => "OUT",
            _ => "FWD",
        };
        for (number, rule) in instances(config, "rule") {
            let here = Place {
                family,
                set: hook,
                number,
                label: format!("{short}-filter"),
            };
            self.rule(&flow, &here, rule, &Match::default(), &[])
                .map_err(|e| format!("[{path} rule {number}] {e}"))?;
        }
        let action = value(config, "default-action").unwrap_or("accept");
        let log = config.get("default-log").is_some();
        if action != "accept" || log {
            let label = format!("{short}-filter");
            self.last(&flow, family, hook, &label, action, log)?;
        }
        if !zoned {
            return Ok(());
        }
        // The zones have to see what is accepted here, too. In fw4 it would be
        // accepted for good, so such rules must not get that far.
        let implied = |s: &Section| s.values("name")[0].contains(" - ipv6-");
        let accepts = |s: &Section| s.is("target", "ACCEPT") && !implied(s);
        let mut refused = false;
        for s in self.sections[start..].iter_mut().rev() {
            if !accepts(s) {
                refused = true;
            } else if refused {
                return Err(format!(
                    "[{path}] OpenWrt cannot accept packets here and still filter them by zones; \
                     only drop or reject here, or do without zones"
                ));
            } else {
                s.options.remove("target"); // only counts and logs
            }
        }
        Ok(())
    }

    /// The rules of a rule set, for packets that `outer` matches. `path` are
    /// the rule sets that led here.
    fn set<'s>(
        &mut self,
        flow: &Flow,
        family: &str,
        name: &'s str,
        config: &'s Node,
        outer: &Match,
        path: &[&'s str],
    ) -> Result<(), String> {
        for (number, rule) in instances(config, "rule") {
            let here = Place {
                family,
                set: name,
                number,
                label: format!("NAM-{name}"),
            };
            self.rule(flow, &here, rule, outer, path)
                .map_err(|e| match e.starts_with('[') {
                    true => e,
                    false => format!("[firewall {family} name {name} rule {number}] {e}"),
                })?;
        }
        Ok(())
    }

    /// One rule of the tree; a jump adds the rules of its target.
    fn rule(
        &mut self,
        flow: &Flow,
        here: &Place,
        rule: &Node,
        outer: &Match,
        path: &[&str],
    ) -> Result<(), String> {
        let Some(action) = value(rule, "action") else {
            return Err("'action' must be set".into());
        };
        let jump = value(rule, "jump-target");
        if (action == "jump") != jump.is_some() {
            return Err("'action jump' and 'jump-target' must be set together".into());
        }
        if action == "offload" {
            return match here.label.as_str() {
                "FWD-filter" => Ok(()), // see `offload`
                _ => Err("'action offload' only works in 'forward filter'".into()),
            };
        }
        if rule.get("offload-target").is_some() {
            return Err("'offload-target' needs 'action offload'".into());
        }
        let matches = Matcher { tree: self.tree }.matches(here.family, rule)?;
        if rule.get("disable").is_some() || !state(rule, action)? {
            return Ok(());
        }
        let Some(matches) = matches else {
            return Ok(());
        };
        match matches.devices {
            Some((Side::In, _)) if flow.src.is_none() => {
                return Err("packets from the router have no 'inbound-interface'".into());
            }
            Some((Side::Out, _)) if flow.dest.is_none() => {
                return Err("packets to the router have no 'outbound-interface'".into());
            }
            _ => {}
        }
        let Some(matches) = outer.and(&matches)? else {
            return Ok(());
        };
        let logged = rule.get("log").is_some();
        let log = logged.then(|| prefix(here.family, &here.label, here.number, action));
        let Some(target) = jump else {
            let name = format!("{} {}", here.set, here.number);
            return self.verdict(flow, here.family, &name, &matches, action, log);
        };
        if logged {
            return Err("'log' does not work with 'action jump'; use it in the rule set".into());
        }
        if matches.options.contains_key("limit") {
            return Err("'limit' does not work with 'action jump'".into());
        }
        if path.contains(&target) {
            return Err(format!("'{target}' would jump to itself"));
        }
        let family = here.family;
        let Some(config) = at(self.tree, &format!("firewall {family} name {target}")) else {
            return Err(format!("there is no 'firewall {family} name {target}'"));
        };
        let mut path = path.to_vec();
        path.push(target);
        self.set(flow, family, target, config, &matches, &path)?;
        match value(config, "default-action").unwrap_or("drop") {
            "continue" | "return" => Ok(()),
            action => {
                let log = config.get("default-log").is_some();
                let log = log.then(|| default_prefix(family, target, action));
                let name = format!("{target} default");
                self.verdict(flow, family, &name, &matches, action, log)
            }
        }
    }
}

/// Where a rule stands in the tree.
struct Place<'a> {
    family: &'a str,
    set: &'a str,
    number: &'a str,
    /// In log messages.
    label: String,
}

/// How log messages start: family, rule set, rule, first letter of the action.
fn prefix(family: &str, label: &str, rule: &str, action: &str) -> String {
    let action = action[..1].to_uppercase();
    format!("[{family}-{label}-{rule}-{action}]")
}

/// The same for a default action.
fn default_prefix(family: &str, label: &str, action: &str) -> String {
    let short: String = label.chars().take(19).collect();
    prefix(family, &short, "default", action)
}

/// Whether a rule is needed: fw4 accepts established and related packets and
/// drops invalid ones by itself, so its rules only see new connections.
fn state(rule: &Node, action: &str) -> Result<bool, String> {
    let states = values(rule, "state");
    let has = |s: &str| states.contains(&s);
    match action {
        _ if states.is_empty() => Ok(true),
        "accept" if has("invalid") => Err("invalid packets cannot be accepted".into()),
        "drop" | "reject" if has("established") || has("related") => {
            Err("established and related packets are always accepted".into())
        }
        _ => Ok(has("new")),
    }
}

/// fw4's name of an action.
fn target(action: &str) -> &'static str {
    match action {
        "accept" => "ACCEPT",
        "reject" => "REJECT",
        _ => "DROP",
    }
}
