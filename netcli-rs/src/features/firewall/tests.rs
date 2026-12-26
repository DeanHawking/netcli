//! Zones, rule sets and NAT.
use crate::apply::tests::*;

#[test]
fn a_firewall_that_never_was_in_the_tree_is_left_alone() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set nat source rule 5 outbound-interface name eth1");
    r.ok("set nat source rule 5 translation address 203.0.113.1");
    assert_eq!(r.ok("commit"), "");
    let file = r.file("firewall");
    assert!(file.contains("Allow-Hidden") && file.contains("'SNAT'"));
    r.ok("delete nat");
    r.ok("commit");
    assert_eq!(r.file("firewall").trim(), FIREWALL.trim());
}

#[test]
fn firewall_rules_keep_their_order() {
    let Some(mut r) = zone_rig() else { return };
    let set = "set firewall ipv4 name WAN-LOCAL rule";
    r.ok(&format!("{set} 5 action drop"));
    r.ok(&format!("{set} 5 source address 198.51.100.0/24"));
    r.ok(&format!("{set} 7 action accept"));
    r.ok(&format!("{set} 7 state established"));
    r.ok(&format!("{set} 20 action accept"));
    r.ok(&format!("{set} 20 protocol tcp_udp"));
    r.ok(&format!("{set} 20 destination port 22,8000-8010"));
    r.ok("commit");
    let to_router: Vec<String> = rules(&r)
        .into_iter()
        .filter(|n| n.starts_with("WAN LOCAL WAN-LOCAL"))
        .collect();
    // 7 is what fw4 does anyway
    assert_eq!(
        to_router,
        [
            "WAN LOCAL WAN-LOCAL 5: DROP",
            "WAN LOCAL WAN-LOCAL 10: ACCEPT",
            "WAN LOCAL WAN-LOCAL 20: ACCEPT",
            "WAN LOCAL WAN-LOCAL default: DROP",
            "WAN LOCAL WAN-LOCAL-6 10: ACCEPT",
            "WAN LOCAL WAN-LOCAL-6 default: DROP",
        ]
    );
    let file = r.file("firewall");
    assert!(file.contains("list dest_port '8000-8010'") && file.contains("list proto 'udp'"));
}

#[test]
fn without_a_firewall_everything_is_accepted() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "set nat destination rule 10 inbound-interface name eth1",
        "set nat destination rule 10 translation address 192.168.1.5",
        "delete firewall",
    ] {
        r.ok(line);
    }
    let policies =
        |r: &Rig| ["input", "output", "forward"].map(|o| r.uci("firewall", "@defaults[0]", o));
    for name in ["one", "two"] {
        r.ok(&format!("set system host-name {name}"));
        assert!(r.ok("commit").contains("all traffic is accepted"));
        assert_eq!(policies(&r), ["ACCEPT"; 3]);
        assert!(rules(&r).is_empty());
        // port forwarding still works, and OpenWrt's rules stay off
        assert_eq!(r.uci("firewall", "netcli_dnat10", "src"), "nat_eth1");
        assert_eq!(r.uci("firewall", "netcli_nat_eth1", "input"), "ACCEPT");
        assert_eq!(
            r.file("firewall").matches("option enabled 'off'").count(),
            2
        );
    }
    r.ok("rollback 2");
    r.ok("commit");
    assert_eq!(policies(&r), ["REJECT", "ACCEPT", "REJECT"]);
    assert_eq!(rules(&r).len(), 16);
    r.ok("set interfaces ethernet eth2 address 172.16.0.1/24");
    assert!(r.ok("commit").contains("eth2 is in no firewall zone"));
}

#[test]
fn port_forwarding_routes_and_hosts() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "set nat destination rule 10 inbound-interface name eth1",
        "set nat destination rule 10 protocol tcp",
        "set nat destination rule 10 destination port 8080",
        "set nat destination rule 10 translation address 192.168.1.5",
        "set nat destination rule 10 translation port 80",
        "set protocols static route 10.0.0.0/8 blackhole",
        "set protocols static route 172.16.0.0/12 next-hop 192.168.1.9",
        "set protocols static route 0.0.0.0/0 next-hop 10.0.2.2 interface eth1",
        "set protocols static route 0.0.0.0/0 next-hop 10.0.2.2 distance 250",
        "set system static-host-mapping host-name nas.lan inet 192.168.1.5",
        "set system static-host-mapping host-name nas.lan alias files",
        "set service dns forwarding name-server 9.9.9.9",
        "set service dhcp-server shared-network-name LAN subnet 192.168.1.0/24 \
         static-mapping nas mac 52:54:00:00:00:05",
        "set service dhcp-server shared-network-name LAN subnet 192.168.1.0/24 \
         static-mapping nas ip-address 192.168.1.5",
    ] {
        r.ok(line);
    }
    r.ok("commit");
    assert_eq!(r.uci("firewall", "netcli_dnat10", "src"), "WAN");
    assert_eq!(r.uci("firewall", "netcli_dnat10", "dest_port"), "80");
    assert_eq!(r.uci("network", "netcli_route1", "interface"), "wan");
    assert_eq!(r.uci("network", "netcli_route1", "metric"), "250");
    assert_eq!(r.uci("network", "netcli_route2", "type"), "blackhole");
    assert_eq!(r.uci("network", "netcli_route3", "interface"), "lan");
    assert_eq!(r.uci("dhcp", "netcli_domain2", "name"), "files");
    assert_eq!(r.uci("dhcp", "netcli_host1", "ip"), "192.168.1.5");
    assert_eq!(r.uci("dhcp", "@dnsmasq[0]", "noresolv"), "1");

    r.ok("delete service");
    r.ok("delete protocols");
    r.ok("commit");
    assert_eq!(r.uci("dhcp", "lan", "dhcpv4"), "disabled");
    assert_eq!(r.uci("dhcp", "@dnsmasq[0]", "noresolv"), "");
    assert!(!r.file("dhcp").contains("config host"));
    assert!(!r.file("network").contains("config route"));
}

#[test]
fn an_interface_without_a_zone_is_mentioned_if_it_is_used() {
    let Some(mut r) = zone_rig() else { return };
    r.ok("set interfaces ethernet eth2 ipv6 address autoconf");
    r.ok("set interfaces ethernet eth3 address 10.3.0.1/24");
    r.ok("set interfaces ethernet eth3 disable");
    let out = r.ok("commit");
    assert!(out.contains("eth2 is in no firewall zone"), "{out}");
    assert!(!out.contains("eth3"), "{out}");
}

#[test]
fn firewall_groups_in_a_zone_rule_set() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "set firewall group address-group ADMINS address 198.51.100.7",
        "set firewall group address-group ADMINS include MORE",
        "set firewall group address-group MORE address 198.51.100.8",
        "set firewall group port-group MGMT port 22",
        "set firewall group port-group MGMT port 8000-8010",
        "set firewall ipv4 name WAN-LOCAL rule 20 action accept",
        "set firewall ipv4 name WAN-LOCAL rule 20 protocol tcp",
        "set firewall ipv4 name WAN-LOCAL rule 20 source group address-group ADMINS",
        "set firewall ipv4 name WAN-LOCAL rule 20 destination group port-group MGMT",
        "set firewall ipv4 name WAN-LOCAL rule 20 log",
        "set firewall ipv4 name WAN-LOCAL rule 20 limit rate 10/minute",
        "set firewall ipv4 name WAN-LOCAL rule 20 time startdate 2026-01-31",
        "set firewall ipv4 name WAN-LOCAL rule 20 time starttime 08:00",
        "set firewall ipv4 name WAN-LOCAL rule 30 action drop",
        "set firewall ipv4 name WAN-LOCAL rule 30 time stoptime 18:00",
        "set firewall ipv4 name WAN-LOCAL rule 20 time weekdays !Sunday,Monday",
        "set firewall ipv4 name WAN-LOCAL default-log",
        "set firewall zone LAN intra-zone-filtering action drop",
    ] {
        r.ok(line);
    }
    r.ok("commit");
    let file = r.file("firewall");
    for text in [
        "list src_ip '198.51.100.7'\n\tlist src_ip '198.51.100.8'",
        "list dest_port '22'\n\tlist dest_port '8000-8010'",
        "option log '[ipv4-NAM-WAN-LOCAL-20-A]'",
        "option log '[ipv4-WAN-LOCAL-default-D]'",
        "option limit '10/minute'",
        "option start_date '2026-01-31T08:00'",
        "option stop_time '18:00'",
        "option weekdays '!Sunday Monday'",
        "option forward 'DROP'",
    ] {
        assert!(file.contains(text), "{text}\n{file}");
    }
    r.ok("set firewall ipv4 name WAN-LOCAL rule 20 time stoptime 18:00");
    assert!(r.err("commit").contains("a time needs a date"));
    r.ok("delete firewall ipv4 name WAN-LOCAL rule 20 time");
    r.ok("set firewall ipv4 name WAN-LOCAL rule 20 source group address-group !NONE");
    assert!(r
        .err("commit")
        .contains("there is no 'firewall group address-group NONE'"));
    r.ok("set firewall group address-group NONE");
    r.ok("commit");
    assert!(!r.file("firewall").contains("list src_ip"));
    r.ok("set firewall ipv4 name WAN-LOCAL rule 20 source group address-group NONE");
    r.ok("commit");
    assert!(!rules(&r).iter().any(|n| n.contains("WAN-LOCAL 20")));
}

#[test]
fn firewall_base_chains_and_jumps() {
    let Some(mut r) = zone_rig() else { return };
    for line in [
        "delete firewall",
        "set firewall global-options state-policy invalid action drop",
        "set firewall global-options syn-cookies enable",
        "set firewall group interface-group INSIDE interface eth0",
        "set firewall group interface-group INSIDE interface eth2",
        "set firewall ipv4 name FROM-LAN default-action return",
        "set firewall ipv4 name FROM-LAN rule 5 action drop",
        "set firewall ipv4 name FROM-LAN rule 5 protocol udp",
        "set firewall ipv4 name FROM-LAN rule 5 destination port 53",
        "set firewall ipv4 forward filter default-action drop",
        "set firewall ipv4 forward filter rule 5 action accept",
        "set firewall ipv4 forward filter rule 5 state established",
        "set firewall ipv4 forward filter rule 10 action jump",
        "set firewall ipv4 forward filter rule 10 jump-target FROM-LAN",
        "set firewall ipv4 forward filter rule 10 inbound-interface group INSIDE",
        "set firewall ipv4 forward filter rule 10 source address !192.168.1.9",
        "set firewall ipv4 forward filter rule 20 action accept",
        "set firewall ipv4 forward filter rule 20 inbound-interface name eth0",
    ] {
        r.ok(line);
    }
    assert_eq!(
        r.ok("commit"),
        "Warning: firewall group interface-group INSIDE uses eth2, which is not configured\n"
    );
    assert_eq!(
        rules(&r),
        [
            "any any FROM-LAN 5: DROP",
            "any any FROM-LAN 5: DROP",
            "any any forward 20: ACCEPT",
            "any any forward default: DROP",
        ]
    );
    let option = |r: &Rig, rule: &str, o: &str| r.uci("firewall", rule, o);
    assert_eq!(option(&r, "netcli_rule2", "device"), "eth2");
    assert_eq!(option(&r, "netcli_rule2", "direction"), "in");
    assert_eq!(option(&r, "netcli_rule2", "src_ip"), "!192.168.1.9");
    assert_eq!(option(&r, "netcli_rule2", "dest_port"), "53");
    assert_eq!(option(&r, "netcli_rule4", "src"), "*");
    assert_eq!(option(&r, "@defaults[0]", "forward"), "ACCEPT");
    assert_eq!(option(&r, "@defaults[0]", "drop_invalid"), "1");
    assert_eq!(option(&r, "@defaults[0]", "tcp_syncookies"), "1");

    r.ok("set firewall ipv4 name FROM-LAN rule 9 action jump");
    r.ok("set firewall ipv4 name FROM-LAN rule 9 jump-target FROM-LAN");
    assert!(r.err("commit").contains("would jump to itself"));
    r.ok("delete firewall ipv4 name FROM-LAN rule 9");
    r.ok("set firewall ipv4 input filter rule 1 action drop");
    r.ok("set firewall ipv4 input filter rule 1 outbound-interface name eth0");
    assert!(r.err("commit").contains("have no 'outbound-interface'"));
}

#[test]
fn flow_offloading() {
    let Some(mut r) = zone_rig() else { return };
    let rule = "firewall ipv4 forward filter rule 10";
    let refused = |r: &mut Rig, why: &str| {
        let out = r.err("commit");
        assert!(out.contains(why), "{out}");
    };
    r.ok("set firewall flowtable FT description x");
    refused(&mut r, "at least one 'interface'");
    r.ok("set firewall flowtable FT interface eth0");
    r.ok("commit");
    assert!(!r.file("firewall").contains("flow_offloading"), "no rule");
    r.ok(&format!("set {rule} action offload"));
    refused(&mut r, "needs an 'offload-target'");
    r.ok(&format!("set {rule} offload-target X"));
    refused(&mut r, "no 'firewall flowtable X'");
    r.ok(&format!("set {rule} offload-target FT"));
    r.ok(&format!("set {rule} state established"));
    r.ok(&format!("set {rule} state related"));
    refused(&mut r, "'interface eth1' must be set too");
    r.ok("set firewall flowtable FT interface eth1");
    r.ok(&format!("set {rule} source address 192.168.1.5"));
    refused(&mut r, "'source' cannot limit");
    r.ok(&format!("delete {rule} source"));
    assert!(r.ok("commit").contains("both IPv4 and IPv6"));
    let get = |r: &Rig, option: &str| r.uci("firewall", "@defaults[0]", option);
    assert_eq!(get(&r, "flow_offloading"), "1");
    assert!(!r.file("firewall").contains("flow_offloading_hw"));
    assert_eq!(r.uci("firewall", "netcli_zone1", "network"), "lan");
    assert_eq!(r.uci("firewall", "netcli_zone2", "network"), "wan");

    r.ok("set firewall flowtable FT interface wg0");
    refused(&mut r, "does not offload wg0");
    r.ok("delete firewall flowtable FT interface wg0");
    r.ok("set firewall flowtable FT offload hardware");
    r.ok("set firewall ipv6 forward filter rule 10 action offload");
    r.ok("set firewall ipv6 forward filter rule 10 offload-target FT");
    assert!(!r.ok("commit").contains("both IPv4 and IPv6"));
    assert_eq!(get(&r, "flow_offloading_hw"), "1");

    r.ok("set firewall ipv4 input filter rule 10 action offload");
    refused(&mut r, "only works in 'forward filter'");
    r.ok("delete firewall ipv4 input");
    r.ok("delete firewall ipv4 forward");
    r.ok("delete firewall ipv6 forward");
    r.ok("commit");
    let file = r.file("firewall");
    assert!(!file.contains("flow_offloading") && !file.contains("'lan'\n\toption netcli"));
    assert!(!file.contains("option network 'lan'\n\toption netcli"));
}

#[test]
fn base_chains_cannot_bypass_the_zones() {
    let Some(mut r) = zone_rig() else { return };
    let input = "set firewall ipv4 input filter";
    r.ok(&format!("{input} rule 10 action drop"));
    r.ok(&format!("{input} rule 10 source address 198.51.100.0/24"));
    r.ok(&format!("{input} rule 20 action accept"));
    r.ok("commit");
    assert_eq!(
        rules(&r)[..2],
        ["any router input 10: DROP", "any router input 20: "]
    );
    r.ok(&format!("{input} default-action drop"));
    assert!(r.err("commit").contains("still filter them by zones"));
}
