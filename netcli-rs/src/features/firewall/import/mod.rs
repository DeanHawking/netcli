//! OpenWrt's firewall as zones, rule sets and NAT.
//!
//! A commit switches all of it off, so it is taken only if every network that
//! it lets through is in the tree. Otherwise it stays as it is, as a whole.
//! Single rules that are not understood are named instead.
//!
//! fw4 has a chain for the traffic from each zone to the router and one for
//! what it forwards; the tree has a rule set for each pair of zones.
mod nat;
mod pairs;
mod rules;

use crate::features::interfaces::{network, Network};
use crate::uci::{Import, Notes, Options, Present, Section, Settings};
use rules::Rules;

const PACKAGE: &str = "firewall";

/// Names for the zone of the router itself.
const LOCAL: [&str; 3] = ["LOCAL", "ROUTER", "NETCLI"];

pub fn import(present: &Present, into: &mut Import) {
    let sections = present.sections(PACKAGE);
    let is_on = |s: &&Section| s.kind == "zone" && Options::of(s).is_on("enabled", true);
    if !sections.iter().any(|s| is_on(&s)) {
        return;
    }
    let mut trial = Trial::default();
    let found = translate(present, into, &mut trial);
    match found.and_then(|()| into.set(&trial.settings)) {
        Ok(()) => {
            into.notes.append(trial.notes);
        }
        Err(why) => into.notes.kept.push(format!(
            "{PACKAGE}: all of it, also NAT and port forwards: {why}"
        )),
    }
}

/// What would be imported, as long as nothing speaks against it.
#[derive(Default)]
struct Trial {
    settings: Settings,
    /// Rules of `nat source` so far.
    sources: usize,
    notes: Notes,
}

/// A zone of fw4.
struct Zone<'a> {
    name: &'a str,
    ports: Vec<String>,
    input: Policy,
    output: Policy,
}

#[derive(Clone, Copy, PartialEq)]
enum Policy {
    Accept,
    Reject,
    Drop,
}

impl Policy {
    fn of(o: &Options, name: &'static str, default: Policy) -> Policy {
        match o.one(name).map(str::to_lowercase).as_deref() {
            Some("accept") => Policy::Accept,
            Some("reject") => Policy::Reject,
            Some("drop") => Policy::Drop,
            _ => default,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Policy::Accept => "accept",
            Policy::Reject => "reject",
            Policy::Drop => "drop",
        }
    }
}

fn translate(present: &Present, into: &Import, trial: &mut Trial) -> Result<(), String> {
    let sections = present.sections(PACKAGE);
    let of_kind = |kind: &'static str| sections.iter().filter(move |s| s.kind == kind);
    let defaults = of_kind("defaults").next().ok_or("it has no 'defaults'")?;
    let defaults = Options::of(defaults);
    let input = Policy::of(&defaults, "input", Policy::Drop);
    let output = Policy::of(&defaults, "output", Policy::Drop);
    let forward = Policy::of(&defaults, "forward", Policy::Drop);

    let zones = zones(present, into, [input, output, forward], trial)?;
    let mut rules = Rules::default();
    for s in of_kind("rule") {
        // one that is off already is not missed
        let is_off = !Options::of(s).is_on("enabled", true);
        if let (Err(why), false) = (rules.read(s, &zones, into), is_off) {
            trial.notes.lose(PACKAGE, s, &why);
        }
    }
    for s in of_kind("forwarding") {
        if let Err(why) = rules.forwarding(s, &zones) {
            trial.notes.lose(PACKAGE, s, &why);
        }
    }
    nat::forwards(sections, &zones, into, &mut rules, trial);
    for s in of_kind("nat").filter(|s| Options::of(s).is_on("enabled", true)) {
        trial.notes.lose(PACKAGE, s, "NAT rules are not imported");
    }

    let local = LOCAL
        .into_iter()
        .find(|l| zones.iter().all(|z| z.name != *l));
    let local = local.ok_or("no name is left for the router")?;
    pairs::write(&zones, local, forward, &rules.0, trial);
    options(&defaults, &zones, trial);
    if output != Policy::Accept {
        trial.notes.lose(PACKAGE, defaults.section, "output");
    }
    let known = ["defaults", "zone", "forwarding", "rule", "redirect", "nat"];
    for s in sections.iter().filter(|s| !known.contains(&&*s.kind)) {
        trial.notes.keep(PACKAGE, s, "");
    }
    Ok(())
}

/// The zones and what each says by itself. `defaults`: what they do with input,
/// output and forwarded packets if they do not say it.
fn zones<'a>(
    present: &'a Present,
    into: &Import,
    [input, output, forward]: [Policy; 3],
    trial: &mut Trial,
) -> Result<Vec<Zone<'a>>, String> {
    let mut zones: Vec<Zone> = Vec::new();
    let sections = present.sections(PACKAGE);
    for s in sections.iter().filter(|s| s.kind == "zone") {
        let o = Options::of(s);
        if !o.is_on("enabled", true) {
            continue;
        }
        let name = o.one("name").ok_or("a zone has no name")?;
        for option in ["device", "subnet", "family"] {
            if o.one(option).is_some() {
                return Err(format!("zone '{name}' has '{option}'"));
            }
        }
        let ports = ports(present, into, &o)?;
        if let Some(other) = zones
            .iter()
            .find(|z| z.ports.iter().any(|p| ports.contains(p)))
        {
            return Err(format!("'{name}' and '{}' share an interface", other.name));
        }
        if ports.is_empty() {
            trial.notes.lose(PACKAGE, s, "it has no interface");
            continue;
        }
        let zone = Zone {
            name,
            input: Policy::of(&o, "input", input),
            output: Policy::of(&o, "output", output),
            ports,
        };
        let path = format!("firewall zone {name}");
        for port in &zone.ports {
            trial.settings.add(&format!("{path} interface"), port);
        }
        if Policy::of(&o, "forward", forward) != Policy::Accept {
            let path = format!("{path} intra-zone-filtering action");
            trial.settings.add(&path, "drop");
        }
        nat::masquerade(&o, &zone, trial);
        if !o.rest().is_empty() {
            trial.notes.lose(PACKAGE, s, &o.rest().join(", "));
        }
        zones.push(zone);
    }
    if zones.is_empty() {
        return Err("no zone has an interface".into());
    }
    Ok(zones)
}

/// The interfaces of a zone in the tree.
fn ports(present: &Present, into: &Import, zone: &Options) -> Result<Vec<String>, String> {
    let mut ports = Vec::new();
    for id in zone.all("network") {
        match network(present.sections("network"), &into.tree, id) {
            Network::Interface(port) if !ports.contains(&port) => ports.push(port),
            Network::Missing => return Err(format!("network '{id}' is not imported")),
            _ => {}
        }
    }
    Ok(ports)
}

/// A zone, or the router itself.
type End<'a> = Option<&'a Zone<'a>>;

/// `global-options` and the flowtable.
fn options(o: &Options, zones: &[Zone], trial: &mut Trial) {
    for (option, leaf) in [
        ("accept_redirects", "receive-redirects"),
        ("accept_source_route", "ip-src-route"),
        ("tcp_syncookies", "syn-cookies"),
    ] {
        if o.one(option).is_some() {
            let word = if o.is_on(option, true) {
                "enable"
            } else {
                "disable"
            };
            let path = format!("firewall global-options {leaf}");
            trial.settings.add(&path, word);
        }
    }
    let hardware = o.is_on("flow_offloading_hw", false);
    if o.is_on("flow_offloading", false) {
        let path = "firewall flowtable FAST";
        let ports = zones.iter().flat_map(|z| &z.ports);
        for port in ports.filter(|p| !p.starts_with("wg")) {
            trial.settings.add(&format!("{path} interface"), port);
        }
        if hardware {
            trial.settings.add(&format!("{path} offload"), "hardware");
        }
        for family in ["ipv4", "ipv6"] {
            let path = format!("firewall {family} forward filter rule 10");
            trial.settings.add(&format!("{path} action"), "offload");
            trial
                .settings
                .add(&format!("{path} offload-target"), "FAST");
        }
    }
    // a firewall of NetCLI drops invalid packets
    o.skip(&["drop_invalid", "syn_flood"]);
    trial.notes.keep_rest(PACKAGE, o);
}
