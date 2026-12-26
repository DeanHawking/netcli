//! IPv6 addresses, prefix delegation, router advertisements and DHCPv6.
use crate::apply::tests::*;

const ISP: [&str; 4] = [
    "set interfaces ethernet eth1 address dhcpv6",
    "set interfaces ethernet eth1 dhcpv6-options pd 0 length 56",
    "set interfaces ethernet eth1 dhcpv6-options pd 0 interface eth0 address 1",
    "set interfaces ethernet eth1 dhcpv6-options pd 0 interface eth0 sla-id 10",
];

#[test]
fn ipv6_is_openwrts_until_the_tree_has_some() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    assert!(!r.file("network").contains("netcli6"));
    assert_eq!(r.uci("network", "lan", "ip6assign"), "60");
    for line in ISP {
        r.ok(line);
    }
    r.ok("commit");
    assert_eq!(r.uci("network", "wan6", "reqprefix"), "56");
    assert_eq!(r.uci("network", "wan6", "reqaddress"), "try");
    assert_eq!(r.uci("network", "lan", "ip6assign"), "64");
    assert_eq!(r.uci("network", "lan", "ip6hint"), "a");
    assert_eq!(r.uci("network", "lan", "ip6ifaceid"), "::1");
    assert_eq!(r.uci("network", "lan", "ip6class"), "wan6");

    // from here on the tree decides
    r.ok("delete interfaces ethernet eth1 address dhcpv6");
    r.ok("delete interfaces ethernet eth1 dhcpv6-options");
    r.ok("commit");
    assert_eq!(r.uci("network", "wan6", "disabled"), "1");
    assert_eq!(r.uci("network", "lan", "ip6assign"), "");
    r.ok("rollback 1");
    r.ok("commit");
    assert_eq!(r.uci("network", "wan6", "disabled"), "");
}

#[test]
fn ipv6_services() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "delete interfaces ethernet eth1 dhcpv6-options",
        "delete service router-advert",
        "set interfaces ethernet eth0 address 2001:db8:1::1/64",
        "set interfaces ethernet eth2 address 2001:db8:2::1/64",
        "set service router-advert interface eth2 prefix ::/64",
        "set service router-advert interface eth0 prefix ::/64 no-autonomous-flag",
        "set service router-advert interface eth0 managed-flag",
        "set service router-advert interface eth0 interval max 60",
        "set service router-advert interface eth0 name-server 2001:db8:1::1",
        "edit service dhcpv6-server shared-network-name LAN subnet 2001:db8:1::/64",
        "set option domain-search lan",
        "set static-mapping pc duid 00:03:00:01:52:54:00:00:02:02",
        "set static-mapping pc ipv6-address 2001:db8:1::50",
        "top",
        "set protocols static route6 2001:db8:9::/48 next-hop 2001:db8:2::9",
        "set protocols static route6 ::/0 next-hop fe80::1 interface eth1",
        "set protocols static route6 fd00::/8 blackhole",
        "set system name-server 2606:4700:4700::1111",
        "set firewall ipv6 name WAN-LOCAL-6 rule 20 action accept",
        "set firewall ipv6 name WAN-LOCAL-6 rule 20 protocol tcp",
        "set firewall ipv6 name WAN-LOCAL-6 rule 20 source address 2001:db8:5::/48",
        "set firewall ipv6 name WAN-LOCAL-6 rule 20 destination port 22",
        "delete firewall zone WAN from LAN firewall ipv6-name",
    ] {
        r.ok(line);
    }
    let out = r.ok("commit");
    assert!(
        out.contains("zone WAN from LAN has no 'ipv6-name'"),
        "{out}"
    );
    assert_eq!(r.uci("network", "lan", "ip6addr"), "2001:db8:1::1/64");
    assert_eq!(r.uci("network", "lan", "ipaddr"), "192.168.1.1/24");
    assert_eq!(r.uci("network", "netcli_route2", "interface"), "wan");
    assert_eq!(r.uci("network", "netcli_route1", "interface"), "eth2");
    let lan = |r: &Rig, o: &str| r.uci("dhcp", "lan", o);
    assert_eq!(lan(&r, "ra"), "server");
    assert_eq!(lan(&r, "ra_flags"), "managed-config");
    assert_eq!(lan(&r, "ra_slaac"), "0");
    assert_eq!(lan(&r, "ra_maxinterval"), "60");
    assert_eq!(lan(&r, "dhcpv6"), "server");
    assert_eq!(lan(&r, "dhcpv4"), "server");
    assert_eq!(r.uci("dhcp", "netcli_eth2", "dhcpv4"), "disabled");
    assert_eq!(r.uci("dhcp", "netcli_host6_1", "hostid"), "50");
    assert_eq!(
        r.uci("dhcp", "netcli_host6_1", "duid"),
        "00030001525400000202"
    );

    let pd = "set service dhcpv6-server shared-network-name LAN subnet 2001:db8:1::/64";
    r.ok(&format!(
        "{pd} static-mapping tv duid 00:03:00:01:52:54:00:00:02:03"
    ));
    r.ok(&format!(
        "{pd} static-mapping tv ipv6-address 2001:db8:1:0::50"
    ));
    assert!(r.err("commit").contains("is used twice"));
    r.ok("discard");
    r.ok("set service router-advert interface eth0 interval min 50");
    assert!(r.err("commit").contains("3/4"));
    r.ok("discard");

    r.ok("delete service router-advert");
    r.ok("delete service dhcpv6-server");
    r.ok("commit");
    assert_eq!(lan(&r, "ra"), "disabled");
    assert_eq!(lan(&r, "dhcpv6"), "disabled");
    assert_eq!(lan(&r, "dhcpv4"), "server");
}

/// `eth2_6` is the section of VLAN 6.
#[test]
fn a_dhcpv6_client_beside_vlan_6() {
    let Some(mut r) = zone_rig() else { return };
    r.ok("set interfaces ethernet eth2 address dhcpv6");
    r.ok("set interfaces ethernet eth2 vif 6 address 10.6.0.1/24");
    r.ok("commit");
    assert_eq!(r.uci("network", "eth2_6", "proto"), "static");
    assert_eq!(r.uci("network", "eth2_ipv6", "proto"), "dhcpv6");
    r.ok("delete interfaces ethernet eth2 address");
    r.ok("commit");
    assert_eq!(r.uci("network", "eth2_6", "ipaddr"), "10.6.0.1/24");
    assert_eq!(r.uci("network", "eth2_ipv6", "proto"), "");
}

/// The client's section had another name up to 0.2.10.
#[test]
fn a_dhcpv6_client_of_an_older_version() {
    let Some(mut r) = zone_rig() else { return };
    let old = "\nconfig interface 'eth2_6'\n\toption netcli '1'\n\toption proto 'dhcpv6'\n\
               \toption device 'eth2'\n";
    fs::write(r.env.paths.uci("network"), r.file("network") + old).unwrap();
    r.ok("set interfaces ethernet eth2 address dhcpv6");
    r.ok("commit");
    assert_eq!(r.uci("network", "eth2_6", "proto"), "");
    assert_eq!(r.uci("network", "eth2_ipv6", "device"), "eth2");
}

#[test]
fn a_dhcpv6_client_that_stays_is_mentioned() {
    let Some(mut r) = zone_rig() else { return };
    let why = "eth1 still gets an IPv6 address, because 'dhcpv6-options pd'";
    r.ok("delete interfaces ethernet eth1 address dhcpv6");
    assert!(r.ok("commit").contains(why));
    r.ok("set system host-name other");
    assert!(!r.ok("commit").contains(why), "only once");
    r.ok("set interfaces ethernet eth1 address dhcpv6");
    r.ok("commit");
    r.ok("delete interfaces ethernet eth1 address dhcpv6");
    r.ok("delete interfaces ethernet eth1 dhcpv6-options");
    assert!(!r.ok("commit").contains("still gets"));
    assert_eq!(r.uci("network", "wan6", "disabled"), "1");
}

#[test]
fn ipv6_over_pppoe() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "delete interfaces ethernet eth1 address",
        "delete interfaces ethernet eth1 dhcpv6-options",
        "set interfaces pppoe pppoe0 source-interface eth1",
        "set interfaces pppoe pppoe0 authentication username u",
        "set interfaces pppoe pppoe0 authentication password p",
        "set interfaces pppoe pppoe0 dhcpv6-options pd 0 interface eth0 sla-id 1",
    ] {
        r.ok(line);
    }
    assert!(r
        .err("commit")
        .contains("prefix of length 64 has no network"));
    r.ok("set interfaces pppoe pppoe0 dhcpv6-options pd 0 length 60");
    r.ok("commit");
    assert_eq!(r.uci("network", "pppoe0", "ipv6"), "1");
    assert_eq!(r.uci("network", "pppoe0_ipv6", "device"), "@pppoe0");
    assert_eq!(r.uci("network", "pppoe0_ipv6", "reqaddress"), "none");
    assert_eq!(r.uci("network", "lan", "ip6class"), "pppoe0_ipv6");
    assert_eq!(r.uci("network", "lan", "ip6ifaceid"), "eui64");
    assert_eq!(r.uci("network", "wan6", "disabled"), "1");
    r.ok("delete interfaces pppoe");
    r.ok("commit");
    assert!(!r.file("network").contains("pppoe0"));
}
