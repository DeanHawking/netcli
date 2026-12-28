//! Tables of radios, networks and clients. `None` if the text is not as
//! expected: it is then shown as it is.
use crate::show::columns::{table, uptime};
use crate::system::json::{flag, list, parse, text, Value};

/// `iwinfo -j`: the networks of this router.
pub fn info(json: &str) -> Option<String> {
    let root = parse(json)?;
    let rows = root.as_arr()?.iter().map(|n| {
        // without a channel the network is not on the air
        let channel = word(n, "channel");
        let is_on = channel != "0";
        // `iwinfo` only knows it for access points, and says `none`
        let encryption = match text(n, "mode") {
            Some("Client") => "-".into(),
            _ => word(n, "encryption"),
        };
        vec![
            word(n, "iface"),
            printable(text(n, "ssid").unwrap_or("-")),
            word(n, "mode"),
            if is_on { channel } else { "off".into() },
            word(n, "htmode"),
            word(n, "signal"),
            encryption,
        ]
    });
    let rows: Vec<_> = rows.collect();
    let names = [
        "Interface",
        "SSID",
        "Mode",
        "Channel",
        "Width",
        "Signal",
        "Encryption",
    ];
    Some(or(&names, &rows, "No WiFi network is on"))
}

/// `iwinfo -j <interface> assoclist`
pub fn stations(json: &str) -> Option<String> {
    let root = parse(json)?;
    let rows = root.as_obj()?.iter().map(|(mac, s)| {
        let rate = |way| s.get(way).map_or("-".into(), |w| word(w, "bitrate"));
        let idle = s.get("inactive_time").and_then(Value::as_u64);
        vec![
            mac.clone(),
            word(s, "signal"),
            rate("rx"),
            rate("tx"),
            idle.map_or("-".into(), |ms| uptime(ms / 1000)),
        ]
    });
    let rows: Vec<_> = rows.collect();
    let names = ["Station", "Signal", "RX Mbit/s", "TX Mbit/s", "Idle"];
    Some(or(&names, &rows, "No clients"))
}

/// `iwinfo -j <interface> scan`, the strongest first
pub fn scan(json: &str) -> Option<String> {
    let root = parse(json)?;
    let mut cells: Vec<&Value> = root.as_arr()?.iter().collect();
    let signal = |c: &Value| c.get("dbm").and_then(Value::as_f64).unwrap_or(f64::MIN);
    cells.sort_by(|a, b| signal(b).total_cmp(&signal(a)));
    let rows = cells.iter().map(|c| {
        let crypto = c.get("crypto").map_or(&[][..], |k| list(k, "key_mgmt"));
        let crypto: Vec<_> = crypto.iter().filter_map(Value::as_str).collect();
        vec![
            word(c, "bssid"),
            printable(text(c, "ssid").unwrap_or("(hidden)")),
            word(c, "band"),
            word(c, "channel"),
            word(c, "dbm"),
            match crypto[..] {
                [] => "none".into(),
                _ => crypto.join(", "),
            },
        ]
    });
    let rows: Vec<_> = rows.collect();
    let names = ["BSSID", "SSID", "GHz", "Channel", "Signal", "Encryption"];
    Some(or(&names, &rows, "No networks"))
}

/// `ubus call network.wireless status`
pub fn radios(json: &str) -> Option<String> {
    let root = parse(json)?;
    let rows = root.as_obj()?.iter().map(|(name, radio)| {
        let state = match radio {
            r if flag(r, "disabled") => "disabled",
            r if flag(r, "up") => "up",
            r if flag(r, "retry_setup_failed") => "failed",
            _ => "down",
        };
        let set = |key| radio.get("config").map_or("-".into(), |c| word(c, key));
        let networks = list(radio, "interfaces").iter();
        let networks: Vec<_> = networks.filter_map(|i| text(i, "ifname")).collect();
        vec![
            name.clone(),
            state.into(),
            set("band"),
            set("channel"),
            set("htmode"),
            set("country"),
            networks.join(" "),
        ]
    });
    let rows: Vec<_> = rows.collect();
    let names = [
        "Radio",
        "State",
        "Band",
        "Channel",
        "Width",
        "Country",
        "Interfaces",
    ];
    Some(or(&names, &rows, "No WiFi radio"))
}

fn or(names: &[&str], rows: &[Vec<String>], nothing: &str) -> String {
    match rows {
        [] => format!("{nothing}\n"),
        _ => table(names, rows),
    }
}

/// A text or a number.
fn word(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::Str(s)) if !s.is_empty() => s.clone(),
        Some(Value::Num(n)) => n.to_string(),
        _ => "-".into(),
    }
}

/// Others choose the names of their networks: none may move the cursor.
fn printable(ssid: &str) -> String {
    ssid.chars()
        .map(|c| if c.is_control() { '?' } else { c })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_tables() {
        let json = r#"[{"iface": "wlan0", "ssid": "Home", "mode": "Master", "channel": 6,
            "htmode": "HE20", "signal": -40, "encryption": "WPA-PSK SAE (CCMP)"}]"#;
        assert_eq!(
            info(json)
                .unwrap()
                .lines()
                .last()
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>(),
            ["wlan0", "Home", "Master", "6", "HE20", "-40", "WPA-PSK", "SAE", "(CCMP)"]
        );
        let off = json.replace("6,", "0,");
        assert!(info(&off).unwrap().contains(" off "));
        let client = json.replace("Master", "Client");
        assert!(!info(&client).unwrap().contains("WPA-PSK"));
        assert_eq!(info("[ ]").unwrap(), "No WiFi network is on\n");
        assert_eq!(info("{"), None);

        let json = r#"{"02:00:00:00:00:01": {"signal": -50, "inactive_time": 61000,
            "rx": {"bitrate": "54.0"}, "tx": {"bitrate": "unknown"}}}"#;
        let out = stations(json).unwrap();
        assert!(out.contains("54.0") && out.contains("-50"), "{out}");
        assert_eq!(stations("{ }").unwrap(), "No clients\n");
    }

    #[test]
    fn foreign_names_are_harmless() {
        let json = r#"[{"bssid": "A", "ssid": "weak", "band": "2.4", "channel": 1, "dbm": -90},
            {"bssid": "B", "ssid": "x\u001b[2J", "band": "2.4", "channel": 1, "dbm": -30,
             "crypto": {"key_mgmt": ["WPA PSK", "SAE"]}}, {"bssid": "C", "dbm": -95}]"#;
        let out = scan(json).unwrap();
        assert!(!out.contains('\x1b'));
        assert!(
            out.find("x?[2J").unwrap() < out.find("weak").unwrap(),
            "{out}"
        );
        assert!(
            out.contains("WPA PSK, SAE") && out.contains("(hidden)"),
            "{out}"
        );
    }

    #[test]
    fn radios_have_a_state() {
        let json = r#"{"radio0": {"up": true, "disabled": false,
            "config": {"band": "2g", "channel": "auto", "htmode": "HE20"},
            "interfaces": [{"ifname": "wlan0"}, {"section": "off"}]},
            "radio1": {"up": false, "disabled": true}}"#;
        let out = radios(json).unwrap();
        let line = |n: usize| {
            out.lines()
                .nth(n)
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
        };
        let last = out.lines().count() - 1;
        assert_eq!(
            line(last - 1),
            ["radio0", "up", "2g", "auto", "HE20", "-", "wlan0"]
        );
        assert_eq!(line(last)[..2], ["radio1", "disabled"]);
    }
}
