//! WiFi as `/etc/config/wireless`.
//!
//! The radios are there already: OpenWrt writes a `wifi-device` for each that
//! it finds. NetCLI sets its options only if the tree has something about the
//! radio, or had. A network is a `wifi-iface`. One that OpenWrt has with the
//! same name on the same radio is taken over with the options that NetCLI does
//! not know.
mod radios;

pub use radios::{default_width, is_radio, warnings, width};

use crate::config::tree::{at, value, Node};
use crate::features::interfaces::{interfaces, members, section_name, Interface, InterfaceKind};
use crate::uci::{on, Edits, Section};
use radios::{band, is_off};

/// Modes in the tree, and `encryption` of OpenWrt.
pub const ENCRYPTIONS: [(&str, &str); 4] = [
    ("owe", "owe"),
    ("wpa2", "psk2"),
    ("wpa2-wpa3", "sae-mixed"),
    ("wpa3", "sae"),
];

fn is_network(s: &Section) -> bool {
    s.kind == "wifi-iface"
}

/// The WiFi networks of a tree.
pub fn wireless(tree: &Node) -> Vec<Interface<'_>> {
    let mut all = interfaces(tree);
    all.retain(|i| i.kind == InterfaceKind::Wireless);
    all
}

pub fn is_station(config: &Node) -> bool {
    value(config, "type") == Some("station")
}

pub fn translate(e: &mut Edits, network: &[Section], tree: &Node) -> Result<(), String> {
    let networks = wireless(tree);
    for i in &networks {
        check(i, tree).map_err(|why| format!("[{}] {why}", i.path))?;
    }
    let sections = e.sections;
    let owners = assign(sections, &networks);
    for (i, owner) in networks.iter().zip(&owners) {
        let has_name = |s: &&Section| is_network(s) && s.is("ifname", &i.name);
        let mut others = sections.iter().filter(has_name);
        if let Some(s) = others.find(|s| !owner.is_some_and(|o| o.id == s.id)) {
            return Err(format!(
                "[{}] '{}' in /etc/config/wireless has this name already",
                i.path, s.id
            ));
        }
    }
    for radio in sections.iter().filter(|s| is_radio(s)) {
        let mut on = networks.iter().filter(|i| !i.disabled);
        let is_used = on.any(|i| value(i.config, "radio") == Some(&radio.id));
        radios::translate(e, radio, tree, is_used);
        if is_used && is_off(radio) {
            // what was silent with the radio stays silent
            let others = sections.iter().filter(|s| is_network(s) && !s.marked());
            let others = others.filter(|s| s.is("device", &radio.id));
            for s in others.filter(|s| !owners.iter().flatten().any(|o| o.id == s.id)) {
                e.option(&s.id, "disabled", &["1"]);
            }
        }
    }
    for (i, owner) in networks.iter().zip(&owners) {
        let radio = value(i.config, "radio").unwrap_or_default();
        // a radio that is gone does not stop the rest: `warnings` tells it
        if let Some(radio) = sections.iter().find(|s| is_radio(s) && s.id == radio) {
            let place = place(i, network, tree);
            wifi(e, i, *owner, &place, band(radio, tree));
        }
    }
    for s in sections.iter().filter(|s| is_network(s) && s.marked()) {
        let is_left = !owners.iter().flatten().any(|o| o.id == s.id);
        if is_left && s.id.starts_with("netcli_") {
            e.delete(&s.id);
        } else if is_left {
            // not deleted: it is OpenWrt's own, and may be taken over again
            e.option(&s.id, "disabled", &["1"]);
        }
    }
    Ok(())
}

/// What a network cannot do.
fn check(i: &Interface, tree: &Node) -> Result<(), String> {
    let has = |path: &str| at(i.config, path).is_some();
    for option in ["radio", "ssid"] {
        if !has(option) {
            return Err(format!("'{option}' must be set"));
        }
    }
    let mode = value(i.config, "security mode");
    match (mode, has("security passphrase")) {
        (Some("owe"), true) => return Err("'security mode owe' has no passphrase".into()),
        (Some("owe") | None, _) | (_, true) => {}
        _ => return Err("'security passphrase' must be set".into()),
    }
    if !is_station(i.config) {
        return Ok(());
    }
    for option in ["disable-broadcast-ssid", "isolate-stations"] {
        if has(option) {
            return Err(format!("'{option}' is for an access point"));
        }
    }
    if let Some(m) = members(tree).iter().find(|m| m.port == i.name) {
        return Err(format!("a station cannot be a member of {}", m.bridge));
    }
    Ok(())
}

/// The present section of each network.
fn assign<'a>(sections: &'a [Section], networks: &[Interface]) -> Vec<Option<&'a Section>> {
    let own = |i: &Interface| {
        let mut all = sections.iter().filter(|s| is_network(s) && s.marked());
        all.find(|s| s.is("ifname", &i.name))
    };
    let mut found: Vec<Option<&Section>> = networks.iter().map(own).collect();
    for (n, i) in networks.iter().enumerate() {
        if found[n].is_some() {
            continue;
        }
        let is = |s: &Section, option: &str| {
            value(i.config, option).is_some_and(|wanted| {
                let option = if option == "radio" { "device" } else { option };
                s.is(option, wanted)
            })
        };
        let same = |s: &&Section| {
            let same_name = is(s, "radio") && is(s, "ssid") && s.is("mode", mode(i.config));
            is_network(s) && !s.marked() && same_name
        };
        let is_free = |s: &&Section| !found.iter().flatten().any(|f| f.id == s.id);
        found[n] = sections.iter().filter(same).find(is_free);
    }
    found
}

fn mode(config: &Node) -> &'static str {
    match is_station(config) {
        true => "sta",
        false => "ap",
    }
}

/// The section of `/etc/config/network` that the clients are in.
fn place(i: &Interface, network: &[Section], tree: &Node) -> String {
    let members = members(tree);
    let member = members.iter().find(|m| m.port == i.name);
    let name = member.map_or(i.name.clone(), |m| m.network());
    section_name(network, tree, &name)
}

fn wifi(e: &mut Edits, i: &Interface, owner: Option<&Section>, network: &str, band: &str) {
    let id = owner.map_or(format!("netcli_{}", i.name), |s| s.id.clone());
    if owner.is_none() {
        e.create(&id, "wifi-iface");
    }
    let config = i.config;
    let passphrase = value(config, "security passphrase");
    let security = value(config, "security mode").or(match (passphrase, band) {
        (None, _) => None,
        // nothing older is allowed there
        (_, "6g") => Some("wpa3"),
        _ => Some("wpa2-wpa3"),
    });
    let mut known = ENCRYPTIONS.iter();
    let encryption = known.find(|(mode, _)| Some(*mode) == security);
    let encryption = encryption.map_or("none", |(_, name)| name);
    let options: [(&str, &[&str]); 11] = [
        ("device", &[value(config, "radio").unwrap_or_default()]),
        ("mode", &[mode(config)]),
        ("ssid", &[value(config, "ssid").unwrap_or_default()]),
        ("network", &[network]),
        ("ifname", &[&i.name]),
        ("encryption", &[encryption]),
        ("key", passphrase.as_slice()),
        ("hidden", on(config.get("disable-broadcast-ssid").is_some())),
        ("isolate", on(config.get("isolate-stations").is_some())),
        ("disabled", on(i.disabled)),
        ("netcli", &["1"]),
    ];
    for (option, values) in options {
        e.option(&id, option, values);
    }
}
