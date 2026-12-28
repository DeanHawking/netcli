//! Checks that need settings of every kind.
use super::*;

/// Settings of every kind, all of them in use.
pub(super) const RICH: &str = include_str!("rich.txt");

/// Deleting any of these leaves the default, or something that has no
/// effect: a comment, or what is switched off.
const NO_EFFECT: [&str; 13] = [
    "firewall global-options state-policy invalid action drop",
    "firewall ipv4 name WAN-LOCAL default-action drop",
    "firewall ipv4 name WAN-LOCAL rule 50 state established",
    "firewall ipv4 name WAN-LOCAL rule 50 state related",
    "firewall ipv4 name WAN-LOCAL rule 60 state new",
    "firewall ipv6 name WAN-LOCAL-6 default-action drop",
    "firewall zone LOCAL default-action drop",
    "firewall zone WAN default-action drop",
    "interfaces ethernet eth1 dhcpv6-options pd 0 interface eth0 sla-id 0",
    "nat destination rule 20",
    "service dhcpv6-server shared-network-name LAN interface eth0",
    "system host-name OpenWrt",
    "firewall ipv4 name WAN-LOCAL rule 40",
];

/// Every node below `node`.
pub(super) fn paths(node: &Node, to: &[String]) -> Vec<Vec<String>> {
    let mut found = Vec::new();
    for name in node.names() {
        let path = [to, &[name.to_string()]].concat();
        found.extend(paths(node.get(name).unwrap(), &path));
        found.push(path);
    }
    found
}

#[test]
fn incomplete_or_contradictory_settings_are_refused() {
    let Some(mut r) = zone_rig() else { return };
    let subnet = "set service dhcp-server shared-network-name LAN subnet";
    let range_out = format!("{subnet} 192.168.1.0/24 range 0 stop 192.168.2.9");
    let range_two = format!("{subnet} 192.168.1.0/24 range 1 start 192.168.1.50");
    let foreign = format!("{subnet} 10.5.0.0/24 range 0 start 10.5.0.10");
    let host = format!("{subnet} 192.168.1.0/24 static-mapping");
    for line in [
        format!("{host} a mac 52:54:00:00:00:0a"),
        format!("{host} a ip-address 192.168.1.50"),
        format!("{host} b mac 52:54:00:00:00:0b"),
        format!("{host} b ip-address 192.168.1.51"),
    ] {
        r.ok(&line);
    }
    r.ok("commit");
    let same_ip = format!("{host} b ip-address 192.168.1.50");
    let same_mac = format!("{host} b mac 52:54:00:00:00:0A");
    for (line, why) in [
        (
            "set firewall zone DMZ default-action drop",
            "'interface' or 'local-zone'",
        ),
        (
            "set firewall zone WAN interface eth0",
            "already belongs to zone",
        ),
        ("set firewall zone LAN local-zone", "or has interfaces"),
        (
            "set firewall zone LAN from X firewall name ALLOW-ALL",
            "no other zone 'X'",
        ),
        (
            "set firewall zone LAN from WAN firewall name X",
            "no 'firewall ipv4 name X'",
        ),
        (
            "set firewall ipv4 name WAN-LOCAL rule 9 protocol tcp",
            "'action' must be set",
        ),
        (
            "set firewall ipv4 name WAN-LOCAL rule 10 destination port 22",
            "a port needs",
        ),
        (
            "set firewall ipv4 name WAN-LOCAL rule 10 state invalid",
            "cannot be accepted",
        ),
        (
            "set firewall ipv4 name WAN-LOCAL rule 10 protocol tcp",
            "'icmp' needs",
        ),
        (
            "set nat source rule 1 outbound-interface name eth1",
            "'translation address'",
        ),
        (
            "set nat destination rule 1 inbound-interface name eth7",
            "firewall zone",
        ),
        (
            "set protocols static route 1.0.0.0/8 next-hop 2.2.2.2",
            "add 'interface'",
        ),
        (
            "set protocols static route 1.0.0.0/8 interface eth9",
            "eth9 is not configured",
        ),
        ("set protocols static route 1.0.0.0/8", "must be set"),
        (&range_out, "inside the subnet"),
        (&range_two, "only one range"),
        (&foreign, "no interface has an address"),
        (&same_ip, "192.168.1.50 is used twice"),
        (&same_mac, "52:54:00:00:00:0a is used twice"),
        (
            "set system static-host-mapping host-name nas alias disk",
            "needs an address: 'inet'",
        ),
        (
            "set service ntp interface eth7",
            "interface eth7 is not configured",
        ),
        (
            "set interfaces ethernet eth1 vif 5 mtu 1501",
            "larger than that of eth1",
        ),
    ] {
        r.ok(line);
        let out = r.err("commit");
        assert!(out.contains(why), "{line}: {out}");
        r.ok("discard");
    }
}

#[test]
fn no_setting_is_removed_in_silence() {
    let Some(mut r) = zone_rig() else { return };
    fs::create_dir_all(r.env.paths.etc.join("dropbear")).unwrap();
    for line in RICH.lines() {
        r.ok(line);
    }
    assert_eq!(
        r.ok("commit"),
        "",
        "settings that work together need no advice"
    );
    let config = r.env.paths.etc.join("config").display().to_string();
    let parts = &REGISTRY.parts;
    let packages = &parts.packages;
    let sections = packages.iter().map(|package| {
        let argv = ["uci", "-c", &config, "-X", "show", package.name];
        uci::parse(&SystemRunner.run_shielded(&argv, "").stdout)
    });
    let sections: Vec<_> = sections.collect();
    let tree = r.system().running().unwrap();
    let running = &tree;
    let effects = |tree: &Node| {
        let files = parts.files.iter();
        let files = files.map(|f| Ok((f.name, (f.translate)(&r.env, "", tree)?)));
        let files = files.collect::<R<Vec<_>>>()?;
        let mut found: Vec<String> = files.iter().map(|(_, text)| text.clone()).collect();
        for (package, own) in packages.iter().zip(&sections) {
            found.extend(package.edits(own, &sections[0], tree)?);
            found.extend((package.warnings)(own, &sections[0], tree));
        }
        let (old, new) = (running, tree);
        let outcome = Outcome { old, new, files };
        found.extend(parts.advice.iter().flat_map(|advice| advice(&outcome)));
        Ok::<_, String>(found)
    };
    let before = effects(&tree);
    assert!(before.is_ok());
    for path in paths(&tree, &[]) {
        let line = path.join(" ");
        let mut less = tree.clone();
        less.delete(REGISTRY.parts.tree, &path);
        let ignored = path.iter().any(|word| word == "description")
            || NO_EFFECT.iter().any(|n| n.starts_with(&line));
        assert!(ignored || effects(&less) != before, "{line}");
    }
}

/// Each change of the default configuration, and what `commit` says.
#[test]
fn settings_that_do_not_work_together_are_pointed_out() {
    let key = |c: &str| format!("{}=", c.repeat(43));
    let wg = format!(
        "set interfaces wireguard wg0 address 10.9.0.1/24;\
         set interfaces wireguard wg0 private-key {};\
         set interfaces wireguard wg0 peer p public-key {};\
         set interfaces wireguard wg0 peer p allowed-ips 10.9.0.2/32;\
         set firewall zone LAN interface wg0;",
        key("a"),
        key("b")
    );
    let pool = "service dhcp-server shared-network-name LAN subnet 192.168.1.0/24";
    let pd = "interfaces ethernet eth1 dhcpv6-options pd 0";
    let ra = "service router-advert interface eth0";
    let v6 = "service dhcpv6-server shared-network-name L subnet 2001:db8:1::/64";
    let v6 = format!(
        "set interfaces ethernet eth0 address 2001:db8:1::1/64;\
         set {v6} option name-server 2001:db8:1::1;"
    );
    let pppoe = "set interfaces ethernet eth2;\
         set interfaces pppoe pppoe0 source-interface eth2;\
         set interfaces pppoe pppoe0 authentication username u;\
         set interfaces pppoe pppoe0 authentication password p;\
         delete interfaces ethernet eth1 address dhcp;\
         set firewall zone WAN interface pppoe0;"
        .to_string();
    let strict = "delete firewall zone LOCAL from LAN firewall name;\
         set firewall zone LOCAL from LAN firewall name L;";
    let rule = "set firewall ipv4 name L rule";
    let cases: Vec<(String, &[&str])> = vec![
        // addresses, bridges
        (
            "set interfaces ethernet eth2 address 192.168.1.2/24;\
             set firewall zone LAN interface eth2"
                .into(),
            &["eth0 and eth2 have addresses in the same network"],
        ),
        (
            "set interfaces bridge br0 enable-vlan;\
             set interfaces bridge br0 vif 10 address 10.1.0.1/24;\
             set firewall zone LAN interface br0.10;\
             set interfaces bridge br0 member interface eth2"
                .into(),
            &["eth2 carries no VLAN", "br0.10 has no port"],
        ),
        // DHCP
        (
            format!("delete {pool} option default-router; delete {pool} option name-server"),
            &["get no gateway", "get no DNS server"],
        ),
        (
            format!("set {pool} option default-router 192.168.1.9"),
            &["'default-router 192.168.1.9' is not an address of this router"],
        ),
        (
            format!("{strict}{rule} 1 action accept;{rule} 1 protocol tcp;{rule} 1 destination port 20-25"),
            &["the firewall refuses DHCP (udp port 67) from eth0"],
        ),
        (
            format!("{strict}{rule} 1 action accept;{rule} 1 protocol udp;{rule} 1 destination port 67"),
            &["the firewall refuses DNS", "SSH is closed"],
        ),
        (
            format!("{strict}{rule} 1 action jump;{rule} 1 jump-target ALLOW-ALL"),
            &[],
        ),
        // IPv6
        (
            format!("delete {pd} interface; delete service router-advert"),
            &["the IPv6 prefix from eth1 is not used"],
        ),
        (
            "delete service router-advert".into(),
            &["eth0 gets an IPv6 network, but its clients get no addresses"],
        ),
        (
            "delete interfaces ethernet eth1 dhcpv6-options".into(),
            &["router-advert on eth0 has no network to advertise"],
        ),
        (
            "delete interfaces ethernet eth1 address dhcpv6".into(),
            &["eth1 still gets an IPv6 address"],
        ),
        (
            format!("set {ra} managed-flag"),
            &["'managed-flag' sends the clients to DHCPv6"],
        ),
        (
            v6.clone(),
            &["will not ask the dhcpv6-server: set 'service router-advert interface eth0 other-config-flag'"],
        ),
        (format!("{v6} set {ra} other-config-flag"), &[]),
        // the way out
        (
            "delete interfaces ethernet eth1 address;\
             delete interfaces ethernet eth1 dhcpv6-options;\
             delete service router-advert;\
             set interfaces ethernet eth1 address 198.51.100.2/24"
                .into(),
            &["there is no default route"],
        ),
        (
            "delete interfaces ethernet eth1 address;\
             delete interfaces ethernet eth1 dhcpv6-options;\
             delete service router-advert;\
             set interfaces ethernet eth1 address 198.51.100.2/24;\
             set protocols static route 0.0.0.0/0 next-hop 198.51.100.1"
                .into(),
            &["there is no DNS server"],
        ),
        (
            "delete nat".into(),
            &["clients cannot reach the internet through eth1"],
        ),
        (
            pppoe.replace("eth2", "eth1").replacen("set interfaces ethernet eth1;", "", 1),
            &[
                "nat source rule 100 does nothing: eth1 has no IPv4 address: set 'outbound-interface name pppoe0'",
                "clients cannot reach the internet through pppoe0",
            ],
        ),
        // WireGuard
        (wg.clone(), &["no fixed port"]),
        (
            format!("{wg} set interfaces wireguard wg0 port 51820"),
            &[],
        ),
        (
            format!(
                "{wg} set interfaces wireguard wg0 port 51820;\
                 delete firewall zone LAN interface wg0;\
                 set firewall zone VPN interface wg0;{strict}{rule} 1 action accept;\
                 {rule} 1 protocol tcp_udp;{rule} 1 destination port 22,53,67;\
                 set interfaces wireguard wg0 peer p allowed-ips 10.10.0.0/16"
            ),
            &[
                "the firewall refuses udp port 51820 from everywhere",
                "there is no route to 10.10.0.0/16",
            ],
        ),
        // names
        (
            "set firewall zone LAN interface eth7;\
             set nat source rule 5 outbound-interface name eth8;\
             set nat source rule 5 translation address masquerade"
                .into(),
            &[
                "firewall zone LAN uses eth7, which is not configured",
                "nat source rule 5 uses eth8, which is not configured",
            ],
        ),
        (
            "set firewall ipv4 name X rule 1 action accept;\
             set firewall flowtable F interface eth0"
                .into(),
            &["firewall ipv4 name X does nothing", "flowtable F does nothing"],
        ),
    ];
    for (lines, expected) in cases {
        let Some(mut r) = zone_rig() else { return };
        for line in lines.split(';').map(str::trim).filter(|l| !l.is_empty()) {
            r.ok(line);
        }
        let out = r.ok("commit");
        for text in expected {
            assert!(out.contains(text), "{lines}\n{text}\n{out}");
        }
        assert_eq!(out.lines().count(), expected.len(), "{lines}\n{out}");
    }
}
