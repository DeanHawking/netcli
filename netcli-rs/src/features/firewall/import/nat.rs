//! Masquerading and port forwards.
use super::rules::{description, port_list, protocols, Lines, Rule, Side};
use super::*;
use crate::config::address::Cidr;
use crate::features::interfaces::static_addresses;

/// The numbers of masquerading, behind room for exceptions.
const FIRST_SOURCE: usize = 100;

/// `masq` and `mtu_fix` of a zone.
pub(super) fn masquerade(o: &Options, zone: &Zone, trial: &mut Trial) {
    if o.is_on("masq", false) {
        for port in &zone.ports {
            trial.sources += 1;
            let number = FIRST_SOURCE + (trial.sources - 1) * 10;
            let path = format!("nat source rule {number}");
            let settings = &mut trial.settings;
            settings.add(&format!("{path} outbound-interface name"), port);
            settings.add(&format!("{path} translation address"), "masquerade");
        }
    }
    if o.is_on("mtu_fix", false) {
        for port in &zone.ports {
            if port.starts_with("pppoe") {
                let path = format!("interfaces pppoe {port} ip adjust-mss");
                trial.settings.add(&path, "clamp-mss-to-pmtu");
            } else if port.starts_with("wg") {
                trial
                    .notes
                    .lose(PACKAGE, o.section, &format!("mtu_fix for {port}"));
            }
        }
    }
    if !o.is_on("masq6", false) {
        o.skip(&["masq6"]);
    }
}

/// `redirect` sections. In a zone of NetCLI a forwarded connection needs a rule
/// that accepts it.
pub(super) fn forwards(
    sections: &[Section],
    zones: &[Zone],
    into: &Import,
    rules: &mut Rules,
    trial: &mut Trial,
) {
    let mut number = 0;
    let mut reflected = false;
    for s in sections.iter().filter(|s| s.kind == "redirect") {
        let o = Options::of(s);
        let is_on = o.is_on("enabled", true);
        number += 10;
        let path = format!("nat destination rule {number}");
        let found = forward(&o, &path, zones, into).and_then(|found| {
            into.fits(&found.0)?;
            Ok(found)
        });
        match found {
            Ok((settings, rule)) => {
                trial.settings.append(settings);
                rules.0.push(rule);
                reflected |= is_on && o.one("dest_ip").is_some() && o.is_on("reflection", true);
            }
            Err(why) if is_on => trial.notes.lose(PACKAGE, s, &why),
            Err(_) => {}
        }
    }
    if reflected {
        trial.notes.lost.push(format!(
            "{PACKAGE}: port forwards for the clients inside, under the outer address \
             (reflection)"
        ));
    }
}

fn forward(
    o: &Options,
    path: &str,
    zones: &[Zone],
    into: &Import,
) -> Result<(Settings, Rule), String> {
    let target = o.one("target").unwrap_or("DNAT");
    if !target.eq_ignore_ascii_case("dnat") {
        return Err(format!("target '{target}'"));
    }
    if !matches!(o.one("family"), None | Some("any" | "ipv4")) {
        return Err("it is not for IPv4".into());
    }
    let src = o.one("src").unwrap_or_default();
    let zone = zones.iter().find(|z| z.name == src);
    let zone = zone.ok_or(format!("there is no zone '{src}'"))?;
    let [port] = &zone.ports[..] else {
        return Err(format!("zone '{src}' has several interfaces"));
    };
    let protocols = protocols(o)?;
    let [protocol] = protocols[..] else {
        return Err("several protocols".into());
    };
    let one = |option| -> Result<Option<String>, String> { port_list(&o.all(option)) };
    let (from, to) = (one("src_dport")?, one("dest_port")?);
    let host = o.one("dest_ip");
    if host.is_none() && to.is_none() {
        return Err("it has no 'dest_ip'".into());
    }

    let mut settings = Settings::default();
    let mut lines = Lines::default();
    lines.add("action", "accept");
    let mut both = |leaf: &'static str, value: &str| {
        settings.add(&format!("{path} {leaf}"), value);
        lines.add(leaf, value);
    };
    if let Some(name) = o.one("name").and_then(|n| description(n, into)) {
        both("description", name);
    }
    if protocol != "all" {
        both("protocol", protocol);
    }
    if let Some(address) = o.one("src_ip") {
        both("source address", address);
    }
    if let Some(port) = one("src_port")? {
        both("source port", &port);
    }
    let mut nat = |leaf: &str, value: Option<&str>| {
        if let Some(value) = value {
            settings.add(&format!("{path} {leaf}"), value);
        }
    };
    nat("inbound-interface name", Some(port));
    nat("destination address", o.one("src_dip"));
    nat("destination port", from.as_deref());
    nat("translation address", host);
    nat("translation port", to.as_deref());
    if let Some(host) = host {
        lines.add("destination address", host);
    }
    if let Some(port) = to.or(from) {
        lines.add("destination port", &port);
    }
    if !o.is_on("enabled", true) {
        settings.flag(&format!("{path} disable"));
        lines.add("disable", "");
    }

    let inside = |ip: &str| {
        let addresses = static_addresses(&into.tree, false);
        let within = |(_, net): &&(String, Cidr)| net.contains(ip);
        let port = addresses.iter().find(within)?.0.clone();
        zones.iter().find(|z| z.ports.contains(&port))
    };
    let dest = match (o.one("dest"), host) {
        (_, None) => Side::Router,
        (Some(name), _) if zones.iter().any(|z| z.name == name) => Side::Zone(name.into()),
        (_, Some(ip)) => {
            let zone = inside(ip).ok_or(format!("{ip} is in no zone"))?;
            Side::Zone(zone.name.into())
        }
    };
    if dest == Side::Zone(src.into()) {
        return Err("it stays within one zone".into());
    }
    o.skip(&["reflection", "reflection_src", "reflection_zone"]);
    o.all_read()?;
    Ok((settings, Rule::accept(Side::Zone(src.into()), dest, lines)))
}
