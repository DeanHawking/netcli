//! A home router: ports with other names, and what OpenWrt has set up already.
use super::*;

const HOME: &str = "
config device
	option name 'br-lan'
	option type 'bridge'
	list ports 'lan1'
	list ports 'lan2'

config interface 'lan'
	option device 'br-lan'
	option proto 'static'
	option ipaddr '192.168.1.1'
	option netmask '255.255.255.0'

config interface 'wan'
	option device 'wan'
	option proto 'dhcp'
";

const BRIDGE: [&str; 3] = [
    "set interfaces bridge br0 address 192.168.1.1/24",
    "set interfaces bridge br0 member interface lan1",
    "set interfaces bridge br0 member interface lan2",
];

/// NetCLI was just installed: there is no `config.boot`.
fn home_rig() -> Option<Rig> {
    let r = rig()?;
    fs::write(r.env.paths.uci("network"), HOME).unwrap();
    fs::remove_file(r.env.paths.boot_file()).unwrap();
    Some(r.booted())
}

#[test]
fn installing_changes_nothing() {
    let Some(mut r) = home_rig() else { return };
    assert_eq!(r.file("network"), HOME);
    let before = r.file("firewall");
    r.ok("set system host-name home");
    r.ok("commit");
    assert_eq!(r.file("network"), HOME);
    assert_eq!(r.file("firewall"), before);
}

#[test]
fn the_ports_keep_their_sections() {
    let Some(mut r) = home_rig() else { return };
    let firewall = r.file("firewall");
    r.ok("set interfaces ethernet wan address dhcp");
    r.ok("commit");
    assert_eq!(r.uci("network", "wan", "device"), "wan");
    // a bridge is taken over as a whole
    r.ok(BRIDGE[0]);
    r.ok(BRIDGE[1]);
    assert!(r.err("commit").contains("shares bridge 'br-lan' with lan2"));
    r.ok(BRIDGE[2]);
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "device"), "br0");
    assert_eq!(r.uci("network", "netcli_br0", "ports"), "lan1 lan2");
    assert!(!r.file("network").contains("br-lan"));
    // OpenWrt's firewall and DHCP server refer to `lan` and `wan`
    assert_eq!(r.file("firewall"), firewall);
}

#[test]
fn new_sections_do_not_take_the_names_of_openwrt() {
    let Some(mut r) = home_rig() else { return };
    let pppoe = HOME.replace("'dhcp'", "'pppoe'\n\toption username 'a'");
    fs::write(r.env.paths.uci("network"), pppoe).unwrap();
    for line in [
        "set interfaces ethernet wan vif 7",
        "set interfaces pppoe pppoe0 source-interface wan",
        "set interfaces pppoe pppoe0 authentication username me",
        "set interfaces pppoe pppoe0 authentication password secret",
        "commit",
    ] {
        r.ok(line);
    }
    assert_eq!(r.uci("network", "wan", "proto"), "pppoe");
    assert_eq!(r.uci("network", "wan", "username"), "me");
    assert_eq!(r.uci("network", "port_wan", "device"), "wan");
    assert_eq!(r.uci("network", "port_wan_7", "device"), "wan.7");
    r.ok("delete interfaces ethernet wan vif 7");
    r.ok("commit");
    assert_eq!(r.uci("network", "port_wan_7", "device"), "");
}

#[test]
fn protocols_that_are_not_installed_are_refused() {
    let Some(mut r) = home_rig() else { return };
    let script = r.env.paths.root.join("lib/netifd/proto/wireguard.sh");
    fs::remove_file(&script).unwrap();
    r.ok("set interfaces wireguard wg0 address 10.9.0.1/24");
    assert!(r
        .err("commit")
        .contains("apk add wireguard-tools && reboot"));
    fs::write(script, "").unwrap();
    assert!(!r.err("commit").contains("apk add"));
}
