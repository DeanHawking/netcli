//! `protocols static`.
use super::addresses::prefix;
use super::*;

/// `protocols static`.
pub(super) fn translate(sections: &[Section], tree: &Node) -> Result<Vec<Section>, String> {
    let mut routes = Vec::new();
    let all = ["route", "route6"].into_iter().flat_map(|kind| {
        let routes = instances(tree, &format!("protocols static {kind}"));
        routes.into_iter().map(move |(t, c)| (kind, t, c))
    });
    for (kind, target, config) in all {
        let fail = |why: String| format!("[protocols static {kind} {target}] {why}");
        let mut add = |options: &[(&str, &[&str])]| {
            let id = format!("netcli_route{}", routes.len() + 1);
            let target: [(&str, &[&str]); 1] = [("target", &[target])];
            routes.push(owned(id, kind, &[&target, options].concat()));
        };
        let mut distances = Vec::new();
        for (gateway, hop) in instances(config, "next-hop") {
            // netifd needs to know the interface
            let addresses = static_addresses(tree, kind == "route6");
            let connected = addresses
                .iter()
                .find(|(_, a)| a.contains(gateway))
                .map(|(port, _)| port.as_str());
            let Some(port) = value(hop, "interface").or(connected) else {
                return Err(fail(format!(
                    "next-hop {gateway} is in no connected network; add 'interface' to it"
                )));
            };
            check_port(tree, port).map_err(fail)?;
            let distance = value(hop, "distance").unwrap_or(STATIC_DISTANCE);
            distances.push(distance);
            add(&[
                ("interface", &[&section_name(sections, tree, port)]),
                ("gateway", &[gateway]),
                ("metric", &[distance]),
            ]);
        }
        for (port, hop) in instances(config, "interface") {
            check_port(tree, port).map_err(fail)?;
            let distance = value(hop, "distance").unwrap_or(STATIC_DISTANCE);
            distances.push(distance);
            add(&[
                ("interface", &[&section_name(sections, tree, port)]),
                ("metric", &[distance]),
            ]);
        }
        if config.get("blackhole").is_some() {
            distances.push("254");
            add(&[("type", &["blackhole"]), ("metric", &["254"])]);
        }
        if distances.is_empty() {
            return Err(fail(
                "'next-hop', 'interface' or 'blackhole' must be set".into(),
            ));
        }
        let count = distances.len();
        distances.sort_unstable();
        distances.dedup();
        if distances.len() < count {
            return Err(fail("each next-hop needs a 'distance' of its own".into()));
        }
    }
    Ok(routes)
}

/// Routes of others that the tree has now, too, are replaced by its own.
pub(super) fn replace_foreign(e: &mut Edits, routes: &[Section]) {
    // a route that says more is another one, for example in a table of its own
    let known = [
        "interface",
        "target",
        "netmask",
        "gateway",
        "metric",
        "type",
    ];
    let distance = |s: &Section| match s.values("metric").first().map(String::as_str) {
        None | Some("0") => "1".to_string(),
        Some(metric) => metric.into(),
    };
    let same = |a: &Section, b: &Section| {
        let has = |o: &str| a.values(o) == b.values(o);
        a.kind == b.kind
            && a.options.keys().all(|o| known.contains(&o.as_str()))
            && destination(a) == destination(b)
            && distance(a) == distance(b)
            && has("gateway")
            && has("type")
            && (has("interface") || a.is("type", "blackhole"))
    };
    for s in e.sections.iter().filter(|s| !s.marked()) {
        if s.kind == "interface" {
            for (option, kind, v6) in [("gateway", "route", false), ("ip6gw", "route6", true)] {
                let Some(gateway) = gateway(s, v6) else {
                    continue;
                };
                let is_default = |r: &Section| {
                    let target = destination(r);
                    let all = target.is_some_and(|t| t.ends_with("/0"));
                    all && r.kind == kind && r.is("interface", &s.id) && r.is("gateway", gateway)
                };
                if routes.iter().any(is_default) {
                    e.option(&s.id, option, &[]);
                }
            }
        }
        if ["route", "route6"].contains(&s.kind.as_str()) && routes.iter().any(|r| same(s, r)) {
            e.delete(&s.id);
        }
    }
}

/// The router that an interface section names as the way to everywhere. Other
/// protocols do not look at it.
pub fn gateway(s: &Section, v6: bool) -> Option<&str> {
    if !s.is("proto", "static") {
        return None;
    }
    let option = if v6 { "ip6gw" } else { "gateway" };
    s.values(option).first().map(String::as_str)
}

/// Where a route goes. OpenWrt also takes a separate netmask, or none for one
/// host.
pub fn destination(s: &Section) -> Option<String> {
    let target = s.values("target").first()?;
    let v6 = s.kind == "route6";
    if target.contains('/') {
        return Some(target.clone());
    }
    if target == "default" {
        return Some(if v6 { "::/0" } else { "0.0.0.0/0" }.into());
    }
    let prefix = match s.values("netmask").first() {
        Some(mask) => mask.parse().ok().or_else(|| prefix(mask))?,
        None if v6 => 128,
        None => 32,
    };
    Some(format!("{target}/{prefix}"))
}
