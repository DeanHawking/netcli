//! The radios: `wifi-device`.
use super::{is_station, wireless};
use crate::config::tree::{at, instances, value, Node};
use crate::uci::{on, Edits, Options, Section};

/// On the radios whose country is that of the tree.
const COUNTRY_MARK: &str = "netcli_country";

pub fn is_radio(s: &Section) -> bool {
    s.kind == "wifi-device"
}

pub(super) fn is_off(s: &Section) -> bool {
    Options::of(s).is_on("disabled", false)
}

/// The band that a radio works in with this tree.
pub(super) fn band<'a>(radio: &'a Section, tree: &'a Node) -> &'a str {
    let wanted = at(tree, &format!("system wireless radio {}", radio.id));
    let present = radio.values("band").first().map_or("", String::as_str);
    wanted.and_then(|w| value(w, "band")).unwrap_or(present)
}

/// `is_used`: a network needs it.
pub(super) fn translate(e: &mut Edits, s: &Section, tree: &Node, is_used: bool) {
    let config = at(tree, &format!("system wireless radio {}", s.id));
    let is_managed = config.is_some() || s.marked();
    let get = |option| config.and_then(|c| value(c, option));
    if is_managed {
        let band = band(s, tree);
        let known = (!band.is_empty()).then_some(band);
        e.option(&s.id, "band", known.as_slice());
        e.option(&s.id, "channel", &[get("channel").unwrap_or("auto")]);
        e.option(&s.id, "txpower", get("transmit-power").as_slice());
        let present = s.values("htmode").first().map_or("", String::as_str);
        e.option(
            &s.id,
            "htmode",
            &[&htmode(present, band, get("channel-width"))],
        );
        e.option(&s.id, "netcli", on(config.is_some()));
    }
    if is_managed || is_used {
        let is_off = config.is_some_and(|c| c.get("disable").is_some());
        if is_off != self::is_off(s) {
            e.option(&s.id, "disabled", on(is_off));
        }
    }
    let country = value_at(tree, "system wireless country-code");
    if country.is_some() || s.is(COUNTRY_MARK, "1") {
        e.option(&s.id, "country", country.as_slice());
        e.option(&s.id, COUNTRY_MARK, on(country.is_some()));
    }
}

fn value_at<'a>(tree: &'a Node, path: &str) -> Option<&'a str> {
    let (above, leaf) = path.rsplit_once(' ')?;
    value(at(tree, above)?, leaf)
}

/// `HE80`: the generation, which OpenWrt has found out, and the width in MHz.
fn split(htmode: &str) -> (&str, &str) {
    let digits = htmode.trim_end_matches(['+', '-']);
    let generation = digits.trim_end_matches(|c: char| c.is_ascii_digit());
    match generation {
        "HT" | "VHT" | "HE" | "EHT" => (generation, &digits[generation.len()..]),
        // NOHT, or nothing
        _ => ("HT", "20"),
    }
}

/// Width of a radio that has no setting.
pub fn default_width(htmode: &str, band: &str) -> &'static str {
    match (split(htmode).0, band) {
        (_, "2g" | "") => "20",
        ("HT", _) => "40",
        _ => "80",
    }
}

/// Width of a radio now.
pub fn width(htmode: &str) -> &str {
    split(htmode).1
}

/// The mode for a width. One that has it already stays, such as `HT40+`.
fn htmode(present: &str, band: &str, wanted: Option<&str>) -> String {
    let (generation, now) = split(present);
    let wanted = wanted.unwrap_or(default_width(present, band));
    // there is no VHT in the 2.4 GHz band
    let is_wrong = band == "2g" && generation == "VHT";
    if now == wanted && !is_wrong && !present.is_empty() {
        return present.into();
    }
    let generation = if is_wrong { "HT" } else { generation };
    format!("{generation}{wanted}")
}

/// What only the radios can tell.
pub fn warnings(sections: &[Section], _: &[Section], tree: &Node) -> Vec<String> {
    let mut found = Vec::new();
    let country = value_at(tree, "system wireless country-code");
    let mut without_country = Vec::new();
    let networks = wireless(tree);
    for i in networks.iter().filter(|i| !i.disabled) {
        let name = value(i.config, "radio").unwrap_or_default();
        let Some(radio) = sections.iter().find(|s| is_radio(s) && s.id == name) else {
            found.push(format!("{} does not work: there is no {name}", i.name));
            continue;
        };
        let band = band(radio, tree);
        let mode = value(i.config, "security mode");
        if band == "6g" && !matches!(mode, None | Some("wpa3" | "owe")) {
            found.push(format!(
                "{} does not work: the 6 GHz band of {name} needs 'security mode' wpa3 or owe",
                i.name
            ));
        }
        let has_country = radio
            .values("country")
            .iter()
            .any(|c| !c.is_empty() && c != "00");
        let is_ours = radio.is(COUNTRY_MARK, "1");
        if country.is_none() && (!has_country || is_ours) && !is_station(i.config) {
            without_country.push(i.name.as_str());
        }
    }
    if !without_country.is_empty() {
        found.push(format!(
            "{} may be weak or not work at all: set 'system wireless country-code'",
            without_country.join(", ")
        ));
    }
    for (radio, config) in instances(tree, "system wireless radio") {
        let Some(s) = sections.iter().find(|s| is_radio(s) && s.id == radio) else {
            found.push(format!("there is no {radio}"));
            continue;
        };
        let (htmode, band) = (s.values("htmode").first(), band(s, tree));
        let generation = htmode.map_or("HT", |h| split(h).0);
        let width = value(config, "channel-width").and_then(|w| w.parse::<u32>().ok());
        let most = match (generation, band) {
            ("HT", _) | (_, "2g") => 40,
            ("EHT", "6g") => 320,
            _ => 160,
        };
        if width.is_some_and(|w| w > most) {
            found.push(format!(
                "{radio} does not work: its channels are {most} MHz wide at most"
            ));
        }
    }
    found
}
