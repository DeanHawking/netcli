//! `/etc/config/system` and `dropbear` as settings of the tree. The password,
//! the SSH keys and the settings of the kernel stay where they are.
use super::timezones::TIME_ZONES;
use crate::uci::{Import, Options, Present, Section, Settings};

pub fn import(present: &Present, into: &mut Import) {
    let sections = present.sections("system");
    for s in sections {
        match s.kind.as_str() {
            "system" => system(s, into),
            "timeserver" if s.id == "ntp" => ntp(s, into),
            _ => into.notes.keep("system", s, ""),
        }
    }
    let servers = present.sections("dropbear");
    let mut servers = servers.iter().filter(|s| s.kind == "dropbear");
    if let Some(s) = servers.next() {
        ssh(s, into);
    }
    for s in servers {
        into.notes.keep("dropbear", s, "a second SSH server");
    }
}

fn system(s: &Section, into: &mut Import) {
    let o = Options::of(s);
    let mut name = Settings::default();
    if let Some(value) = o.one("hostname") {
        name.add("system host-name", value);
    }
    if let Err(why) = into.set(&name) {
        into.notes.keep("system", s, &why);
    }

    // LuCI writes them with spaces
    let zone = o.one("zonename").unwrap_or("UTC").replace(' ', "_");
    let rules = TIME_ZONES.iter().find(|(name, _)| *name == zone);
    let now = o.one("timezone").unwrap_or("UTC");
    let is_utc = |rules: &str| ["UTC", "UTC0", "GMT0"].contains(&rules);
    match rules {
        Some((_, rules)) if *rules == now || is_utc(rules) && is_utc(now) => {
            if !is_utc(now) {
                let mut settings = Settings::default();
                settings.add("system time-zone", &zone);
                let _ = into.set(&settings);
            }
        }
        _ => into
            .notes
            .keep("system", s, &format!("time zone {zone} ({now})")),
    }

    if let (Some(host), true) = (o.one("log_ip"), o.is_on("log_remote", true)) {
        let path = format!("system syslog host {host}");
        let mut settings = Settings::default();
        settings.flag(&path);
        for (option, leaf) in [("log_port", "port"), ("log_proto", "protocol")] {
            if let Some(value) = o.one(option) {
                settings.add(&format!("{path} {leaf}"), value);
            }
        }
        if let Err(why) = into.set(&settings) {
            into.notes.keep("system", s, &format!("log_ip: {why}"));
        }
    }
    o.skip(&["log_remote", "log_port", "log_proto", "compat_version"]);
    o.skip(&["log_size", "ttylogin", "urandom_seed"]);
    o.skip(&["netcli_hostname", "netcli_clock", "netcli_log"]);
    into.notes.keep_rest("system", &o);
}

fn ntp(s: &Section, into: &mut Import) {
    let o = Options::of(s);
    let servers = o.all("server");
    let serves = o.is_on("enable_server", false);
    if !o.is_on("enabled", true) || servers.is_empty() {
        return;
    }
    if serves {
        return into.notes.keep("system", s, "it also serves the time");
    }
    let mut settings = Settings::default();
    for server in servers {
        settings.flag(&format!("service ntp server {server}"));
    }
    o.skip(&["interface"]);
    match into.set(&settings) {
        Ok(()) => into.notes.keep_rest("system", &o),
        Err(why) => into.notes.keep("system", s, &why),
    }
}

fn ssh(s: &Section, into: &mut Import) {
    let o = Options::of(s);
    if !o.is_on("enable", true) {
        return;
    }
    let mut settings = Settings::default();
    settings.add("service ssh port", o.one("Port").unwrap_or("22"));
    let passwords = o.is_on("PasswordAuth", true);
    if !(passwords && o.is_on("RootPasswordAuth", true)) {
        settings.flag("service ssh disable-password-authentication");
    }
    if let Some(seconds) = o.one("SSHKeepAlive") {
        settings.add("service ssh client-keepalive-interval", seconds);
    }
    match into.set(&settings) {
        Ok(()) => into.notes.keep_rest("dropbear", &o),
        Err(why) => into.notes.keep("dropbear", s, &why),
    }
}
