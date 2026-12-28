//! IPv6 is taken as a whole: once the tree has some of it, the rest of
//! OpenWrt's is switched off.
use super::*;

/// What to ask for if OpenWrt leaves it to the provider.
const PREFIX_LENGTH: u32 = 56;

/// They bring a prefix that NetCLI could not give to its networks.
const TUNNELS: [&str; 3] = ["6in4", "6rd", "6to4"];

pub(super) fn import(present: &Present, taken: &[Taken], into: &mut Import) {
    let network = present.sections(PACKAGE);
    let is_there = |s: &&Section| {
        let on = !Options::of(s).is_on("disabled", false);
        let has = |o: &&str| !s.values(o).is_empty();
        on && (uci6::is_client(s) || ["ip6assign", "ip6addr", "ip6prefix"].iter().any(has))
    };
    let own = |s: &&Section| s.kind == "interface" && !s.is("device", "lo");
    if !network.iter().filter(own).any(|s| is_there(&s)) {
        return;
    }
    // looked at here, whatever comes of it
    for t in taken {
        t.options
            .skip(&["ip6addr", "ip6gw", "ip6assign", "ip6hint"]);
        t.options.skip(&["ip6ifaceid", "ip6class", "ip6prefix"]);
    }
    let found = translate(present, taken).and_then(|found| {
        into.set(&found.settings)?;
        Ok(found)
    });
    match found {
        Ok(found) => {
            into.notes.append(found.notes);
        }
        Err(why) => {
            // an address of WireGuard is enough to switch the rest off
            let list = match uci6::configured(&into.tree) {
                true => &mut into.notes.lost,
                false => &mut into.notes.kept,
            };
            list.push(format!("{PACKAGE}: IPv6: {why}"));
            for t in taken.iter().filter(|t| brings_ipv6(t)) {
                into.notes
                    .lose(PACKAGE, t.section, "IPv6 of the PPPoE connection");
            }
        }
    }
}

/// PPPoE asks for IPv6 unless told otherwise.
fn brings_ipv6(t: &Taken) -> bool {
    let is_on = !t.options.is_on("disabled", false) && !t.section.is("ipv6", "0");
    t.section.is("proto", "pppoe") && is_on
}

#[derive(Default)]
struct Ipv6 {
    settings: Settings,
    notes: Notes,
}

/// A DHCPv6 client and the interface it belongs to.
struct Client<'a> {
    /// `None` for the one that PPPoE brings along.
    options: Option<Options<'a>>,
    on: &'a Taken<'a>,
}

fn translate(present: &Present, taken: &[Taken]) -> Result<Ipv6, String> {
    let network = present.sections(PACKAGE);
    refuse_others(present, taken)?;
    let mut found = Ipv6::default();
    let clients = clients(network, taken, &mut found.notes)?;

    let mut wanted: Vec<(&Taken, Option<u32>)> = Vec::new();
    for t in taken {
        let own = match t.section.is("proto", "static") {
            true => t.section.values("ip6addr"),
            false => &[],
        };
        for address in own {
            for address in address.split_whitespace() {
                found.settings.add(&format!("{} address", t.path), address);
            }
        }
        let Some(length) = t.section.values("ip6assign").first() else {
            continue;
        };
        let hint = t.section.values("ip6hint").first();
        let number = hint.map(|h| u32::from_str_radix(h, 16));
        let number = number.transpose().map_err(|_| "'ip6hint'")?;
        wanted.push((t, number));
        if length != "64" {
            let why = format!("ip6assign {length}: routers behind this one get no prefix");
            found.notes.lose(PACKAGE, t.section, &why);
        }
    }

    let mut asking = Vec::new();
    for client in &clients {
        // a PPPoE connection has its address from the router advertisements
        let is_pppoe = client.on.section.is("proto", "pppoe");
        if one(client, "reqaddress") != Some("none") && !is_pppoe {
            let path = format!("{} address", client.on.path);
            found.settings.add(&path, "dhcpv6");
        } else {
            let path = format!("{} ipv6 address autoconf", client.on.path);
            found.settings.flag(&path);
        }
        if one(client, "reqprefix") != Some("no") {
            asking.push(client);
        }
        let Some(o) = &client.options else { continue };
        if o.is_on("norelease", false) {
            let path = format!("{} dhcpv6-options no-release", client.on.path);
            found.settings.flag(&path);
        }
        for option in ["peerdns", "defaultroute"] {
            // of PPPoE both have the same setting
            if !o.is_on(option, true) && !is_pppoe {
                found.notes.lose(PACKAGE, o.section, option);
            }
        }
        o.skip(&["proto", "device", "disabled"]);
        found.notes.keep_rest(PACKAGE, o);
    }
    match asking[..] {
        [] if wanted.is_empty() => {}
        [] => return Err("no DHCPv6 client asks for a prefix".into()),
        [client] => delegate(client, &wanted, &mut found.settings)?,
        _ => return Err("several DHCPv6 clients ask for a prefix".into()),
    }
    let globals = network.iter().find(|s| s.kind == "globals");
    let local = globals.and_then(|s| s.values("ula_prefix").first());
    if let (Some(local), false) = (local, wanted.is_empty()) {
        found.notes.lost.push(format!(
            "{PACKAGE}.globals: ula_prefix {local}: networks only get prefixes of the provider"
        ));
    }
    Ok(found)
}

/// An option of the client.
fn one<'a>(client: &Client<'a>, name: &'static str) -> Option<&'a str> {
    client.options.as_ref().and_then(|o| o.one(name))
}

/// IPv6 that NetCLI cannot take over and would switch off.
fn refuse_others(present: &Present, taken: &[Taken]) -> Result<(), String> {
    for s in present.sections(PACKAGE) {
        if s.kind != "interface" || s.is("device", "lo") || uci6::is_client(s) {
            continue;
        }
        if Options::of(s).is_on("disabled", false) {
            continue;
        }
        let is_taken = taken.iter().any(|t| t.section.id == s.id);
        let has = |o: &str| !s.values(o).is_empty();
        let is_tunnel = TUNNELS.iter().any(|p| s.is("proto", p));
        if !is_taken && (is_tunnel || has("ip6assign") || has("ip6addr")) {
            return Err(format!("'{}' is not imported", s.id));
        }
        for option in ["ip6prefix", "ip6class"] {
            if has(option) && !s.marked() {
                return Err(format!("'{}' has '{option}'", s.id));
            }
        }
        let id = s.values("ip6ifaceid").first().map_or("::1", String::as_str);
        if host(id).is_none() {
            return Err(format!("'{}' has ip6ifaceid '{id}'", s.id));
        }
    }
    for s in present.sections("dhcp") {
        for option in ["ra", "dhcpv6", "ndp"] {
            if let Some(mode) = s.values(option).first() {
                if ["relay", "hybrid"].contains(&mode.as_str()) {
                    return Err(format!("dhcp.{} has '{option} {mode}'", s.id));
                }
            }
        }
    }
    Ok(())
}

fn clients<'a>(
    network: &'a [Section],
    taken: &'a [Taken<'a>],
    notes: &mut Notes,
) -> Result<Vec<Client<'a>>, String> {
    let mut clients: Vec<Client> = Vec::new();
    let is_on = |s: &&Section| uci6::is_client(s) && !Options::of(s).is_on("disabled", false);
    let is_pppoe = |t: &&Taken| t.section.is("proto", "pppoe");
    for s in network.iter().filter(is_on) {
        let device = s.values("device").first().map_or("", String::as_str);
        let below = |t: &&Taken| t.section.is("device", device);
        // the port of the connection, or the one that has its VLAN
        let carries = |t: &Taken| {
            let on = t
                .section
                .values("device")
                .first()
                .map_or("", String::as_str);
            brings_ipv6(t) && (on == device || on.split('.').next() == Some(device))
        };
        let on = match device.strip_prefix('@') {
            Some(id) => taken.iter().find(|t| t.section.id == id),
            None if taken.iter().any(carries) => {
                notes.lose(PACKAGE, s, "the PPPoE connection brings IPv6 itself");
                continue;
            }
            None => taken.iter().find(|t| below(t) && !is_pppoe(t)),
        };
        let Some(on) = on else {
            return Err(format!("'{}' uses '{device}'", s.id));
        };
        if clients.iter().any(|c| c.on.name == on.name) {
            return Err(format!("{} has two DHCPv6 clients", on.name));
        }
        clients.push(Client {
            options: Some(Options::of(s)),
            on,
        });
    }
    for t in taken.iter().filter(|t| brings_ipv6(t)) {
        if !clients.iter().any(|c| c.on.name == t.name) {
            clients.push(Client {
                options: None,
                on: t,
            });
        }
    }
    Ok(clients)
}

/// Who gets which network of the prefix.
fn delegate(
    client: &Client,
    wanted: &[(&Taken, Option<u32>)],
    settings: &mut Settings,
) -> Result<(), String> {
    let path = format!("{} dhcpv6-options pd 0", client.on.path);
    let asked = one(client, "reqprefix").unwrap_or("auto");
    let length = match asked {
        "auto" => PREFIX_LENGTH,
        other => {
            let length = other.trim_start_matches('/').parse().ok();
            length.ok_or(format!("reqprefix '{other}'"))?
        }
    };
    settings.add(&format!("{path} length"), &length.to_string());
    let mut used: Vec<u32> = wanted.iter().filter_map(|(_, number)| *number).collect();
    for (t, number) in wanted {
        let number = number.unwrap_or_else(|| {
            let free = (0..).find(|n| !used.contains(n)).unwrap_or(0);
            used.push(free);
            free
        });
        let path = format!("{path} interface {}", t.name);
        settings.flag(&path);
        if number > 0 {
            settings.add(&format!("{path} sla-id"), &number.to_string());
        }
        let id = t.section.values("ip6ifaceid").first();
        // netifd takes ::1 if nothing is said
        if let Some(Some(host)) = host(id.map_or("::1", String::as_str)) {
            settings.add(&format!("{path} address"), &host.to_string());
        }
    }
    Ok(())
}

/// The number for `::1`, `Some(None)` for `eui64`.
fn host(id: &str) -> Option<Option<u32>> {
    if id == "eui64" {
        return Some(None);
    }
    let address = u128::from(id.parse::<std::net::Ipv6Addr>().ok()?);
    u32::try_from(address).ok().filter(|n| *n > 0).map(Some)
}
