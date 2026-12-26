//! Ports, VLANs, bridges, PPPoE and WireGuard.
mod ipv6;

use crate::apply::tests::*;

#[test]
fn a_deleted_port_is_shut_down_and_can_come_back() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("delete interfaces ethernet eth0");
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "proto"), "none");
    assert_eq!(r.lan(), "");
    r.ok(NEW_LAN);
    r.ok("commit");
    assert_eq!(
        r.lan(),
        "10.0.0.1/24",
        "still 'lan', the firewall zone needs it"
    );
    assert_eq!(r.uci("network", "lan", "proto"), "static");
}

#[test]
fn ports_used_in_ways_netcli_cannot_express_are_refused() {
    for (network, why) in [
        (
            NETWORK.replace(
                "list ports 'eth0'",
                "list ports 'eth0'\n\tlist ports 'eth3'",
            ),
            "bridge 'br-lan'",
        ),
        (
            NETWORK.replace("option proto 'dhcp'\n", "option proto 'pppoe'\n"),
            "protocol 'pppoe'",
        ),
        (
            format!("{NETWORK}\nconfig interface 'guest'\n\toption device 'br-lan.10'\n"),
            "VLANs",
        ),
    ] {
        let Some(r) = rig() else { return };
        fs::write(r.env.paths.uci("network"), &network).unwrap();
        let e = r.system().boot().unwrap_err();
        assert!(e.contains(why), "{e}");
        assert_eq!(r.file("network"), network);
    }
}

#[test]
fn a_port_keeps_its_section_when_it_moves_into_a_bridge_and_back() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok("set interfaces bridge br0 address 192.168.1.1/24");
    r.ok("set interfaces bridge br0 member interface eth0");
    r.ok("set interfaces bridge br0 member interface eth1");
    assert!(r
        .err("commit")
        .contains("member interface eth1] it has an 'address'"));
    r.ok("delete interfaces ethernet eth1");
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "device"), "br0");
    assert_eq!(r.uci("network", "lan", "ip6assign"), "60");
    assert_eq!(r.uci("network", "netcli_br0", "ports"), "eth0 eth1");
    // nothing else configures the members
    assert_eq!(r.uci("network", "wan", "disabled"), "1");
    assert_eq!(r.uci("network", "wan6", "disabled"), "1");
    assert!(!r.file("network").contains("config interface 'eth"));

    r.ok("delete interfaces bridge br0");
    r.ok("set interfaces ethernet eth0 address 192.168.1.1/24");
    r.ok("set interfaces ethernet eth1 address dhcp");
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "device"), "eth0");
    assert_eq!(r.uci("network", "wan", "proto"), "dhcp");
    assert_eq!(r.uci("network", "wan", "disabled"), "");
    assert_eq!(r.uci("network", "wan6", "disabled"), "");
    assert!(!r.file("network").contains("bridge"));
}

#[test]
fn vlans_on_a_port() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "set interfaces ethernet eth0 vif 10 address 192.168.10.1/24",
        "set interfaces ethernet eth0 vif 10 mtu 1400",
        "set interfaces ethernet eth0 vif 20 address dhcp",
        "set firewall zone GUEST interface eth0.10",
        "set service dhcp-server shared-network-name G subnet 192.168.10.0/24 \
         range 0 start 192.168.10.100",
        "set service dhcp-server shared-network-name G subnet 192.168.10.0/24 \
         range 0 stop 192.168.10.199",
        "set protocols static route 10.0.0.0/8 next-hop 192.168.10.2",
    ] {
        r.ok(line);
    }
    let warning = r.ok("commit");
    assert!(
        warning.contains("eth0.20 is in no firewall zone") && !warning.contains("eth0.10 is in no")
    );
    assert_eq!(r.uci("network", "eth0_10", "device"), "eth0.10");
    assert_eq!(r.uci("network", "netcli_eth0_10", "vid"), "10");
    assert_eq!(r.uci("network", "eth0_20", "proto"), "dhcp");
    assert_eq!(r.uci("network", "netcli_route1", "interface"), "eth0_10");
    assert_eq!(r.uci("dhcp", "netcli_eth0_10", "interface"), "eth0_10");
    assert_eq!(r.uci("firewall", "netcli_zone1", "device"), "eth0.10");
    // VLANs go down with their port
    r.ok("set interfaces ethernet eth0 disable");
    r.ok("delete interfaces ethernet eth0 vif 20");
    r.ok("commit");
    assert_eq!(r.uci("network", "eth0_10", "disabled"), "1");
    assert!(!r.file("network").contains("eth0_20"));
}

#[test]
fn a_vlan_aware_bridge() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        DEL_LAN,
        "delete interfaces ethernet eth1 dhcpv6-options pd 0 interface",
        "delete service router-advert",
        "delete firewall zone LAN interface",
        "set firewall zone LAN interface br0",
        "set firewall zone GUEST interface br0.10",
        "edit interfaces bridge br0",
        "set address 192.168.1.1/24",
        "set enable-vlan",
        "set vif 10 address 192.168.10.1/24",
        "set member interface eth0 native-vlan 1",
        "set member interface eth0 allowed-vlan 10-11",
        "set member interface eth2 native-vlan 10",
        "top",
    ] {
        r.ok(line);
    }
    r.ok("commit");
    assert_eq!(r.uci("network", "netcli_br0", "vlan_filtering"), "1");
    let ports = |vlan: u32| r.uci("network", &format!("netcli_br0_vlan{vlan}"), "ports");
    assert_eq!(ports(1), "eth0:u*");
    assert_eq!(ports(10), "eth0:t eth2:u*");
    assert_eq!(ports(11), "eth0:t");
    // netifd has no other way to put the bridge itself into VLAN 1
    assert_eq!(r.uci("network", "lan", "device"), "br0.1");
    assert_eq!(r.uci("firewall", "netcli_zone2", "device"), "br0.1");
    assert_eq!(r.uci("dhcp", "lan", "limit"), "150");
}

#[test]
fn impossible_bridges_are_refused() {
    let Some(mut r) = zone_rig() else { return };
    for (lines, why) in [
        (vec!["br0 vif 5"], "needs 'enable-vlan'"),
        (
            vec!["br0 enable-vlan", "br0 vif 1"],
            "VLAN 1 is the bridge itself",
        ),
        (vec!["br0 member interface eth0"], "it has an 'address'"),
        (
            vec!["br0 member interface eth2 native-vlan 5"],
            "need 'enable-vlan'",
        ),
        (vec!["br0 member interface eth2.7"], "not configured"),
        (
            vec!["br0 member interface eth2", "br1 member interface eth2"],
            "already is a member of br0",
        ),
        (
            vec![
                "br0 enable-vlan",
                "br0 member interface eth2 allowed-vlan 1-4094",
            ],
            "more than 256",
        ),
    ] {
        for line in lines {
            r.ok(&format!("set interfaces bridge {line}"));
        }
        let out = r.err("commit");
        assert!(out.contains(why), "{out}");
        r.ok("discard");
    }
}

/// Routers with a switch come with all its ports in `br-lan`.
#[test]
fn a_stock_bridge_with_several_ports_can_be_replaced_as_a_whole() {
    let Some(r) = rig() else { return };
    let network = NETWORK.replace(
        "list ports 'eth0'",
        "list ports 'eth0'\n\tlist ports 'eth2'",
    );
    fs::write(r.env.paths.uci("network"), &network).unwrap();
    fs::write(r.env.paths.boot_file(), "").unwrap();
    let mut r = r.booted();
    r.ok("set interfaces ethernet eth2 address 10.0.0.1/24");
    assert!(r.err("commit").contains("shares bridge 'br-lan' with eth0"));
    r.ok("discard");
    r.ok("set interfaces bridge br0 address 192.168.1.1/24");
    r.ok("set interfaces bridge br0 member interface eth0");
    r.ok("set interfaces bridge br0 member interface eth2");
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "device"), "br0");
    assert!(!r.file("network").contains("br-lan"));
}

#[test]
fn lan_and_wan_change_places() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "delete interfaces ethernet eth0",
        "delete interfaces ethernet eth1",
        "set interfaces ethernet eth0 description WAN",
        "set interfaces ethernet eth0 address dhcp",
        "set interfaces ethernet eth0 address dhcpv6",
        "set interfaces ethernet eth0 dhcpv6-options pd 0 length 56",
        "set interfaces ethernet eth0 dhcpv6-options pd 0 interface eth1 sla-id 0",
        "set interfaces ethernet eth0 dhcpv6-options pd 0 interface eth1 address 1",
        "set interfaces ethernet eth1 description LAN",
        "set interfaces ethernet eth1 address 192.168.1.1/24",
        "delete firewall zone LAN interface",
        "delete firewall zone WAN interface",
        "set firewall zone LAN interface eth1",
        "set firewall zone WAN interface eth0",
        "set nat source rule 100 outbound-interface name eth0",
        "delete service router-advert",
        "set service router-advert interface eth1 prefix ::/64",
    ] {
        r.ok(line);
    }
    r.ok("commit");
    assert_eq!(r.uci("network", "lan", "proto"), "dhcp");
    assert_eq!(r.uci("network", "wan", "ipaddr"), "192.168.1.1/24");
    assert_eq!(r.uci("dhcp", "wan", "ignore"), "");
    assert_eq!(r.uci("dhcp", "wan", "dhcpv4"), "server");
    assert_eq!(r.uci("dhcp", "wan", "ra"), "server");
    assert_eq!(r.uci("dhcp", "lan", "dhcpv4"), "disabled");
    assert_eq!(r.uci("firewall", "netcli_snat100", "device"), "eth0");
}

#[test]
fn pppoe_beside_the_port_it_uses() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "delete interfaces ethernet eth1 address",
        "set interfaces pppoe pppoe0 authentication username me@isp",
        "set interfaces pppoe pppoe0 authentication password \"it's a\\ b\"",
        "set interfaces pppoe pppoe0 ip adjust-mss clamp-mss-to-pmtu",
        "delete firewall zone WAN interface",
        "set firewall zone WAN interface pppoe0",
        "set nat source rule 100 outbound-interface name pppoe0",
    ] {
        r.ok(line);
    }
    assert!(r.err("commit").contains("'source-interface' must be set"));
    r.ok("set interfaces pppoe pppoe0 source-interface eth1.7");
    assert!(r.err("commit").contains("eth1.7 is not configured"));
    r.ok("set interfaces ethernet eth1 vif 7");
    r.ok("commit");
    let get = |r: &Rig, option: &str| r.uci("network", "pppoe0", option);
    assert_eq!(get(&r, "device"), "eth1.7");
    assert_eq!(get(&r, "password"), "it's a\\ b");
    assert_eq!(get(&r, "mtu"), "", "netifd would give it to the port, too");
    assert_eq!(get(&r, "metric"), "1");
    assert_eq!(r.uci("network", "wan", "proto"), "none");
    assert_eq!(r.uci("firewall", "netcli_zone2", "mtu_fix"), "1");
    assert_eq!(r.uci("firewall", "netcli_snat100", "device"), "pppoe0");
    // nothing left to do
    r.ok("set system host-name again");
    r.log();
    r.ok("commit");
    assert_eq!(r.log(), ["system reload", "dnsmasq reload"]);

    r.ok("set interfaces pppoe pppoe0 mtu 1480");
    r.ok("commit");
    assert_eq!(get(&r, "mtu"), "1480");
    assert_eq!(r.uci("network", "netcli_eth1_7", "name"), "eth1.7");
    assert_eq!(r.uci("network", "netcli_eth1_7", "mtu"), "");
    r.ok("delete interfaces pppoe pppoe0 mtu");
    r.ok("commit");
    assert!(!r.file("network").contains("netcli_eth1_7"));

    r.ok("set interfaces bridge br0 member interface eth1.7");
    assert!(r.err("commit").contains("source-interface of pppoe0"));
    r.ok("delete interfaces bridge");
    r.ok("rollback 4");
    r.ok("commit");
    assert!(!r.file("network").contains("pppoe"));
    assert_eq!(r.uci("network", "wan", "proto"), "dhcp");
}

#[test]
fn an_existing_pppoe_section_is_taken_over() {
    let Some(r) = rig() else { return };
    let network = NETWORK.replace(
        "option device 'eth1'\n\toption proto 'dhcp'\n",
        "option device 'eth1'\n\toption proto 'pppoe'\n\toption keepalive '3 9'\n",
    );
    assert_ne!(network, NETWORK);
    fs::write(r.env.paths.uci("network"), &network).unwrap();
    fs::write(r.env.paths.boot_file(), "").unwrap();
    let mut r = r.booted();
    r.ok("set interfaces ethernet eth1 mtu 1500");
    r.ok("set interfaces pppoe pppoe0 source-interface eth1");
    r.ok("set interfaces pppoe pppoe0 authentication username u");
    r.ok("set interfaces pppoe pppoe0 authentication password p");
    r.ok("commit");
    assert_eq!(r.uci("network", "wan", "username"), "u");
    assert_eq!(r.uci("network", "wan", "keepalive"), "3 9");
    assert_eq!(r.uci("network", "eth1", "proto"), "none");
    r.ok("delete interfaces pppoe");
    r.ok("commit");
    assert_eq!(r.uci("network", "wan", "username"), "");
    assert_eq!(r.uci("network", "wan", "proto"), "none");
}

#[test]
fn wireguard_tunnel() {
    let Some(mut r) = zone_rig() else { return };
    let key = |c: &str| format!("{}=", c.repeat(43));
    r.ok("set interfaces wireguard wg0 address 10.9.0.1/24");
    r.ok("set interfaces wireguard wg0 address fd09::1/64");
    r.ok("set interfaces wireguard wg0 port 51820");
    assert!(r.err("commit").contains("'private-key' must be set"));
    r.ok(&format!(
        "set interfaces wireguard wg0 private-key {}",
        key("a")
    ));
    let peer = "set interfaces wireguard wg0 peer phone";
    r.ok(&format!("{peer} public-key {}", key("b")));
    assert!(r.err("commit").contains("'allowed-ips' must be set"));
    r.ok(&format!("{peer} allowed-ips 10.9.0.2/32"));
    r.ok(&format!("{peer} address 203.0.113.9"));
    assert!(r.err("commit").contains("'address' needs 'port'"));
    r.ok(&format!("{peer} port 51820"));
    r.ok("set protocols static route 10.10.0.0/16 interface wg0");
    r.ok("set firewall zone LAN interface wg0");
    r.ok("commit");
    assert_eq!(
        r.uci("network", "wg0", "addresses"),
        "10.9.0.1/24 fd09::1/64"
    );
    assert_eq!(r.uci("network", "wg0", "ip6addr"), "");
    assert_eq!(
        r.uci("network", "netcli_wg0_peer1", "endpoint_host"),
        "203.0.113.9"
    );
    assert!(r
        .file("network")
        .contains("config wireguard_wg0 'netcli_wg0_peer1'"));
    assert_eq!(r.uci("network", "netcli_route1", "interface"), "wg0");
    assert_eq!(r.uci("firewall", "netcli_zone1", "device"), "eth0 wg0");

    r.ok(&format!("{peer} allowed-ips 10.10.0.0/16"));
    r.log();
    r.ok("commit");
    assert_eq!(
        r.log(),
        ["network reload", "ubus call network.interface.wg0 renew"]
    );

    r.ok("delete protocols");
    r.ok("delete firewall zone LAN interface wg0");
    r.ok("delete interfaces wireguard");
    r.ok("commit");
    assert!(!r.file("network").contains("wg0"));
}
