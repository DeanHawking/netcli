//! Host name, clock, log and the SSH server.
//!
//! All of them stay as they are until they are set; deleting them later brings
//! back the default or turns the service off.
use super::timezones::TIME_ZONES;
use crate::config::tree::{at, instances, value, values, Node};
use crate::features::interfaces::{check_port, device};
use crate::uci::{owned, Edits, Section};

const DEFAULT_HOSTNAME: &str = "OpenWrt";

/// Several settings share one section, so each has a mark of its own.
const NAME: &str = "netcli_hostname";
const CLOCK: &str = "netcli_clock";
const LOG: &str = "netcli_log";

/// Host name, time zone, remote log and NTP.
pub fn system(e: &mut Edits, _: &[Section], tree: &Node) -> Result<(), String> {
    let servers = instances(tree, "system syslog host");
    if servers.len() > 1 {
        return Err("[system syslog] OpenWrt sends the log to one host only".into());
    }
    let zone = value(tree, "system time-zone");
    let name = value(tree, "system host-name");
    let Some(section) = e.sections.iter().find(|s| s.kind == "system") else {
        if name.is_some() || zone.is_some() || !servers.is_empty() {
            return Err("[system] /etc/config/system has no 'system' section".into());
        }
        return ntp(e, tree);
    };
    let id = section.id.as_str();
    if name.is_some() || section.is(NAME, "1") {
        e.option(id, "hostname", &[name.unwrap_or(DEFAULT_HOSTNAME)]);
        e.option(id, NAME, &["1"]);
    }

    if zone.is_some() || section.is(CLOCK, "1") {
        let zone = zone.unwrap_or("UTC");
        let known = TIME_ZONES.iter().find(|(name, _)| *name == zone);
        let rules = known.map_or("UTC0", |(_, rules)| rules);
        e.option(id, "zonename", &[zone]);
        e.option(id, "timezone", &[rules]);
        e.option(id, CLOCK, &["1"]);
    }

    if !servers.is_empty() || section.is(LOG, "1") {
        let (mut host, mut port, mut protocol) = (vec![], vec![], vec![]);
        for (name, config) in servers {
            host.push(name);
            port.push(value(config, "port").unwrap_or("514"));
            protocol.push(value(config, "protocol").unwrap_or("udp"));
        }
        e.option(id, "log_ip", &host);
        e.option(id, "log_port", &port);
        e.option(id, "log_proto", &protocol);
        e.option(id, "log_remote", &["1"][..host.len()]);
        e.option(id, LOG, &["1"]);
    }
    ntp(e, tree)
}

/// The NTP client, which can also serve the time.
fn ntp(e: &mut Edits, tree: &Node) -> Result<(), String> {
    // OpenWrt's init script only reads the section of this name
    let id = "ntp";
    let section = e.sections.iter().find(|s| s.id == id);
    let Some(config) = at(tree, "service ntp") else {
        if section.is_some_and(Section::marked) {
            e.option(id, "enabled", &["0"]);
        }
        return Ok(());
    };
    let servers = values(config, "server");
    if servers.is_empty() {
        return Err("[service ntp] 'server' must be set".into());
    }
    if section.is_none() {
        e.create(id, "timeserver");
    }
    let interface = value(config, "interface");
    if let Some(port) = interface {
        // ntpd ends at once if it cannot listen there
        check_port(tree, port).map_err(|e| format!("[service ntp] {e}"))?;
    }
    let interface = interface.map(|i| device(tree, i));
    let interface: Vec<&str> = interface.as_deref().into_iter().collect();
    let serve = if interface.is_empty() { "0" } else { "1" };
    e.option(id, "netcli", &["1"]);
    e.option(id, "enabled", &["1"]);
    e.option(id, "server", &servers);
    e.option(id, "enable_server", &[serve]);
    e.option(id, "interface", &interface);
    Ok(())
}

/// dropbear listens on one port per section. The first one takes over
/// OpenWrt's section.
pub fn ssh(e: &mut Edits, _: &[Section], tree: &Node) -> Result<(), String> {
    let first = e.sections.iter().find(|s| s.kind == "dropbear");
    let ours = |s: &Section| s.id.starts_with("netcli_ssh") && s.marked();
    let Some(config) = at(tree, "service ssh") else {
        if let Some(s) = first.filter(|s| s.marked()) {
            e.option(&s.id, "enable", &["0"]);
            let id = s.id.clone();
            e.replace_all(|s| ours(s) && s.id != id, &[]);
        }
        return Ok(());
    };
    let mut ports = values(config, "port");
    if ports.is_empty() {
        ports.push("22");
    }
    let passwords: &[&str] = match config.get("disable-password-authentication") {
        Some(_) => &["off"],
        None => &["on"],
    };
    let keepalive = values(config, "client-keepalive-interval");
    let options = |port| {
        [
            ("enable", &["1"][..]),
            ("Port", port),
            ("PasswordAuth", passwords),
            ("RootPasswordAuth", passwords),
            ("SSHKeepAlive", &keepalive[..]),
        ]
    };
    let id = match first {
        Some(s) => s.id.clone(),
        None => {
            e.create("netcli_ssh1", "dropbear");
            "netcli_ssh1".to_string()
        }
    };
    e.option(&id, "netcli", &["1"]);
    for (option, values) in options(&ports[..1]) {
        e.option(&id, option, values);
    }
    let more: Vec<Section> = (1..ports.len())
        .map(|i| {
            let id = format!("netcli_ssh{}", i + 1);
            owned(id, "dropbear", &options(&ports[i..=i]))
        })
        .collect();
    e.replace_all(|s| ours(s) && s.id != id, &more);
    Ok(())
}
