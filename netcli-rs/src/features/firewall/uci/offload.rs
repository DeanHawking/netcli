//! `firewall flowtable`: connections that pass the firewall by.
use super::*;

/// Who forwards the connections past the firewall.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Offload {
    Software,
    Hardware,
}

/// fw4 leaves these out of its flowtable.
fn is_wireguard(port: &str) -> bool {
    port.starts_with("wg")
}

/// Whether connections are offloaded. fw4 can only do it for all TCP and UDP
/// connections between all zones, so the tree must not ask for less.
pub(super) fn chosen(tree: &Node, zones: &[Zone]) -> Result<Option<Offload>, String> {
    let tables = instances(tree, "firewall flowtable");
    for (name, config) in &tables {
        let fail = |why: String| format!("[firewall flowtable {name}] {why}");
        if values(config, "interface").is_empty() {
            return Err(fail("at least one 'interface' must be set".into()));
        }
        for port in values(config, "interface") {
            if is_wireguard(port) {
                return Err(fail(format!("OpenWrt does not offload {port}, remove it")));
            }
            check_port(tree, port).map_err(fail)?;
        }
    }
    let mut used: Option<&str> = None;
    for family in ["ipv4", "ipv6"] {
        let path = format!("firewall {family} forward filter rule");
        for (number, rule) in instances(tree, &path) {
            if value(rule, "action") != Some("offload") {
                continue;
            }
            let fail = |why: String| Err(format!("[{path} {number}] {why}"));
            let Some(target) = value(rule, "offload-target") else {
                return fail("'action offload' needs an 'offload-target'".into());
            };
            if !tables.iter().any(|(name, _)| *name == target) {
                return fail(format!("there is no 'firewall flowtable {target}'"));
            }
            for leaf in rule.names() {
                let known = match leaf {
                    "action" | "description" | "disable" | "offload-target" => true,
                    "protocol" => {
                        value(rule, leaf).is_some_and(|p| ["all", "tcp_udp"].contains(&p))
                    }
                    "state" => {
                        let states = values(rule, leaf);
                        states.contains(&"established")
                            && states
                                .iter()
                                .all(|s| ["established", "related"].contains(s))
                    }
                    _ => false,
                };
                if !known {
                    return fail(format!(
                        "'{leaf}' cannot limit 'action offload': OpenWrt offloads all \
                         established TCP and UDP connections"
                    ));
                }
            }
            if rule.get("disable").is_some() {
                continue;
            }
            if used.is_some_and(|other| other != target) {
                return fail("OpenWrt only has one flowtable at a time".into());
            }
            used = Some(target);
        }
    }
    let Some((name, config)) = tables.iter().find(|(name, _)| Some(*name) == used) else {
        return Ok(None);
    };
    let fail = |why: String| Err(format!("[firewall flowtable {name}] {why}"));
    let ports: Vec<&str> = zones
        .iter()
        .flat_map(|z| z.ports.iter().flatten().copied())
        .collect();
    if ports.is_empty() {
        return fail("OpenWrt only offloads between firewall zones, and there are none".into());
    }
    // PPPoE is offloaded on the port below it, so either of them will do
    let below = |port: &str| value(tree, &format!("interfaces pppoe {port} source-interface"));
    let same = |a: &str, b: &str| a == b || below(a) == Some(b) || below(b) == Some(a);
    let listed = values(config, "interface");
    if let Some(port) = ports
        .iter()
        .filter(|p| !is_wireguard(p))
        .find(|p| !listed.iter().any(|l| same(l, p)))
    {
        return fail(format!(
            "OpenWrt offloads between all firewall zones, so 'interface {port}' must be set too"
        ));
    }
    if let Some(port) = listed.iter().find(|l| !ports.iter().any(|p| same(l, p))) {
        return fail(format!("{port} is in no firewall zone"));
    }
    Ok(Some(match value(config, "offload") {
        Some("hardware") => Offload::Hardware,
        _ => Offload::Software,
    }))
}
