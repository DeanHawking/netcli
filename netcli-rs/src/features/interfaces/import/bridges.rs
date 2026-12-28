//! Bridges of OpenWrt.
use super::ports::port_path;
use super::*;

/// A bridge of OpenWrt and its name in the tree.
pub(super) struct Bridge<'a> {
    pub section: &'a Section,
    pub old: &'a str,
    /// `br0`
    pub new: String,
    pub settings: Settings,
    is_empty: bool,
    /// Options that end with a commit.
    pub lost: Vec<&'a str>,
}

/// The bridges that can be in the tree.
pub(super) fn bridges<'a>(network: &'a [Section], into: &mut Import) -> Vec<Bridge<'a>> {
    let own = |s: &&Section| s.kind == "device" && s.is("type", "bridge");
    let names: Vec<&str> = network
        .iter()
        .filter(own)
        .filter_map(|s| s.values("name").first().map(String::as_str))
        .collect();
    let is_ours = |name: &str| {
        let number = name.strip_prefix("br").and_then(|n| n.parse::<u16>().ok());
        number.is_some_and(|n| name == format!("br{n}"))
    };
    let mut free = (0..).map(|n| format!("br{n}"));
    let mut found: Vec<Bridge> = Vec::new();
    for s in network.iter().filter(own) {
        let o = Options::of(s);
        let Some(old) = o.one("name") else { continue };
        let new = match is_ours(old) {
            true => old.to_string(),
            false => {
                let taken = |n: &String| names.contains(&n.as_str());
                free.find(|n| !taken(n)).unwrap_or_default()
            }
        };
        match bridge(network, &o, old, &new) {
            // tried out on a tree of its own
            Ok(settings) => match into.fits(&settings) {
                Ok(()) => {
                    o.skip(&["type", "bridge_empty", "vlan_filtering"]);
                    found.push(Bridge {
                        section: s,
                        old,
                        new,
                        settings,
                        is_empty: o.all("ports").is_empty(),
                        lost: o.rest(),
                    });
                }
                Err(why) => into.notes.keep(PACKAGE, s, &why),
            },
            Err(why) => into.notes.keep(PACKAGE, s, &why),
        }
    }
    found.retain(|b| is_free(network, b));
    found
}

/// A bridge gets another name, so nothing that stays behind may need it.
fn is_free(network: &[Section], bridge: &Bridge) -> bool {
    let of_kind = |kind: &'static str| network.iter().filter(move |s| s.kind == kind);
    let is_on_it = |s: &Section| {
        let mut below = ["ifname", "ports"].iter().flat_map(|o| s.values(o));
        below.any(|v| v.split_whitespace().any(|d| d == bridge.old))
    };
    if of_kind("device").any(is_on_it) {
        return false;
    }
    let vlan = format!("{}.", bridge.old);
    let uses = |s: &&Section| {
        let device = s.values("device").first();
        device.is_some_and(|d| d == bridge.old || d.starts_with(&vlan))
    };
    let mut users = of_kind("interface")
        .filter(uses)
        .filter(|s| !uci6::is_client(s));
    let Some(user) = users.next() else {
        return true;
    };
    // one without ports is found again by its address
    let is_found = !bridge.is_empty || user.is("proto", "static");
    let is_known = ["static", "dhcp", "none"]
        .iter()
        .any(|p| user.is("proto", p));
    is_found && is_known && user.is("device", bridge.old) && users.next().is_none()
}

fn bridge(network: &[Section], o: &Options, old: &str, new: &str) -> Result<Settings, String> {
    let has_vlans = |s: &Section| s.kind == "bridge-vlan" && s.is("device", old);
    if o.is_on("vlan_filtering", false) || network.iter().any(has_vlans) {
        return Err("VLANs of a bridge are not imported".into());
    }
    let path = format!("interfaces bridge {new}");
    let mut settings = Settings::default();
    settings.flag(&path);
    for port in o.all("ports") {
        if port.contains('.') {
            settings.flag(&port_path(network, port)?);
        }
        settings.add(&format!("{path} member interface"), port);
    }
    if o.is_on("stp", false) {
        settings.flag(&format!("{path} stp"));
    }
    if let Some(mtu) = o.one("mtu") {
        settings.add(&format!("{path} mtu"), mtu);
    }
    Ok(settings)
}
