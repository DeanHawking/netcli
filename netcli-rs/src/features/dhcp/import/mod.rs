//! `/etc/config/dhcp` as settings of the tree.
mod hosts;
mod pool;

use crate::uci::{Import, Options, Present, Section, Settings};
use std::net::IpAddr;

const PACKAGE: &str = "dhcp";

/// What the file says on a router that nobody has changed. The rest is worth
/// telling.
const USUAL: [(&str, &str); 19] = [
    ("authoritative", "1"),
    ("boguspriv", "1"),
    ("domain", "lan"),
    ("domainneeded", "1"),
    ("ednspacket_max", "1232"),
    ("expandhosts", "1"),
    ("filter_a", "0"),
    ("filter_aaaa", "0"),
    ("filterwin2k", "0"),
    ("leasefile", "/tmp/dhcp.leases"),
    ("local", "/lan/"),
    ("localise_queries", "1"),
    ("localservice", "1"),
    ("nonegcache", "0"),
    ("nonwildcard", "1"),
    ("readethers", "1"),
    ("rebind_localhost", "1"),
    ("rebind_protection", "1"),
    ("resolvfile", "/tmp/resolv.conf.d/resolv.conf.auto"),
];

pub fn import(present: &Present, into: &mut Import) {
    let sections = present.sections(PACKAGE);
    let of_kind = |kind: &'static str| sections.iter().filter(move |s| s.kind == kind);
    if let Some(s) = of_kind("dnsmasq").next() {
        forwarding(s, into);
    }
    pool::import(present, into);
    hosts::import(sections, into);
    for s in of_kind("domain") {
        let o = Options::of(s);
        let mut settings = Settings::default();
        if let (Some(name), Some(ip)) = (o.one("name"), o.one("ip")) {
            settings.add(&format!("{HOST_NAME} {name} inet"), ip);
        }
        if let Err(why) = o.all_read().and_then(|()| into.set(&settings)) {
            into.notes.keep(PACKAGE, s, &why);
        }
    }
    let known = ["dnsmasq", "dhcp", "host", "domain", "odhcpd"];
    for s in sections.iter().filter(|s| !known.contains(&&*s.kind)) {
        into.notes.keep(PACKAGE, s, "");
    }
    for s in of_kind("dnsmasq").skip(1) {
        into.notes.keep(PACKAGE, s, "a second DNS server");
    }
}

const HOST_NAME: &str = "system static-host-mapping host-name";

/// The servers that dnsmasq asks.
fn forwarding(s: &Section, into: &mut Import) {
    let o = Options::of(s);
    let (servers, others): (Vec<_>, Vec<_>) = o
        .all("server")
        .into_iter()
        .partition(|v| v.parse::<IpAddr>().is_ok());
    let only_these = o.is_on("noresolv", false);
    let mut settings = Settings::default();
    let leaf = match only_these {
        true => "service dns forwarding name-server",
        false => "system name-server",
    };
    for server in &servers {
        settings.add(leaf, server);
    }
    if let Some(size) = o.one("cachesize").filter(|size| *size != "1000") {
        settings.add("service dns forwarding cache-size", size);
    }
    if let Err(why) = into.set(&settings) {
        into.notes.keep(PACKAGE, s, &why);
    }
    if !others.is_empty() {
        into.notes
            .keep(PACKAGE, s, &format!("server {}", others.join(", ")));
    }
    if only_these && servers.is_empty() {
        into.notes.keep(PACKAGE, s, "noresolv");
    }
    for (name, usual) in USUAL {
        if s.is(name, usual) {
            o.skip(&[name]);
        }
    }
    o.skip(&["netcli_servers"]);
    into.notes.keep_rest(PACKAGE, &o);
}
