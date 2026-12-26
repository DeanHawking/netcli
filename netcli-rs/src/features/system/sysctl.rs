//! `system sysctl`: settings of the kernel. They are files below `/proc/sys`.
//!
//! OpenWrt sets them from `/etc/sysctl.conf` when it starts, and those of an
//! interface again when that appears. A comment above a line marks it as ours
//! and keeps what the kernel had before, which deleting the setting brings
//! back.
use crate::apply::Change;
use crate::config::param::{CustomType, ParamType};
use crate::config::tree::{instances, value, Node};
use crate::features::interfaces::interfaces;
use crate::system::runner::Env;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Names the file for `apply`.
pub const SYSCTL: &str = "sysctl.conf";

const PARAMETERS: &str = "system sysctl parameter";

/// Marks the next line; the value from before follows, if there was one.
const MARK: &str = "# netcli";
const WAS: &str = "# netcli: was ";

pub const NAME: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| relative_path(s).is_some(),
    help: &[("<name>", "For example: net.ipv4.tcp_fin_timeout")],
    names: Some(names),
});

pub const VALUE: ParamType = ParamType::Custom(&CustomType {
    // the others mean something in the file
    is_valid: |s| {
        ParamType::Text.matches(s)
            && s.trim() == s
            && !s.starts_with('=')
            && !s.contains(['#', '\\'])
    },
    help: &[("<value>", "Number or text; several numbers in quotes")],
    names: None,
});

/// A line of the file that is ours.
struct Setting<'a> {
    name: &'a str,
    value: &'a str,
    was: Option<&'a str>,
}

/// `net.ipv4.conf.eth0/10.forwarding` is `net/ipv4/conf/eth0.10/forwarding`.
fn relative_path(name: &str) -> Option<String> {
    let is_known = |c: char| c.is_ascii_alphanumeric() || "_-./".contains(c);
    let swap = |c| match c {
        '.' => '/',
        '/' => '.',
        c => c,
    };
    let path: String = name.chars().map(swap).collect();
    let is_part = |part: &str| !["", ".", ".."].contains(&part);
    let is_valid = name.chars().all(is_known) && path.contains('/') && path.split('/').all(is_part);
    is_valid.then_some(path)
}

fn root(env: &Env) -> PathBuf {
    env.paths.root.join("proc/sys")
}

fn file(env: &Env, name: &str) -> PathBuf {
    root(env).join(relative_path(name).unwrap_or_default())
}

/// The interface that a setting is for, and the same setting for interfaces
/// that will be made.
fn of_interface(name: &str) -> Option<(String, String)> {
    let path = relative_path(name)?;
    match path.split('/').collect::<Vec<_>>()[..] {
        ["net", family, kind @ ("conf" | "neigh"), interface, setting] => Some((
            interface.into(),
            format!("net.{family}.{kind}.default.{setting}"),
        )),
        _ => None,
    }
}

/// Values can be separated by tabs or spaces.
fn normal(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn read(env: &Env, name: &str) -> Option<String> {
    let value = fs::read_to_string(file(env, name)).ok()?;
    Some(normal(&value))
}

/// Changes a setting, unless it has this value.
fn set(env: &Env, name: &str, value: &str) -> io::Result<()> {
    if read(env, name).is_some_and(|now| now == normal(value)) {
        return Ok(());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(file(env, name))?;
    // the kernel takes a value at once, and tells how much of it
    match file.write(value.as_bytes())? {
        n if n == value.len() => Ok(()),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// Splits the file into our settings and the lines of others.
fn split(text: &str) -> (Vec<Setting<'_>>, Vec<&str>) {
    let (mut own, mut others) = (Vec::new(), Vec::new());
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let was = line.strip_prefix(WAS);
        if was.is_none() && line != MARK {
            others.push(line);
        } else if let Some((name, value)) = lines.next().and_then(|l| l.split_once('=')) {
            own.push(Setting { name, value, was });
        }
    }
    (own, others)
}

/// `/etc/sysctl.conf` with the settings of the tree at its end, where they
/// win.
pub fn translate(env: &Env, old: &str, tree: &Node) -> Result<String, String> {
    let (own, others) = split(old);
    let mut wanted = instances(tree, PARAMETERS);
    if own.is_empty() && wanted.is_empty() {
        return Ok(old.into());
    }
    // `all` comes before the interfaces, which it changes
    wanted.sort_by_key(|(name, _)| *name);
    let mut text: String = others.iter().map(|l| format!("{l}\n")).collect();
    for (name, config) in wanted {
        let value = value(config, "value")
            .ok_or_else(|| format!("[{PARAMETERS} {name}] 'value' must be set"))?;
        let was = match own.iter().find(|s| s.name == name) {
            Some(known) => known.was.map(String::from),
            None => read(env, name)
                .or_else(|| of_interface(name).and_then(|(_, default)| read(env, &default))),
        };
        let mark = was.map_or(MARK.into(), |was| format!("{WAS}{was}"));
        text.push_str(&format!("{mark}\n{name}={value}\n"));
    }
    Ok(text)
}

/// Hands the settings to the kernel.
pub fn apply(env: &Env, change: &Change) -> Result<(), String> {
    let [old, new] = [&change.old, &change.new].map(|t| String::from_utf8_lossy(t));
    let ((old, _), (new, _)) = (split(&old), split(&new));
    let gone = old.iter().filter(|o| !new.iter().any(|n| n.name == o.name));
    let back = gone.filter_map(|s| Some((s.name, s.was?)));
    // all of the new ones, because the others can change them as well
    let settings = back.chain(new.iter().map(|s| (s.name, s.value)));
    let mut failed = Vec::new();
    for (name, value) in settings {
        match set(env, name, value) {
            // OpenWrt sets it as soon as there is the interface
            Err(e) if e.kind() == io::ErrorKind::NotFound && of_interface(name).is_some() => {}
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => failed.push(format!(
                "[{PARAMETERS} {name}] the kernel does not accept '{value}'"
            )),
            Err(e) => failed.push(format!("[{PARAMETERS} {name}] {e}")),
            Ok(()) => {}
        }
    }
    match failed.is_empty() {
        true => Ok(()),
        false => Err(failed.join("\n")),
    }
}

/// Refuses settings that the kernel does not have or does not let change.
pub fn check(env: &Env, _: &Node, new: &Node) -> Result<(), String> {
    for (name, _) in instances(new, PARAMETERS) {
        let fail = |why: String| Err(format!("[{PARAMETERS} {name}] {why}"));
        if let Ok(file) = fs::metadata(file(env, name)) {
            if !is_setting(&file) {
                return fail("this is not a setting that can be changed".into());
            }
            continue;
        }
        match of_interface(name) {
            Some((interface, default)) if file(env, &default).exists() => {
                let mut known = interfaces(new).into_iter();
                if !known.any(|i| i.name == interface || i.device == interface) {
                    return fail(format!("there is no interface {interface}"));
                }
            }
            _ => return fail("the kernel does not have this setting".into()),
        }
    }
    Ok(())
}

/// Not only for reading, and not something that can only be triggered.
fn is_setting(file: &fs::Metadata) -> bool {
    file.is_file() && file.permissions().mode() & 0o600 == 0o600
}

/// The settings of this kernel. Of interfaces only those of the configuration.
fn names(env: &Env, tree: &Node) -> Vec<String> {
    fn walk(directory: &Path, name: &str, found: &mut Vec<String>) {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(file) = entry.metadata() else {
                continue;
            };
            let part = entry.file_name().to_string_lossy().replace('.', "/");
            let name = match name {
                "" => part,
                name => format!("{name}.{part}"),
            };
            if file.is_dir() {
                walk(&entry.path(), &name, found);
            } else if is_setting(&file) {
                found.push(name);
            }
        }
    }
    let mut found = Vec::new();
    walk(&root(env), "", &mut found);
    let interfaces = interfaces(tree);
    found.retain(|name| {
        relative_path(name).is_some()
            && of_interface(name).is_none_or(|(interface, _)| {
                ["all", "default"].contains(&&*interface)
                    || interfaces.iter().any(|i| i.name == interface)
            })
    });
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::tests::*;

    const FIN: &str = "net/ipv4/tcp_fin_timeout";

    /// With some settings of the kernel, which are plain files here.
    fn kernel_rig() -> Option<Rig> {
        let r = zone_rig()?;
        for (path, value) in [
            ("net/ipv4/ip_local_port_range", "32768\t60999\n"),
            ("net/ipv4/conf/default/arp_ignore", "1\n"),
            ("net/ipv4/conf/eth0.10/arp_ignore", "1\n"),
            ("net/ipv4/conf/wlan0/arp_ignore", "1\n"),
            ("net/ipv4/route/flush", ""),
            ("kernel/version", "#1 SMP\n"),
        ] {
            let path = root(&r.env).join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, value).unwrap();
        }
        for (path, mode) in [("net/ipv4/route/flush", 0o200), ("kernel/version", 0o444)] {
            let mode = fs::Permissions::from_mode(mode);
            fs::set_permissions(root(&r.env).join(path), mode).unwrap();
        }
        fs::write(r.system().place(SYSCTL), "# mine\nvm.swappiness=10\n").unwrap();
        Some(r)
    }

    fn kernel(r: &Rig, path: &str) -> String {
        fs::read_to_string(root(&r.env).join(path)).unwrap()
    }

    #[test]
    fn names_are_paths_with_dots() {
        let path = |name| relative_path(name).unwrap_or_default();
        assert_eq!(path("net.ipv4.ip_forward"), "net/ipv4/ip_forward");
        assert_eq!(path("net.ipv4.conf.eth0/10.x"), "net/ipv4/conf/eth0.10/x");
        for bad in [
            "", "net", "net/ipv4", ".net", "net.", "a..b", "a.//.b", "a.b c",
        ] {
            assert_eq!(relative_path(bad), None, "{bad}");
        }
        assert!(VALUE.matches("4096 87380 6291456") && VALUE.matches("/tmp/%e.core"));
        for bad in ["", "1 ", "1 # one", "=1", "1\\"] {
            assert!(!VALUE.matches(bad), "{bad}");
        }
    }

    #[test]
    fn settings_reach_the_kernel_and_go_back() {
        let Some(mut r) = kernel_rig() else { return };
        let before = r.file(SYSCTL);
        r.ok("set system host-name r1");
        r.ok("commit");
        assert_eq!(r.file(SYSCTL), before, "not ours yet");

        r.ok("set system sysctl parameter net.ipv4.tcp_fin_timeout");
        assert!(r.err("commit").contains("'value' must be set"));
        r.ok("set system sysctl parameter net.ipv4.tcp_fin_timeout value 30");
        r.ok("set system sysctl parameter net.ipv4.ip_local_port_range value '2000 3000'");
        assert_eq!(r.ok("commit"), "");
        assert_eq!(kernel(&r, FIN), "30");
        assert_eq!(kernel(&r, "net/ipv4/ip_local_port_range"), "2000 3000");
        let ours = "# netcli: was 32768 60999\nnet.ipv4.ip_local_port_range=2000 3000\n\
                    # netcli: was 60\nnet.ipv4.tcp_fin_timeout=30\n";
        assert_eq!(r.file(SYSCTL), format!("{before}{ours}"));

        // the value from the beginning is kept over changes and restarts
        r.ok("save");
        r.ok("set system sysctl parameter net.ipv4.tcp_fin_timeout value 20");
        r.ok("commit");
        assert_eq!(kernel(&r, FIN), "20");
        r.reboot();
        assert_eq!(kernel(&r, FIN), "30", "the saved one");
        r.ok("delete system sysctl");
        r.ok("commit-confirm 1");
        assert_eq!(kernel(&r, FIN), "60");
        assert_eq!(r.file(SYSCTL), before);
        r.expire_timer();
        assert_eq!(kernel(&r, FIN), "30");
        assert_eq!(r.file(SYSCTL), format!("{before}{ours}"));
    }

    #[test]
    fn a_failed_commit_leaves_the_kernel_as_it_was() {
        let Some(mut r) = kernel_rig() else { return };
        let before = r.file(SYSCTL);
        r.ok("set system host-name wrong");
        r.ok("set system sysctl parameter net.ipv4.tcp_fin_timeout value 30");
        r.fake.reload_fails.store(true, Ordering::SeqCst);
        assert!(r.err("commit").contains("reload failed"));
        assert_eq!(kernel(&r, FIN), "60");
        assert_eq!(r.file(SYSCTL), before);
    }

    #[test]
    fn unknown_settings_are_refused() {
        let Some(mut r) = kernel_rig() else { return };
        for (name, why) in [
            ("net.ipv4.nonsense", "does not have"),
            ("net.ipv4.conf.eth7.arp_ignore", "no interface eth7"),
            ("net.ipv4.conf.eth0.nonsense", "does not have"),
            ("net.ipv4.route.flush", "not a setting"),
            ("kernel.version", "not a setting"),
            ("net.ipv4", "not a setting"),
        ] {
            r.ok(&format!("set system sysctl parameter {name} value 1"));
            let out = r.err("commit");
            assert!(out.contains(why), "{name}: {out}");
            r.ok("discard");
        }
        r.err("set system sysctl parameter net.ipv4.conf.//.x value 1");
    }

    #[test]
    fn an_interface_may_come_later() {
        let Some(mut r) = kernel_rig() else { return };
        r.ok("set interfaces ethernet eth0 vif 20 address 10.20.0.1/24");
        r.ok("set system sysctl parameter net.ipv4.conf.eth0/20.arp_ignore value 0");
        r.ok("commit");
        let line = "# netcli: was 1\nnet.ipv4.conf.eth0/20.arp_ignore=0\n";
        assert!(r.file(SYSCTL).ends_with(line), "{}", r.file(SYSCTL));
    }

    #[test]
    fn tab_offers_the_settings_of_this_kernel() {
        let Some(mut r) = kernel_rig() else { return };
        r.ok("set interfaces ethernet eth0 vif 10");
        let out = r.session.help(&r.env, "set system sysctl parameter net.");
        assert!(out.contains("net.ipv4.tcp_fin_timeout"), "{out}");
        assert!(out.contains("net.ipv4.conf.eth0/10.arp_ignore"), "{out}");
        assert!(!out.contains("wlan0") && !out.contains("flush"), "{out}");
    }
}
