//! `import configuration` on routers that OpenWrt or LuCI has set up.
use super::random::{seed_and_rounds, Dice};
use super::*;
use crate::uci::Section;

/// The files of a plain OpenWrt 25.12.
const STOCK: [(&str, &str); 5] = [
    ("network", include_str!("stock/network")),
    ("dhcp", include_str!("stock/dhcp")),
    ("firewall", include_str!("stock/firewall")),
    ("system", include_str!("stock/system")),
    ("dropbear", include_str!("stock/dropbear")),
];

/// A router without a configuration of NetCLI. `more` is added to its files.
fn plain_rig(more: &[(&str, &str)]) -> Option<Rig> {
    let mut r = rig()?;
    fs::remove_file(r.env.paths.boot_file()).unwrap();
    for (package, text) in STOCK {
        let more = more.iter().filter(|(p, _)| *p == package);
        let more: String = more.map(|(_, text)| *text).collect();
        fs::write(r.env.paths.uci(package), format!("{text}\n{more}")).unwrap();
    }
    fs::write(r.env.paths.init_script("dropbear"), "").unwrap();
    r.ok("configure");
    Some(r)
}

/// What a provider with PPPoE, LuCI and some years add.
const NETWORK_MORE: &str = "
config device
	option name 'br-guest'
	option type 'bridge'
	option bridge_empty '1'

config interface 'guest'
	option device 'br-guest'
	option proto 'static'
	option ipaddr '192.168.50.1'
	option netmask '255.255.255.0'

config device
	option name 'eth0'
	option macaddr '02:00:00:00:00:01'
	option mtu '1400'

config interface 'wg0'
	option proto 'wireguard'
	option private_key 'YAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk='
	option listen_port '51820'
	list addresses '10.9.0.1/24'

config wireguard_wg0
	option description 'My phone'
	option public_key 'xTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg='
	list allowed_ips '10.9.0.2'
	option route_allowed_ips '1'

config interface 'lte'
	option proto 'qmi'
	option device '/dev/cdc-wdm0'

config route
	option interface 'lan'
	option target '10.20.0.0'
	option netmask '255.255.0.0'
	option gateway '192.168.1.9'

config route
	option interface 'lan'
	option target '10.30.0.0/16'
	option gateway '192.168.1.9'
	option table '7'
";
const WIRELESS_MORE: &str = "
config wifi-iface 'home'
	option device 'radio0'
	option mode 'ap'
	option network 'lan'
	option ssid 'Home'
	option encryption 'psk2+ccmp'
	option key 'a secret'
	option ieee80211r '1'

config wifi-iface 'visitors'
	option device 'radio0'
	option mode 'ap'
	option network 'guest'
	option ssid 'Visitors'
	option encryption 'sae-mixed'
	option key 'for visitors'
	option isolate '1'

config wifi-iface 'office'
	option device 'radio0'
	option mode 'ap'
	option network 'lan'
	option ssid 'Office'
	option encryption 'wpa2'
";
const DHCP_MORE: &str = "
config dhcp 'guest'
	option interface 'guest'
	option start '10'
	option limit '500'
	option leasetime '30m'
	list dhcp_option '6,9.9.9.9,1.1.1.1'
	list dhcp_option '42,192.168.50.1'

config host
	option name 'nas'
	option mac '02:00:00:00:00:05'
	option ip '192.168.1.5'
	option dns '1'

config host
	option name 'tv'
	list mac '02:00:00:00:00:06'
	list mac '02:00:00:00:00:07'
	option ip '192.168.1.6'

config domain
	option name 'router.home'
	option ip '192.168.1.1'

config cname
	option cname 'www'
	option target 'nas'
";
const FIREWALL_MORE: &str = "
config zone
	option name 'guest'
	option network 'guest'
	option input 'REJECT'
	option output 'ACCEPT'
	option forward 'REJECT'

config forwarding
	option src 'guest'
	option dest 'wan'

config zone
	option name 'vpn'
	list network 'wg0'
	option input 'ACCEPT'
	option output 'ACCEPT'
	option forward 'ACCEPT'

config forwarding
	option src 'vpn'
	option dest 'lan'

config rule
	option name 'Guest DHCP and DNS'
	option src 'guest'
	list proto 'udp'
	list proto 'tcp'
	option dest_port '53 67-68'
	option target 'ACCEPT'

config rule
	option name 'No TV at night'
	option src 'lan'
	option dest 'wan'
	list src_ip '192.168.1.6'
	list src_ip '192.168.1.7'
	option start_time '22:00:00'
	option stop_time '06:00:00'
	option weekdays 'Mon Tue'
	option target 'REJECT'

config rule
	option name 'Marked'
	option src 'lan'
	option dest 'wan'
	option mark '0x1'
	option target 'DROP'

config rule
	option name 'Off and odd'
	option src 'lan'
	option mark '0x1'
	option target 'DROP'
	option enabled '0'

config redirect
	option name 'Web'
	option src 'wan'
	option src_dport '8080'
	option dest 'lan'
	option dest_ip '192.168.1.5'
	option dest_port '80'
	option proto 'tcp'
	option target 'DNAT'

config include
	option path '/etc/firewall.user'
";

fn grown_rig() -> Option<Rig> {
    let mut r = plain_rig(&[
        ("network", NETWORK_MORE),
        ("dhcp", DHCP_MORE),
        ("firewall", FIREWALL_MORE),
    ])?;
    let network = r.file("network").replace(
        "option device 'eth1'\n\toption proto 'dhcp'\n",
        "option device 'eth1.7'\n\toption proto 'pppoe'\n\toption username 'me'\n\t\
         option password 'a secret'\n\tlist dns '9.9.9.9'\n",
    );
    fs::write(r.env.paths.uci("network"), network).unwrap();
    r.ok("exit");
    r.ok("configure");
    Some(r)
}

/// What `import` says under one of its titles.
fn notes<'a>(out: &'a str, title: &str) -> Vec<&'a str> {
    let part = out.split(title).nth(1).unwrap_or_default();
    let lines = part.split("\n\n").next().unwrap().lines().skip(1);
    lines.map(str::trim).collect()
}

fn lost(out: &str) -> Vec<&str> {
    notes(out, "ends with 'commit':")
}

fn kept(out: &str) -> Vec<&str> {
    notes(out, "stays as it is in OpenWrt:")
}

/// Fails if one of the lines is not in the candidate.
fn has(r: &mut Rig, lines: &[&str]) {
    let tree = r.ok("compare commands");
    for line in lines {
        let found = tree.lines().any(|l| l == format!("set {line}"));
        assert!(found, "no [{line}] in\n{tree}");
    }
}

#[test]
fn a_plain_router_is_imported() {
    let Some(mut r) = plain_rig(&[]) else { return };
    let before = STOCK.map(|(package, _)| r.file(package));
    let out = r.ok("import configuration");
    assert_eq!(
        lost(&out),
        [
            "network.lan: ip6assign 60: routers behind this one get no prefix",
            "network.globals: ula_prefix fd00:1:2::/48: networks only get prefixes of the provider",
            "dhcp.lan: the router as DNS server under an IPv6 address",
        ]
    );
    assert_eq!(kept(&out), [""; 0]);
    assert!(!out.contains("would refuse"), "{out}");
    assert_eq!(before, STOCK.map(|(package, _)| r.file(package)));
    has(
        &mut r,
        &[
            "interfaces bridge br0 address '192.168.1.1/24'",
            "interfaces bridge br0 member interface eth0",
            "interfaces ethernet eth1 address 'dhcp'",
            "interfaces ethernet eth1 address 'dhcpv6'",
            "interfaces ethernet eth1 dhcpv6-options pd 0 interface br0 address '1'",
            "nat source rule 100 outbound-interface name 'eth1'",
            "firewall zone wan from lan firewall name 'ACCEPT'",
            "firewall zone LOCAL from wan firewall name 'wan-LOCAL'",
            "firewall ipv4 name wan-LOCAL default-action 'reject'",
            "service router-advert interface br0 prefix ::/64",
        ],
    );

    let out = r.ok("commit");
    assert!(!out.contains("not in the configuration"), "{out}");
    // the sections stay, so WiFi and LuCI find their networks
    assert_eq!(r.uci("network", "lan", "device"), "br0");
    assert_eq!(r.uci("network", "wan", "proto"), "dhcp");
    assert_eq!(r.uci("network", "wan6", "proto"), "dhcpv6");
    assert!(!r.file("network").contains("br-lan"));
    assert_eq!(r.uci("dhcp", "lan", "limit"), "150");
    let rules = rules(&r);
    let of = |pair: &str| rules.iter().filter(|r| r.starts_with(pair)).count();
    assert_eq!(of("wan LOCAL wan-LOCAL default: REJECT"), 2);
    assert_eq!(of("lan wan ACCEPT default: ACCEPT"), 2);
    assert_eq!(of("lan LOCAL ACCEPT default: ACCEPT"), 2);

    assert!(r.ok("commit").contains("no changes"));
    assert!(r.err("import configuration").contains("already"));
}

#[test]
fn import_needs_an_untouched_candidate() {
    let Some(mut r) = plain_rig(&[]) else { return };
    r.ok("set system host-name other");
    assert!(r.err("import configuration").contains("without changes"));
    r.ok("discard");
    r.ok("import config");
    r.ok("discard");
    assert!(r.ok("compare commands").contains("No changes"));
}

#[test]
fn a_grown_router_is_imported() {
    let Some(mut r) = grown_rig() else { return };
    let out = r.ok("import configuration");
    let lost = lost(&out);
    for note in [
        "network.wan6: the PPPoE connection brings IPv6 itself",
        "firewall rule 'Marked': NetCLI has no 'mark'",
        "firewall: port forwards for the clients inside, under the outer address (reflection)",
        "dhcp.guest: dhcp_option 42,192.168.50.1",
    ] {
        assert!(lost.contains(&note), "no [{note}] in\n{out}");
    }
    assert!(!out.contains("Off and odd"), "{out}");
    assert_eq!(
        kept(&out),
        [
            "network.lte: protocol 'qmi'",
            "network.wan: dns",
            "network route '10.30.0.0/16': NetCLI has no 'table'",
            "firewall include",
            "dhcp host 'tv': it needs exactly one 'mac'",
            "dhcp cname 'nas'",
        ]
    );
    has(
        &mut r,
        &[
            "interfaces bridge br1 address '192.168.50.1/24'",
            "interfaces ethernet eth1 vif 7",
            "interfaces pppoe pppoe0 source-interface 'eth1.7'",
            "interfaces pppoe pppoe0 authentication password 'a secret'",
            "interfaces pppoe pppoe0 ip adjust-mss 'clamp-mss-to-pmtu'",
            "interfaces pppoe pppoe0 dhcpv6-options pd 0 interface br0 address '1'",
            "interfaces wireguard wg0 peer My-phone allowed-ips '10.9.0.2/32'",
            "protocols static route 10.9.0.2/32 interface wg0",
            "protocols static route 10.20.0.0/16 next-hop 192.168.1.9 interface 'br0'",
            "service dhcp-server shared-network-name guest subnet 192.168.50.0/24 range 0 stop '192.168.50.254'",
            "service dhcp-server shared-network-name guest subnet 192.168.50.0/24 lease '1800'",
            "service dhcp-server shared-network-name lan subnet 192.168.1.0/24 static-mapping nas ip-address '192.168.1.5'",
            "system static-host-mapping host-name nas inet '192.168.1.5'",
            "system static-host-mapping host-name router.home inet '192.168.1.1'",
            "firewall ipv4 name guest-LOCAL rule 10 destination port '53,67-68'",
            "firewall ipv4 name lan-wan default-action 'accept'",
            "firewall ipv4 name lan-wan rule 20 source address '192.168.1.7'",
            "firewall ipv4 name lan-wan rule 20 time weekdays 'Monday,Tuesday'",
            "firewall ipv4 name wan-lan rule 30 destination address '192.168.1.5'",
            "firewall zone lan from vpn firewall name 'ACCEPT'",
            "nat destination rule 10 translation port '80'",
        ],
    );
    let tree = r.ok("compare commands");
    assert!(!tree.contains("zone lan from guest"), "{tree}");

    let out = r.ok("commit");
    assert!(!out.contains("not in the configuration"), "{out}");
    let network = r.file("network");
    // the guest network keeps its section, for WiFi, and gets our bridge
    assert_eq!(r.uci("network", "guest", "device"), "br1");
    assert!(!network.contains("br-guest"), "{network}");
    // nothing is there twice
    assert_eq!(network.matches("10.20.0.0").count(), 1);
    assert_eq!(network.matches("option table '7'").count(), 1);
    assert!(network.contains("macaddr '02:00:00:00:00:01'"));
    let dhcp = r.file("dhcp");
    assert_eq!(dhcp.matches("02:00:00:00:00:05").count(), 1);
    assert_eq!(dhcp.matches("router.home").count(), 1);
    assert!(dhcp.contains("02:00:00:00:00:07"));
    assert!(r.ok("commit").contains("no changes"));
}

/// What cannot be taken over is not switched off either.
#[test]
fn a_firewall_with_an_unknown_network_stays() {
    let zone = "
config zone
	option name 'mobile'
	option network 'lte'
	option masq '1'
";
    let more = [("network", NETWORK_MORE), ("firewall", zone)];
    let Some(mut r) = plain_rig(&more) else {
        return;
    };
    let before = r.file("firewall");
    let out = r.ok("import configuration");
    let note = "firewall: all of it, also NAT and port forwards: network 'lte' is not imported";
    assert!(kept(&out).contains(&note), "{out}");
    let tree = r.ok("compare commands");
    assert!(!tree.contains("set firewall") && !tree.contains("set nat"));
    r.ok("commit");
    assert_eq!(r.file("firewall"), before);
}

#[test]
fn a_tunnel_is_imported_with_all_peers_or_not_at_all() {
    let more = NETWORK_MORE.replace(
        "\toption route_allowed_ips '1'\n",
        "\toption endpoint_host 'home.example.org'\n",
    );
    let Some(mut r) = plain_rig(&[("network", &more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    let note = |n: &&&str| n.starts_with("network.wg0: ");
    assert!(kept(&out).iter().any(|n| note(&n)), "{out}");
    assert!(!r.ok("compare commands").contains("wireguard"));
    r.ok("commit");
    let network = r.file("network");
    assert!(network.contains("home.example.org") && !network.contains("disabled '1'"));
}

/// A static connection, in the form of older versions.
#[test]
fn a_static_connection_is_imported() {
    let Some(mut r) = plain_rig(&[]) else { return };
    let network = r.file("network").replace(
        "option device 'eth1'\n\toption proto 'dhcp'\n",
        "option device 'eth1'\n\toption proto 'static'\n\toption ipaddr '203.0.113.2'\n\t\
         option netmask '255.255.255.252'\n\toption gateway '203.0.113.1'\n",
    );
    fs::write(r.env.paths.uci("network"), network).unwrap();
    r.ok("import configuration");
    has(
        &mut r,
        &[
            "interfaces ethernet eth1 address '203.0.113.2/30'",
            "protocols static route 0.0.0.0/0 next-hop 203.0.113.1 interface 'eth1'",
        ],
    );
    r.ok("commit");
    let network = r.file("network");
    assert_eq!(network.matches("203.0.113.1'").count(), 1, "{network}");
    assert!(!network.contains("netmask"), "{network}");
}

/// Forms that `import` must not misread.
#[test]
fn strange_networks_are_named() {
    let more = "
config interface 'old'
	option type 'bridge'
	option ifname 'eth2 eth3'
	option proto 'static'
	option ipaddr '10.1.0.1'

config interface 'bare'
	option device 'eth2'
	option proto 'static'
	option ipaddr '10.2.0.1'

config interface 'second'
	option device 'br-lan'
	option proto 'none'

config interface 'wwan'
	option proto 'dhcp'
";
    let Some(mut r) = plain_rig(&[("network", more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    let kept = kept(&out);
    for id in ["old", "bare", "second", "wwan", "lan"] {
        let label = format!("network.{id}: ");
        assert!(kept.iter().any(|n| n.starts_with(&label)), "{id}: {out}");
    }
    assert!(!r.ok("compare commands").contains("interfaces bridge"));
    r.ok("commit");
    assert!(r.file("network").contains("option name 'br-lan'"));
}

/// A route in a table of its own is another one.
#[test]
fn only_equal_routes_are_replaced() {
    let route = |more: &str| {
        format!(
            "\nconfig route\n\toption interface 'lan'\n\toption target '10.30.0.0/16'\n\t\
             option gateway '192.168.1.9'\n{more}"
        )
    };
    let more = route("") + &route("\toption table '7'\n") + &route("\toption metric '9'\n");
    let Some(mut r) = plain_rig(&[("network", &more)]) else {
        return;
    };
    r.ok("import configuration");
    r.ok("delete protocols static route 10.30.0.0/16 next-hop 192.168.1.9 distance");
    r.ok("commit");
    let network = r.file("network");
    assert_eq!(network.matches("10.30.0.0/16").count(), 3, "{network}");
    assert!(network.contains("table '7'") && network.contains("metric '9'"));
}

/// Any IPv6 address in NetCLI switches off what OpenWrt has of it.
#[test]
fn ipv6_that_ends_is_told() {
    let more = NETWORK_MORE.replace("'10.9.0.1/24'", "'fd00:9::1/64'")
        + "\nconfig interface 'tunnel'\n\toption proto '6in4'\n";
    let Some(mut r) = plain_rig(&[("network", &more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    let note = "network: IPv6: 'tunnel' is not imported";
    assert!(lost(&out).contains(&note), "{out}");
}

/// Lines that a section may get, whether they fit or not.
const LINES: &str = "option disabled '1'|option enabled '0'|option metric '5'|option metric '210'|\
    option gateway '192.168.1.9'|option ip6gw 'fd00::9'|option ip6addr 'fd00:5::1/64'|\
    option ip6assign '64'|option ip6hint '1f'|option ipaddr '192.168.1.1/24'|option mtu '1400'|\
    option device 'eth1'|option device 'br-lan'|option device '@lan'|option proto 'dhcp'|\
    option proto 'none'|option proto 'dhcpv6'|option proto 'pppoe'|option proto 'static'|\
    option ip6prefix 'fd00:6::/48'|option table '7'|option src '*'|option dest '*'|\
    option dest 'lan'|option src 'guest'|option family 'ipv6'|option family 'ipv4'|\
    option proto 'all'|list src_ip '10.0.0.1'|list src_ip 'fd00::1'|option log '1'|\
    option ignore '1'|option leasetime 'infinite'|option start '0'|option limit '3'|\
    option name 'a b'|option ports 'eth2'|option type 'bridge'|option flow_offloading '1'|\
    list network 'lan'|option network 'gone'|option masq '1'|option macaddr '02:00:00:00:00:09'|\
    option vlan_filtering '1'|option private_key 'x'|option input 'ACCEPT'|option forward 'DROP'|\
    list server '9.9.9.9'|option noresolv '1'|option ifname 'br-lan'|option ip '192.168.1.5'";

/// Changes a line or a section of a UCI file.
fn disturb(dice: &mut Dice, text: &str, others: &[String]) -> String {
    let mut sections: Vec<Vec<String>> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        match line.starts_with("config ") {
            true => sections.push(vec![line.into()]),
            false => sections.last_mut().unwrap().push(line.into()),
        }
    }
    let i = dice.below(sections.len());
    let line = 1 + dice.below(sections[i].len().max(2) - 1);
    match dice.below(6) {
        0 => drop(sections.remove(i)),
        1 => {
            // a copy cannot have the same name
            let mut copy = sections[i].clone();
            let kind = copy[0].split(' ').nth(1).unwrap().to_string();
            copy[0] = format!("config {kind} 'copy{}'", dice.below(1000));
            sections.push(copy);
        }
        2 if line < sections[i].len() => drop(sections[i].remove(line)),
        3 if line < sections[i].len() => {
            let name = sections[i][line].split('\'').next().unwrap().to_string();
            let value = dice.one(others).unwrap();
            sections[i][line] = format!("{name}'{value}'");
        }
        _ => {
            let lines: Vec<&str> = LINES.split('|').map(str::trim).collect();
            let new = dice.one(&lines).unwrap();
            let option = |l: &str| l.split_whitespace().nth(1).map(String::from);
            sections[i].retain(|l| option(l) != option(new));
            sections[i].push(format!("\t{new}"));
        }
    }
    sections.concat().join("\n") + "\n"
}

/// All sections with the name that a note has for them.
fn sections(r: &Rig) -> Vec<(String, Section)> {
    let dir = r.env.paths.etc.join("config").display().to_string();
    let mut found = Vec::new();
    for package in ["network", "dhcp", "firewall", "wireless"] {
        let argv = ["uci", "-X", "-c", &dir, "show", package];
        for s in uci::parse(&SystemRunner.run(&argv).stdout) {
            found.push((s.label(package), s));
        }
    }
    found
}

/// Whatever OpenWrt is set to: what `import` says to stay does stay.
#[test]
fn random_routers() {
    let (seed, rounds) = seed_and_rounds();
    // each has a router of its own, which takes longer
    let rounds = rounds / 3;
    let mut refused = 0;
    for round in 0..rounds {
        let Some(mut r) = grown_rig() else { return };
        let mut dice = Dice::new(seed * 10_000 + round);
        let packages = ["network", "dhcp", "firewall", "wireless"];
        fs::write(
            r.env.paths.uci("wireless"),
            format!("{WIRELESS}{WIRELESS_MORE}"),
        )
        .unwrap();
        let all: String = packages.map(|p| r.file(p)).concat();
        let values = all.split('\'').skip(1).step_by(2).map(String::from);
        let values: Vec<String> = values.collect();
        for _ in 0..=dice.below(5) {
            let package = dice.one(&packages).unwrap();
            let text = disturb(&mut dice, &r.file(package), &values);
            fs::write(r.env.paths.uci(package), text).unwrap();
        }
        let before = sections(&r);
        let place = format!("round {round}: {}", r.dir.display());
        let found = r
            .system()
            .import()
            .unwrap_or_else(|e| panic!("{place}: {e}"));
        let (ok, out) = r.run("import configuration");
        assert!(ok, "{place}: {out}");
        if let Some(why) = found.refused {
            println!("{place}: {why}");
            refused += 1;
            continue;
        }
        let (ok, commit) = r.run("commit");
        assert!(ok, "{place}: {out}\n{commit}");
        let after = sections(&r);
        let tree = r.system().running().unwrap();
        let (again, _) = r.system().prepare(&tree, &tree).unwrap();
        assert!(again.is_empty(), "{place}: a second commit changes files");
        // notes about more than one section
        let told = |start: &str| found.notes.kept.iter().any(|n| n.starts_with(start));
        let ipv6 = [
            "ip6assign",
            "ip6addr",
            "ip6hint",
            "ra",
            "dhcpv6",
            "disabled",
        ];
        for (label, old) in &before {
            if before.iter().filter(|(l, _)| l == label).count() > 1 {
                continue;
            }
            let after = after.iter().find(|(l, _)| l == label);
            if label.starts_with("firewall") && told("firewall: all of it") {
                let new = after.map(|(_, s)| &s.options);
                assert_eq!(Some(&old.options), new, "{place}: {label}\n{out}");
            }
            // there they mean nothing
            let elsewhere = ["firewall", "network device", "wireless"];
            let is_network = !elsewhere.iter().any(|e| label.starts_with(e));
            if is_network && told("network: IPv6:") {
                for o in ipv6.iter().filter(|o| !old.values(o).is_empty()) {
                    let new = after.map(|(_, s)| s.values(o));
                    assert_eq!(Some(old.values(o)), new, "{place}: {label}: {o}\n{out}");
                }
            }
        }
        for (label, old) in &before {
            if before.iter().filter(|(l, _)| l == label).count() > 1 {
                continue;
            }
            let new = after.iter().find(|(l, _)| l == label);
            let new = new.map(|(_, s)| s);
            for note in &found.notes.kept {
                let why = match note.strip_prefix(label.as_str()) {
                    Some("") => "",
                    Some(rest) if rest.starts_with(": ") => &rest[2..],
                    _ => continue,
                };
                let words: Vec<&str> = why.split([':', ',']).map(str::trim).collect();
                let one = |o: &String| words.contains(&o.as_str());
                let named: Vec<&String> = old.options.keys().filter(|o| one(o)).collect();
                if label.starts_with("dhcp") && (why.starts_with("DHCP") || old.kind == "dnsmasq") {
                    continue;
                }
                let new = new.unwrap_or_else(|| panic!("{place}: {note}, but it is gone\n{out}"));
                let options: Vec<&String> = match named.is_empty() {
                    true => old.options.keys().collect(),
                    false => named,
                };
                // IPv6 of the same section may end, which another note tells
                let ipv6 = format!("{label}: router advertisements and DHCPv6");
                let has_ended = found.notes.lost.contains(&ipv6);
                let ended = |o: &str| has_ended && ["ra", "dhcpv6"].contains(&o);
                for o in options.into_iter().filter(|o| !ended(o)) {
                    assert_eq!(old.values(o), new.values(o), "{place}: {note}: {o}\n{out}");
                }
            }
        }
        fs::remove_dir_all(&r.dir).unwrap();
    }
    assert!(refused * 3 < rounds, "{refused} of {rounds} were refused");
}

/// Settings that have no effect in OpenWrt have none after the import.
#[test]
fn options_of_other_protocols_are_left_alone() {
    let more = "
config interface 'lte'
	option device 'eth2'
	option proto 'dhcp'
	option gateway '192.168.1.9'

config interface 'dmz'
	option device 'eth3'
	option proto 'static'
	option ipaddr '10.5.0.1/24'
	option gateway '10.5.0.9'
	option metric '20'
";
    let Some(mut r) = plain_rig(&[("network", more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    assert!(kept(&out).contains(&"network.lte: gateway"), "{out}");
    let tree = r.ok("compare commands");
    assert!(!tree.contains("next-hop 192.168.1.9"), "{tree}");
    has(
        &mut r,
        &["protocols static route 0.0.0.0/0 next-hop 10.5.0.9 distance '20'"],
    );
}

#[test]
fn two_pppoe_connections_keep_their_sections() {
    let one = |id: &str| {
        format!(
            "\nconfig interface '{id}'\n\toption device 'eth2'\n\toption proto 'pppoe'\n\t\
             option username '{id}'\n\toption password 'x'\n\toption ipv6 '0'\n"
        )
    };
    let Some(mut r) = plain_rig(&[("network", &(one("first") + &one("second")))]) else {
        return;
    };
    r.ok("import configuration");
    r.ok("commit");
    assert_eq!(r.uci("network", "first", "username"), "first");
    assert_eq!(r.uci("network", "second", "username"), "second");
    assert_eq!(r.file("network").matches("'pppoe'").count(), 2);
}

/// A bridge gets another name, which a device of OpenWrt on it would not know.
#[test]
fn a_bridge_below_another_device_stays() {
    let more = "
config device
	option type 'macvlan'
	option ifname 'br-lan'
	option name 'mac0'
";
    let Some(mut r) = plain_rig(&[("network", more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    assert!(kept(&out).contains(&"network.lan: device 'br-lan'"));
    r.ok("commit");
    assert!(r.file("network").contains("option name 'br-lan'"));
}

/// Peers as LuCI makes them.
#[test]
fn peers_of_luci_are_imported() {
    let more = "
config wireguard_wg0
	option description 'peer3'
	option public_key 'aTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg='
	option private_key 'YAnz5TF+lXXJte14tji3zlMNq+hd2rYUIgJBgB3fBmk='
	list allowed_ips '10.9.0.77/28'

config wireguard_wg0
	option public_key 'bTIBA5rboUvnH4htodjb6e697QjLERt1NAB4mZqp8Dg='
	list allowed_ips '10.9.0.3'
";
    let more = NETWORK_MORE.to_string() + more;
    let Some(mut r) = plain_rig(&[("network", &more)]) else {
        return;
    };
    r.ok("import configuration");
    has(
        &mut r,
        &[
            "interfaces wireguard wg0 peer peer3 allowed-ips '10.9.0.64/28'",
            "interfaces wireguard wg0 peer peer4 allowed-ips '10.9.0.3/32'",
        ],
    );
}

/// Of a list where one value is expected, none may get lost.
#[test]
fn a_list_is_not_shortened() {
    let more = FIREWALL_MORE.replace(
        "\toption src_dport '8080'\n",
        "\toption src_dport '8080'\n\tlist src_ip '198.51.100.1'\n\tlist src_ip '198.51.100.2'\n",
    );
    let more = [("network", NETWORK_MORE), ("firewall", more.as_str())];
    let Some(mut r) = plain_rig(&more) else {
        return;
    };
    let out = r.ok("import configuration");
    assert!(lost(&out)
        .iter()
        .any(|n| n.starts_with("firewall redirect 'Web'") && n.contains("src_ip")));
    assert!(!r.ok("compare commands").contains("nat destination"));
}

/// A commit removes an address of a host that the configuration has, too.
#[test]
fn hosts_with_the_same_address_are_told() {
    let more = "
config host
	list mac '02:00:00:00:00:05'
	list mac '02:00:00:00:00:08'
	option ip '192.168.1.5'
	option name 'both'

config host
	option name 'nas'
	option mac '02:00:00:00:00:05'
	option ip '192.168.1.5'
";
    let Some(mut r) = plain_rig(&[("dhcp", more)]) else {
        return;
    };
    let out = r.ok("import configuration");
    let note = "dhcp host 'both': 'nas' has the same address";
    assert!(lost(&out).contains(&note), "{out}");
    r.ok("commit");
    assert_eq!(r.file("dhcp").matches("192.168.1.5'").count(), 1);
}

/// Home WiFi in the bridge, visitors in a network of their own, and what
/// NetCLI cannot do.
#[test]
fn wifi_is_imported() {
    let network = "
config interface 'guest'
	option proto 'static'
	option ipaddr '192.168.60.1'
	option netmask '255.255.255.0'
";
    let Some(mut r) = plain_rig(&[("network", network)]) else {
        return;
    };
    let wireless = WIRELESS
        .replace("'HE20'\n", "'HE20'\n\toption country 'UA'\n")
        .replace("channel '1'", "channel '11'")
        + WIRELESS_MORE;
    fs::write(r.env.paths.uci("wireless"), &wireless).unwrap();
    let out = r.ok("import configuration");
    let notes = kept(&out).join("\n");
    assert!(
        notes.contains("wireless.office: encryption 'wpa2'"),
        "{out}"
    );
    assert!(notes.contains("wireless.home: ieee80211r"), "{out}");
    has(
        &mut r,
        &[
            "interfaces bridge br0 member interface wlan0",
            "interfaces wireless wlan0 radio 'radio0'",
            "interfaces wireless wlan0 security mode 'wpa2'",
            "interfaces wireless wlan0 security passphrase 'a secret'",
            "interfaces wireless wlan1 address '192.168.60.1/24'",
            "interfaces wireless wlan1 isolate-stations",
            "interfaces wireless wlan1 ssid 'Visitors'",
            "system wireless country-code 'UA'",
            "system wireless radio radio0 channel '11'",
        ],
    );
    let out = r.ok("commit");
    assert!(!out.contains("open to everybody"), "{out}");
    assert_eq!(r.uci("wireless", "home", "ieee80211r"), "1");
    assert_eq!(r.uci("wireless", "home", "network"), "lan");
    assert_eq!(r.uci("wireless", "visitors", "network"), "guest");
    assert_eq!(r.uci("wireless", "office", "disabled"), "");
    assert!(r.uci("wireless", "office", "ifname").is_empty());
    assert!(!r.file("wireless").contains("netcli_wlan"));
    assert!(r.ok("commit").contains("no changes"));
}

/// The bridge of the guests has no cable, only their WiFi.
#[test]
fn a_bridge_with_only_wifi_is_imported() {
    let Some(mut r) = grown_rig() else { return };
    let wireless = format!("{WIRELESS}{WIRELESS_MORE}");
    fs::write(r.env.paths.uci("wireless"), wireless).unwrap();
    r.ok("import configuration");
    has(
        &mut r,
        &[
            "interfaces bridge br1 address '192.168.50.1/24'",
            "interfaces bridge br1 member interface wlan1",
            "firewall zone guest interface 'br1'",
        ],
    );
    r.ok("commit");
    assert_eq!(r.uci("network", "guest", "device"), "br1");
    assert_eq!(r.uci("wireless", "visitors", "network"), "guest");
}
