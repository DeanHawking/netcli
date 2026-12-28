//! WiFi with the real `uci`.
use crate::apply::tests::*;
use std::fs;

const NET: &str = "set interfaces wireless wlan0";

/// `radio0` offers a network that is in the bridge of the LAN.
fn wifi_rig() -> Option<Rig> {
    let mut r = rig()?.booted();
    for line in [
        "delete interfaces ethernet eth0 address",
        "set interfaces bridge br0 address 192.168.1.1/24",
        "set interfaces bridge br0 member interface eth0",
        "set interfaces bridge br0 member interface wlan0",
        "set interfaces wireless wlan0 radio radio0",
        "set interfaces wireless wlan0 ssid Home",
        "set interfaces wireless wlan0 security passphrase 'a secret'",
        "set system wireless country-code UA",
    ] {
        r.ok(line);
    }
    Some(r)
}

fn wireless(r: &Rig, id: &str, option: &str) -> String {
    r.uci("wireless", id, option)
}

#[test]
fn a_network_in_a_bridge() {
    let Some(mut r) = wifi_rig() else { return };
    let out = r.ok("commit");
    assert!(!out.contains("WARNING"), "{out}");
    for (option, value) in [
        ("device", "radio0"),
        ("mode", "ap"),
        ("ssid", "Home"),
        ("network", "lan"),
        ("ifname", "wlan0"),
        ("encryption", "sae-mixed"),
        ("key", "a secret"),
        ("disabled", ""),
    ] {
        assert_eq!(wireless(&r, "netcli_wlan0", option), value, "{option}");
    }
    assert_eq!(wireless(&r, "radio0", "country"), "UA");
    // netifd adds it to the bridge, not we
    assert!(!r.file("network").contains("wlan0"));
    // what OpenWrt has found out stays
    assert_eq!(wireless(&r, "radio0", "channel"), "1");
    assert_eq!(wireless(&r, "radio0", "htmode"), "HE20");
    assert_eq!(wireless(&r, "default_radio0", "disabled"), "1");
    assert!(r
        .fake
        .log
        .lock()
        .unwrap()
        .contains(&"network reload".into()));

    r.ok("delete interfaces wireless");
    r.ok("delete interfaces bridge br0 member interface wlan0");
    r.ok("delete system wireless");
    r.ok("commit");
    let left = r.file("wireless");
    assert!(
        !left.contains("netcli") && !left.contains("country"),
        "{left}"
    );
    assert_eq!(left.trim(), WIRELESS.trim());
}

#[test]
fn a_network_of_its_own() {
    let Some(mut r) = wifi_rig() else { return };
    r.ok("delete interfaces bridge br0 member interface wlan0");
    let out = r.ok("commit");
    assert!(out.contains("the clients of wlan0 reach nothing"), "{out}");
    r.ok(&format!("{NET} address 192.168.50.1/24"));
    let out = r.ok("commit");
    assert!(!out.contains("WARNING"), "{out}");
    let id = wireless(&r, "netcli_wlan0", "network");
    assert_eq!(r.uci("network", &id, "ipaddr"), "192.168.50.1/24");
}

#[test]
fn radios_have_settings() {
    let Some(mut r) = wifi_rig() else { return };
    r.ok("set system wireless radio radio0 channel 6");
    r.ok("set system wireless radio radio0 channel-width 40");
    r.ok("set system wireless radio radio1 channel-width 160");
    r.ok("set system wireless radio radio1 transmit-power 20");
    r.ok("commit");
    assert_eq!(wireless(&r, "radio0", "channel"), "6");
    assert_eq!(wireless(&r, "radio0", "htmode"), "HE40");
    assert_eq!(wireless(&r, "radio1", "channel"), "auto");
    assert_eq!(wireless(&r, "radio1", "htmode"), "HE160");
    assert_eq!(wireless(&r, "radio1", "txpower"), "20");

    r.ok("set system wireless radio radio0 disable");
    r.ok("delete system wireless radio radio0 channel");
    let out = r.ok("commit");
    assert!(out.contains("wlan0 is off"), "{out}");
    assert_eq!(wireless(&r, "radio0", "disabled"), "1");
    r.ok("delete system wireless radio radio0");
    r.ok("commit");
    assert_eq!(wireless(&r, "radio0", "disabled"), "");
    assert_eq!(wireless(&r, "radio0", "channel"), "auto");
}

#[test]
fn what_cannot_work_is_refused() {
    let Some(mut r) = wifi_rig() else { return };
    r.ok("commit");
    let delete = "delete interfaces wireless wlan0";
    for (line, why) in [
        (format!("{delete} ssid"), "'ssid' must be set"),
        (format!("{delete} radio"), "'radio' must be set"),
        (
            format!("{NET} radio radio7"),
            "this router has radio0, radio1",
        ),
        (
            "set system wireless radio radio7 channel 1".into(),
            "there is no 'radio7'",
        ),
        (format!("{NET} security mode owe"), "has no passphrase"),
        (format!("{NET} type station"), "cannot be a member of br0"),
        (
            "set interfaces bridge br0 enable-vlan".into(),
            "'native-vlan' must be set",
        ),
        (
            "set interfaces bridge br0 member interface wlan1".into(),
            "wlan1 is not configured",
        ),
    ] {
        r.ok(&line);
        let out = r.err("commit");
        assert!(out.contains(why), "{line}: {out}");
        r.ok("discard");
    }
    r.err(&format!("{NET} security passphrase short"));
    r.err(&format!("{NET} ssid {}", "x".repeat(33)));
    r.err("set system wireless country-code Ukraine");
}

#[test]
fn what_is_dangerous_is_told() {
    let Some(mut r) = wifi_rig() else { return };
    r.ok("delete interfaces wireless wlan0 security");
    r.ok("delete system wireless");
    let out = r.ok("commit");
    assert!(out.contains("wlan0 is open to everybody"), "{out}");
    assert!(out.contains("country-code"), "{out}");
}

/// Enabling a radio must not put OpenWrt's open network on the air.
#[test]
fn others_on_a_silent_radio_stay_silent() {
    let Some(mut r) = wifi_rig() else { return };
    let text = WIRELESS.replace("\toption disabled '1'\n", "");
    let text = text.replacen("'HE20'\n", "'HE20'\n\toption disabled '1'\n", 1);
    fs::write(r.env.paths.uci("wireless"), text).unwrap();
    r.ok("commit");
    assert_eq!(wireless(&r, "radio0", "disabled"), "");
    assert_eq!(wireless(&r, "default_radio0", "disabled"), "1");
    assert_eq!(wireless(&r, "default_radio1", "disabled"), "");
}

/// It keeps what NetCLI does not know, and is switched off when it goes.
#[test]
fn a_present_network_is_taken_over() {
    let Some(mut r) = wifi_rig() else { return };
    let more = "\nconfig wifi-iface 'mine'\n\toption device 'radio0'\n\toption mode 'ap'\n\t\
                option ssid 'Home'\n\toption ieee80211r '1'\n\toption encryption 'psk2'\n\t\
                option key 'old secret'\n\toption network 'lan'\n";
    fs::write(r.env.paths.uci("wireless"), format!("{WIRELESS}{more}")).unwrap();
    r.ok("commit");
    assert_eq!(wireless(&r, "mine", "ieee80211r"), "1");
    assert_eq!(wireless(&r, "mine", "key"), "a secret");
    assert!(!r.file("wireless").contains("netcli_wlan0"));
    r.ok(&format!("{NET} ssid Other"));
    r.ok("commit");
    assert_eq!(wireless(&r, "mine", "ssid"), "Other");
}

/// Two networks with one name would not work.
#[test]
fn a_name_is_used_once() {
    let Some(mut r) = wifi_rig() else { return };
    let named = "'Cafe'\n\toption ifname 'wlan0'\n";
    let text = WIRELESS.replacen("'OpenWrt'\n", named, 1);
    fs::write(r.env.paths.uci("wireless"), text).unwrap();
    let out = r.err("commit");
    assert!(
        out.contains("'default_radio0' in /etc/config/wireless"),
        "{out}"
    );
    r.ok(&format!("{NET} ssid Cafe"));
    r.ok("commit");
    assert_eq!(wireless(&r, "default_radio0", "key"), "a secret");
}

#[test]
fn it_needs_a_program() {
    let Some(mut r) = wifi_rig() else { return };
    fs::remove_file(r.env.paths.root.join("usr/sbin/hostapd")).unwrap();
    let out = r.err("commit");
    assert!(out.contains("wpad-basic-mbedtls"), "{out}");
}

#[test]
fn secrets_are_hidden() {
    let Some(mut r) = wifi_rig() else { return };
    let out = r.ok("show interfaces | strip-private");
    assert!(!out.contains("a secret") && !out.contains("Home"), "{out}");
}

/// Its section goes along, so nobody has the address twice.
#[test]
fn a_network_moves_into_a_bridge() {
    let Some(mut r) = wifi_rig() else { return };
    r.ok("delete interfaces bridge br0 member interface wlan0");
    r.ok(&format!("{NET} address 192.168.50.1/24"));
    r.ok("commit");
    r.ok("delete interfaces wireless wlan0 address");
    r.ok("set interfaces bridge br1 address 192.168.50.1/24");
    r.ok("set interfaces bridge br1 member interface wlan0");
    r.ok("commit");
    let network = r.file("network");
    assert_eq!(network.matches("192.168.50.1").count(), 1, "{network}");
    let id = wireless(&r, "netcli_wlan0", "network");
    assert_eq!(r.uci("network", &id, "device"), "br1");
}
