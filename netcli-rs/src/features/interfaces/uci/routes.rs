//! `protocols static`.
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
