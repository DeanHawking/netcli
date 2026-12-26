//! `nat source` and `nat destination`.
use super::*;

/// Masquerading and fixed source addresses.
pub(super) fn source(tree: &Node, out: &mut Vec<Section>) -> Result<(), String> {
    for (number, rule) in instances(tree, "nat source rule") {
        let fail = |why: String| format!("[nat source rule {number}] {why}");
        let Some(port) = value(rule, "outbound-interface name") else {
            return Err(fail("'outbound-interface name' must be set".into()));
        };
        check_ports(rule, &["source port", "destination port"]).map_err(fail)?;
        let to = value(rule, "translation address");
        let (target, address): (&str, &[&str]) = match &to {
            _ if rule.get("exclude").is_some() => ("ACCEPT", &[]),
            Some("masquerade") => ("MASQUERADE", &[]),
            Some(ip) => ("SNAT", std::slice::from_ref(ip)),
            None => return Err(fail("'translation address' must be set".into())),
        };
        if rule.get("disable").is_some() {
            continue;
        }
        let protocol = value(rule, "protocol").unwrap_or("all");
        out.push(owned(
            format!("netcli_snat{number}"),
            "nat",
            &[
                ("name", &[&format!("nat source {number}")]),
                ("family", &["ipv4"]),
                ("device", &[&device(tree, port)]),
                ("proto", protocols(protocol)),
                ("src_ip", &values(rule, "source address")),
                ("src_port", &values(rule, "source port")),
                ("dest_ip", &values(rule, "destination address")),
                ("dest_port", &values(rule, "destination port")),
                ("snat_ip", address),
                ("target", &[target]),
            ],
        ));
    }
    Ok(())
}

/// Port forwarding. `owner`: NetCLI owns the firewall.
pub(super) fn destination(
    tree: &Node,
    zones: &[Zone],
    owner: bool,
    out: &mut Vec<Section>,
) -> Result<(), String> {
    let mut own_zones = Vec::new();
    for (number, rule) in instances(tree, "nat destination rule") {
        let fail = |why: String| format!("[nat destination rule {number}] {why}");
        let Some(port) = value(rule, "inbound-interface name") else {
            return Err(fail("'inbound-interface name' must be set".into()));
        };
        let ports = ["source port", "destination port", "translation port"];
        check_ports(rule, &ports).map_err(fail)?;
        // fw4 redirects by zone, not by interface
        let has_port = |z: &&Zone| z.ports.iter().flatten().any(|p| *p == port);
        let zone = match zones.iter().find(has_port) {
            // without a firewall, a zone that lets everything through will do
            None if zones.is_empty() && owner => {
                let zone = format!("nat_{}", port.replace('.', "_"));
                if !own_zones.contains(&zone) {
                    let accept: &[&str] = &["ACCEPT"];
                    out.push(owned(
                        format!("netcli_{zone}"),
                        "zone",
                        &[
                            ("name", &[&zone]),
                            ("device", &[&device(tree, port)]),
                            ("input", accept),
                            ("output", accept),
                            ("forward", accept),
                        ],
                    ));
                    own_zones.push(zone.clone());
                }
                zone
            }
            None => return Err(fail(format!("{port} must belong to a firewall zone"))),
            Some(z) if z.ports.as_ref().is_some_and(|p| p.len() > 1) => {
                return Err(fail(format!(
                    "{port} must be the only interface of its zone"
                )))
            }
            Some(z) => z.name.to_string(),
        };
        let address = values(rule, "translation address");
        let to_port = values(rule, "translation port");
        if address.is_empty() && to_port.is_empty() {
            return Err(fail(
                "'translation address' or 'translation port' must be set".into(),
            ));
        }
        if rule.get("disable").is_some() {
            continue;
        }
        let protocol = value(rule, "protocol").unwrap_or("all");
        out.push(owned(
            format!("netcli_dnat{number}"),
            "redirect",
            &[
                ("name", &[&format!("nat destination {number}")]),
                ("family", &["ipv4"]),
                ("src", &[&zone]),
                ("proto", protocols(protocol)),
                ("src_ip", &values(rule, "source address")),
                ("src_port", &values(rule, "source port")),
                ("src_dip", &values(rule, "destination address")),
                ("src_dport", &values(rule, "destination port")),
                ("dest_ip", &address),
                ("dest_port", &to_port),
                ("reflection", &["0"]),
                ("target", &["DNAT"]),
            ],
        ));
    }
    Ok(())
}
