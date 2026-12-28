//! PPPoE connections.
use super::ports::Place;
use super::*;

pub(super) fn connection(o: &Options, place: &Place, taken: &[Taken]) -> Result<Found, String> {
    let device = o.one("device").ok_or("it has no 'device'")?;
    let Found {
        name: source,
        mut settings,
        ..
    } = place.of(device)?;
    let count = taken.iter().filter(|t| t.name.starts_with("pppoe")).count();
    let name = format!("pppoe{count}");
    let path = format!("interfaces pppoe {name}");
    settings.add(&format!("{path} source-interface"), &source);
    for (option, leaf) in [
        ("username", "authentication username"),
        ("password", "authentication password"),
        ("ac", "access-concentrator"),
        ("service", "service-name"),
        ("host_uniq", "host-uniq"),
        ("mtu", "mtu"),
    ] {
        if let Some(value) = o.one(option) {
            settings.add(&format!("{path} {leaf}"), value);
        }
    }
    if o.one("username").is_none() || o.one("password").is_none() {
        return Err("it has no 'username' or 'password'".into());
    }
    if let Some(metric) = o.one("metric").filter(|m| !["0", "1"].contains(m)) {
        settings.add(&format!("{path} default-route-distance"), metric);
    }
    for (option, leaf) in [
        ("defaultroute", "no-default-route"),
        ("peerdns", "no-peer-dns"),
    ] {
        if !o.is_on(option, true) {
            settings.flag(&format!("{path} {leaf}"));
        }
    }
    if o.is_on("disabled", false) {
        settings.flag(&format!("{path} disable"));
    }
    o.skip(&["proto", "pppname", "ipv6"]);
    Ok(Found {
        name,
        path,
        settings,
    })
}
