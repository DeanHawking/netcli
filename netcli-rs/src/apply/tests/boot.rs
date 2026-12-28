//! What happens at boot, and the default configuration.
use super::*;
use crate::config::text;

#[test]
fn boot_takes_over_the_stock_sections_and_keeps_their_names() {
    let Some(r) = rig() else { return };
    r.system().boot().unwrap();
    assert_eq!(r.uci("network", "lan", "device"), "eth0");
    assert_eq!(r.lan(), "192.168.1.1/24");
    assert_eq!(r.uci("network", "lan", "netmask"), "");
    assert_eq!(r.uci("network", "lan", "ip6assign"), "60", "not ours");
    assert_eq!(r.uci("network", "wan", "proto"), "dhcp");
    assert_eq!(r.uci("network", "wan6", "proto"), "dhcpv6");
    assert!(!r.file("network").contains("br-lan"));
    assert_eq!(
        r.log(),
        Vec::<String>::new(),
        "nothing is running yet to be reloaded"
    );
    // once more changes nothing
    let before = r.file("network");
    r.system().boot().unwrap();
    assert_eq!(r.file("network"), before);
}

#[test]
fn comments_survive_a_reboot_and_change_nothing_else() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    let before = r.file("network");
    r.ok("comment interfaces 'ports of the router'");
    r.log();
    r.ok("commit");
    assert!(r.log().iter().all(|l| !l.contains("reload")));
    assert_eq!(r.file("network"), before);
    r.ok("save");
    r.reboot();
    let shown = r.ok("show");
    assert!(
        shown.contains(" /* ports of the router */\n interfaces {"),
        "{shown}"
    );
}

#[test]
fn only_saved_commits_survive_a_reboot() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name r1");
    r.ok("commit");
    r.ok("save");
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    r.ok("commit");
    assert!(r.ok("exit").contains("not saved"));
    r.log();
    r.reboot();
    assert_eq!(r.lan(), "192.168.1.1/24");
    assert_eq!(r.uci("system", "@system[0]", "hostname"), "r1");
    assert_eq!(r.ok("exit"), "");
}

/// Without a saved configuration the files of OpenWrt come back.
#[test]
fn a_first_commit_without_save_ends_at_a_reboot() {
    let Some(mut r) = rig() else { return };
    fs::remove_file(r.env.paths.boot_file()).unwrap();
    let files = |r: &Rig| -> Vec<_> {
        let names = r.system().file_names().map(|n| r.system().place(n));
        names.map(|p| fs::read(p).unwrap_or_default()).collect()
    };
    let copies = |r: &Rig| fs::read_dir(r.env.paths.original()).map_or(0, |d| d.count());
    let before = files(&r);
    r.ok("configure");

    r.ok("import configuration");
    r.ok("commit");
    r.ok("set system host-name other");
    r.ok("commit");
    assert_ne!(files(&r), before);
    r.reboot();
    assert_eq!(files(&r), before);
    assert!(r.system().running().unwrap().is_empty());
    assert_eq!(copies(&r), 0);

    // power is lost before `confirm`
    r.ok("import configuration");
    r.ok("commit-confirm 5");
    r.reboot();
    assert_eq!(files(&r), before);

    // undone while the router runs: later changes by others stay
    r.ok("import configuration");
    r.ok("commit-confirm 5");
    r.expire_timer();
    assert_eq!(files(&r), before);
    assert_eq!(copies(&r), 0);
    let changed = r.file("network") + "\nconfig route\n\toption target '10.0.0.0/8'\n";
    fs::write(r.env.paths.uci("network"), &changed).unwrap();
    r.reboot();
    assert_eq!(r.file("network"), changed);

    r.ok("import configuration");
    r.ok("commit");
    r.ok("save");
    assert_eq!(copies(&r), 0);
    let committed = files(&r);
    r.reboot();
    assert_eq!(files(&r), committed);
}

/// Nor may a commit that fails leave copies behind.
#[test]
fn a_failed_first_commit_keeps_no_copies() {
    let Some(mut r) = rig() else { return };
    fs::remove_file(r.env.paths.boot_file()).unwrap();
    r.ok("configure");
    r.ok("import configuration");
    r.fake.reload_fails.store(true, Ordering::SeqCst);
    r.err("commit");
    let left = fs::read_dir(r.env.paths.original()).map_or(0, |d| d.count());
    assert_eq!(left, 0);
}

#[test]
fn a_broken_boot_file_falls_back_to_the_previous_one() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name r1");
    r.ok("commit");
    r.ok("save");
    let boot = r.env.paths.boot_file();
    fs::write(&boot, "junk\n").unwrap();
    r.reboot();
    assert_eq!(r.uci("system", "@system[0]", "hostname"), "OpenWrt");
    // a repair does not replace the good previous version by the junk
    r.ok("save");
    assert!(r.ok("compare").starts_with("No changes"));
    assert!(fs::read_to_string(file::beside(&boot, ".prev"))
        .unwrap()
        .contains("eth0"));

    fs::write(&boot, "junk\n").unwrap();
    fs::write(file::beside(&boot, ".prev"), "junk\n").unwrap();
    fs::remove_dir_all(&r.env.paths.run).unwrap();
    let before = r.file("network");
    assert!(r.system().boot().is_err());
    assert_eq!(r.file("network"), before);
}

#[test]
fn no_commit_before_the_saved_configuration_is_applied() {
    let Some(mut r) = rig() else { return };
    fs::write(r.env.paths.uptime(), "17.05 9.50\n").unwrap();
    r.ok("configure");
    r.ok("set system host-name early");
    assert!(r.err("commit").contains("still starting"));
    r.system().boot().unwrap();
    r.ok("commit");
    r.reboot();
    fs::remove_file(r.env.paths.booted()).unwrap();
    fs::write(r.env.paths.uptime(), "300.00 9.50\n").unwrap();
    r.ok("set system host-name late");
    r.ok("commit");
}

#[test]
fn default_configuration_is_canonical_and_complete() {
    let tree = text::from_text(REGISTRY.parts.tree, DEFAULT).unwrap();
    assert_eq!(text::to_text(REGISTRY.parts.tree, &tree), DEFAULT);
    let Some(mut r) = default_rig() else { return };
    assert_eq!(r.uci("firewall", "netcli_snat100", "device"), "eth1");
    assert_eq!(r.uci("dhcp", "lan", "start"), "100");
    assert_eq!(r.uci("dhcp", "lan", "leasetime"), "86400");
    let file = r.file("firewall");
    assert_eq!(file.matches("option enabled 'off'").count(), 2, "{file}");
    // only the LAN gets in and through
    assert_eq!(
        rules(&r),
        [
            "any router input 10: ACCEPT",
            "any router input default: DROP",
            "any any forward 10: ACCEPT",
            "any any forward default: DROP",
            "any router input 10: ACCEPT",
            "any router - ipv6-icmp: ACCEPT",
            "any router - ipv6-dhcp: ACCEPT",
            "any router input default: DROP",
            "any any forward 10: ACCEPT",
            "any any forward default: DROP",
        ]
    );
    for rule in ["1", "3", "5", "9"] {
        assert_eq!(
            r.uci("firewall", &format!("netcli_rule{rule}"), "device"),
            "eth0"
        );
    }
    // nothing changes when it is applied again
    let before: Vec<String> = REGISTRY
        .parts
        .packages
        .iter()
        .map(|p| r.file(p.name))
        .collect();
    r.reboot();
    let after: Vec<String> = REGISTRY
        .parts
        .packages
        .iter()
        .map(|p| r.file(p.name))
        .collect();
    assert_eq!(before, after);
}

/// `load /rom/etc/netcli/config.boot` on a router with other settings.
#[test]
fn the_default_configuration_keeps_ntp_and_ipv6() {
    let Some(mut r) = zone_rig() else { return };
    let file = r.dir.join("default");
    fs::write(&file, swapped(DEFAULT)).unwrap();
    r.ok(&format!("load {}", file.display()));
    r.ok("commit");
    assert_ne!(r.uci("system", "ntp", "enabled"), "0");
    assert_eq!(r.uci("network", "wan6", "disabled"), "");
    assert_eq!(r.uci("dhcp", "lan", "ra"), "server");
}

#[test]
fn a_new_lan_interface_needs_one_line_in_the_firewall() {
    let Some(mut r) = default_rig() else { return };
    r.ok("set interfaces ethernet eth0 vif 10 address 10.0.10.1/24");
    let line = "firewall group interface-group LAN interface eth0.10";
    let out = r.ok("commit");
    assert!(out.contains(&format!("eth0.10 is closed: no rule of 'firewall ipv4 forward filter' accepts traffic from it: set '{line}'")), "{out}");
    assert_eq!(out.lines().count(), 1, "{out}");
    r.ok(&format!("set {line}"));
    assert_eq!(r.ok("commit"), "");
    // SSH and DHCP are looked at in these chains, too
    r.ok("delete firewall ipv4 input filter rule 10");
    let out = r.ok("commit");
    assert!(
        out.contains("SSH is closed") && out.contains("refuses DHCP"),
        "{out}"
    );
}

#[test]
fn a_configuration_with_zones() {
    let Some(mut r) = zone_rig() else { return };
    assert_eq!(r.uci("firewall", "netcli_zone1", "name"), "LAN");
    assert_eq!(r.uci("firewall", "netcli_zone1", "device"), "eth0");
    assert_eq!(r.uci("firewall", "netcli_zone2", "input"), "DROP");
    assert_eq!(r.uci("firewall", "netcli_snat100", "device"), "eth1");
    assert_eq!(r.uci("dhcp", "lan", "start"), "100");
    assert_eq!(r.uci("dhcp", "lan", "limit"), "150");
    assert_eq!(
        r.uci("dhcp", "lan", "dhcp_option"),
        "3,192.168.1.1 6,192.168.1.1"
    );
    let file = r.file("firewall");
    assert_eq!(file.matches("option enabled 'off'").count(), 2, "{file}");
    assert!(file.contains("firewall.user"), "includes are not ours");
    assert_eq!(
        rules(&r),
        [
            "LOCAL LAN ALLOW-ALL default: ACCEPT",
            "LOCAL LAN ALLOW-ALL-6 default: ACCEPT",
            "WAN LAN - default: DROP",
            "WAN LAN - default: DROP",
            "LAN LOCAL ALLOW-ALL default: ACCEPT",
            "LAN LOCAL ALLOW-ALL-6 default: ACCEPT",
            "WAN LOCAL WAN-LOCAL 10: ACCEPT",
            "WAN LOCAL WAN-LOCAL default: DROP",
            "WAN LOCAL WAN-LOCAL-6 10: ACCEPT",
            "WAN LOCAL - ipv6-icmp: ACCEPT",
            "WAN LOCAL - ipv6-dhcp: ACCEPT",
            "WAN LOCAL WAN-LOCAL-6 default: DROP",
            "LAN WAN ALLOW-ALL default: ACCEPT",
            "LAN WAN ALLOW-ALL-6 default: ACCEPT",
            "LOCAL WAN ALLOW-ALL default: ACCEPT",
            "LOCAL WAN ALLOW-ALL-6 default: ACCEPT",
        ]
    );
    // nothing changes when it is applied again
    let before: Vec<String> = REGISTRY
        .parts
        .packages
        .iter()
        .map(|p| r.file(p.name))
        .collect();
    r.reboot();
    let after: Vec<String> = REGISTRY
        .parts
        .packages
        .iter()
        .map(|p| r.file(p.name))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn the_default_configuration_has_the_wan_on_the_first_port() {
    let Some(r) = rig() else { return };
    let network = NETWORK.replace("eth0", "eth-").replace("eth1", "eth0");
    fs::write(r.env.paths.uci("network"), network.replace("eth-", "eth1")).unwrap();
    fs::write(r.env.paths.boot_file(), DEFAULT).unwrap();
    let r = r.booted();
    assert_eq!(r.uci("network", "wan", "device"), "eth0");
    assert_eq!(r.uci("network", "wan", "proto"), "dhcp");
    assert_eq!(r.uci("network", "lan", "device"), "eth1");
    assert_eq!(r.uci("network", "lan", "ipaddr"), "192.168.1.1/24");
    assert_eq!(r.uci("dhcp", "lan", "dhcpv4"), "server");
    assert_eq!(r.uci("firewall", "netcli_snat100", "device"), "eth0");
}
