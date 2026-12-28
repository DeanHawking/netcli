//! What WiFi networks are called in the tree.
use crate::config::interfaces::is_wireless;
use crate::uci::{Options, Section};

/// The WiFi networks that are switched on, and their names.
pub fn wireless_names(wireless: &[Section]) -> Vec<(&Section, String)> {
    let is_off = |s: &Section| Options::of(s).is_on("disabled", false);
    let is_radio = |s: &&Section, id: &str| s.kind == "wifi-device" && s.id == id && !is_off(s);
    let has_radio = |s: &&Section| {
        let mut radios = s.values("device").iter();
        radios.any(|id| wireless.iter().any(|r| is_radio(&r, id)))
    };
    let all = wireless.iter().filter(|s| s.kind == "wifi-iface");
    let on = all.filter(|s| !is_off(s)).filter(has_radio);
    // no other section may have the name, or one of the two does not work
    let is_taken = |name: &String| wireless.iter().any(|s| s.is("ifname", name));
    let mut free = (0..).map(|n| format!("wlan{n}")).filter(|n| !is_taken(n));
    on.filter_map(|s| {
        let present = s.values("ifname").first();
        let own = present.filter(|n| is_wireless(n)).cloned();
        Some((s, own.or_else(|| free.next())?))
    })
    .collect()
}

/// Those that have a network of their own instead of being in a bridge.
pub(super) fn networks<'a>(network: &'a [Section], wireless: &[Section]) -> Vec<(&'a str, String)> {
    let names = wireless_names(wireless);
    let mut found = Vec::new();
    for s in network.iter().filter(|s| s.kind == "interface") {
        let mut own = names.iter().filter(|(w, _)| w.is("network", &s.id));
        if let (true, Some((_, name)), None) =
            (s.values("device").is_empty(), own.next(), own.next())
        {
            found.push((s.id.as_str(), name.clone()));
        }
    }
    found
}
