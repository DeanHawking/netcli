//! `/etc/config/wireless` as settings of the tree.
use super::uci::{default_width, is_radio, width, ENCRYPTIONS};
use crate::config::schema::walk;
use crate::config::tree::{at, Node};
use crate::features::interfaces::{network, wireless_names, Network};
use crate::uci::{Import, Options, Present, Section, Settings};

const PACKAGE: &str = "wireless";

pub fn import(present: &Present, into: &mut Import) {
    let sections = present.sections(PACKAGE);
    let names = wireless_names(sections);
    let mut taken = Vec::new();
    for s in sections.iter().filter(|s| s.kind == "wifi-iface") {
        let Some((_, name)) = names.iter().find(|(n, _)| n.id == s.id) else {
            // stays switched off
            continue;
        };
        let options = Options::of(s);
        let found = wifi(&options, name, present, &into.tree);
        match found.and_then(|settings| into.set(&settings)) {
            Ok(()) => {
                taken.push(s);
                into.notes.keep_rest(PACKAGE, &options);
            }
            Err(why) => {
                // `interfaces` may have made it for the address
                forget(into, name);
                into.notes.keep(PACKAGE, s, &why);
            }
        }
    }
    let is_used = |radio: &Section| taken.iter().any(|s| s.is("device", &radio.id));
    let radios: Vec<_> = sections
        .iter()
        .filter(|s| is_radio(s) && is_used(s))
        .collect();
    let country = |s: &Section| s.values("country").first().cloned().unwrap_or_default();
    let countries: Vec<String> = radios.iter().map(|s| country(s)).collect();
    if let [first, rest @ ..] = &countries[..] {
        if !first.is_empty() && rest.iter().all(|c| c == first) {
            let mut settings = Settings::default();
            settings.add("system wireless country-code", first);
            // one that NetCLI does not know stays
            let _ = into.set(&settings);
        }
    }
    for s in radios {
        radio(s, into);
    }
    let known = ["wifi-iface", "wifi-device"];
    for s in sections
        .iter()
        .filter(|s| !known.contains(&s.kind.as_str()))
    {
        into.notes.keep(PACKAGE, s, "");
    }
}

fn forget(into: &mut Import, name: &str) {
    let schemas = into.schemas();
    if at(&into.tree, &format!("interfaces wireless {name}")).is_some() {
        if let Ok(place) = walk(schemas, &["interfaces", "wireless", name], true) {
            into.tree.delete(schemas, &place.path);
        }
    }
}

fn wifi(o: &Options, name: &str, present: &Present, tree: &Node) -> Result<Settings, String> {
    let path = format!("interfaces wireless {name}");
    let mut settings = Settings::default();
    match o.one("mode").unwrap_or_default() {
        "ap" => {}
        "sta" => settings.add(&format!("{path} type"), "station"),
        other => return Err(format!("mode '{other}'")),
    }
    let [radio] = o.all("device")[..] else {
        return Err("it is on several radios".into());
    };
    settings.add(&format!("{path} radio"), radio);
    settings.add(
        &format!("{path} ssid"),
        o.one("ssid").ok_or("it has no 'ssid'")?,
    );

    let encryption = o.one("encryption").unwrap_or("none");
    // what the others stand for anyway
    let plain = encryption
        .trim_end_matches("+ccmp")
        .trim_end_matches("+aes");
    let key = o.one("key").filter(|k| !k.is_empty());
    if plain != "none" {
        let mode = ENCRYPTIONS.iter().find(|(_, e)| *e == plain);
        let (mode, _) = mode.ok_or(format!("encryption '{encryption}'"))?;
        settings.add(&format!("{path} security mode"), mode);
        if *mode != "owe" {
            let key = key.ok_or("it has no 'key'")?;
            settings.add(&format!("{path} security passphrase"), key);
        }
    }
    for (option, setting) in [
        ("hidden", "disable-broadcast-ssid"),
        ("isolate", "isolate-stations"),
    ] {
        if o.is_on(option, false) {
            settings.flag(&format!("{path} {setting}"));
        }
    }
    o.skip(&["ifname", "disabled"]);

    let [id] = o.all("network")[..] else {
        return Err("it is not in one network".into());
    };
    match network(present.sections("network"), tree, id) {
        Network::Interface(to) if to == name => {}
        Network::Interface(to) if to.starts_with("br") && !to.contains('.') => {
            settings.flag(&format!("interfaces bridge {to} member interface {name}"));
        }
        _ => return Err(format!("network '{id}' is not imported with it")),
    }
    Ok(settings)
}

/// Only what differs from the defaults: a radio that is not in the tree stays
/// as it is.
fn radio(s: &Section, into: &mut Import) {
    let path = format!("system wireless radio {}", s.id);
    let o = Options::of(s);
    let mut settings = Settings::default();
    if let Some(channel) = o.one("channel").filter(|c| *c != "auto") {
        settings.add(&format!("{path} channel"), channel);
    }
    if let Some(power) = o.one("txpower") {
        settings.add(&format!("{path} transmit-power"), power);
    }
    let (htmode, band) = (o.one("htmode").unwrap_or_default(), o.one("band"));
    if width(htmode) != default_width(htmode, band.unwrap_or_default()) {
        settings.add(&format!("{path} channel-width"), width(htmode));
    }
    if let Err(why) = into.set(&settings) {
        into.notes.keep(PACKAGE, s, &why);
        return;
    }
    // how OpenWrt knows it
    o.skip(&[
        "type", "path", "phy", "radio", "macaddr", "disabled", "country",
    ]);
    o.skip(&["num_global_macaddr", "cell_density"]);
    into.notes.keep_rest(PACKAGE, &o);
}
