//! `interfaces wireless`: the networks; `system wireless`: the radios.
use super::check::radios;
use crate::config::param::{CustomType, ParamType};
use crate::config::schema::{flag, leaf, node, tag, Schema};
use crate::system::runner::Env;

/// The name that OpenWrt gives to a radio.
const RADIO: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| ParamType::Label.matches(s),
    help: &[("<radioN>", "Radio of this router")],
    names: Some(|env: &Env, _| radios(env)),
});

const SSID: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| (1..=32).contains(&s.len()) && !s.chars().any(char::is_control),
    help: &[(
        "<text>",
        "Up to 32 characters, quoted if it contains spaces",
    )],
    names: None,
});

const PASSPHRASE: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| (8..=63).contains(&s.len()) && s.bytes().all(|b| (b' '..=b'~').contains(&b)),
    help: &[("<text>", "8 to 63 characters without accents")],
    names: None,
});

const COUNTRY: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase()),
    help: &[("<XX>", "Two capital letters, such as DE or UA")],
    names: None,
});

const CHANNEL: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| s == "auto" || ParamType::Number(1, 233, &[]).matches(s),
    help: &[("auto", "The best one"), ("<1-233>", "Number")],
    names: None,
});

pub const TREE: &[Schema] = &[
    node(
        "interfaces",
        "Network interfaces",
        &[tag(
            "wireless",
            "WiFi network",
            ParamType::WirelessName,
            NETWORK,
        )],
    ),
    node(
        "system",
        "System settings",
        &[node(
            "wireless",
            "Radios",
            &[
                leaf(
                    "country-code",
                    "Country whose rules for channels and power apply",
                    COUNTRY,
                ),
                tag("radio", "Radio", RADIO, RADIO_SETTINGS),
            ],
        )],
    ),
];

const NETWORK: &[Schema] = &[
    flag("disable-broadcast-ssid", "Hide the name of the network"),
    flag("isolate-stations", "Keep the clients from each other"),
    leaf("radio", "Radio of the network", RADIO),
    node(
        "security",
        "Encryption; without it the network is open",
        &[
            leaf(
                "mode",
                "Kind of encryption (default wpa2-wpa3 with a passphrase)",
                ParamType::OneOf(&[
                    ("owe", "Encrypted without a passphrase"),
                    ("wpa2", "For old clients"),
                    ("wpa2-wpa3", "Each client takes the best it knows"),
                    ("wpa3", "The safest"),
                ]),
            ),
            leaf("passphrase", "Password of the network", PASSPHRASE),
        ],
    ),
    leaf("ssid", "Name of the network", SSID),
    leaf(
        "type",
        "Offer the network or join it (default access-point)",
        ParamType::OneOf(&[
            ("access-point", "Offer the network"),
            ("station", "Join the network of another router"),
        ]),
    ),
];

const RADIO_SETTINGS: &[Schema] = &[
    leaf(
        "band",
        "Band, if the radio has several",
        ParamType::OneOf(&[("2g", "2.4 GHz"), ("5g", "5 GHz"), ("6g", "6 GHz")]),
    ),
    leaf("channel", "Channel (default auto)", CHANNEL),
    leaf(
        "channel-width",
        "Width of the channel (default 20 in the 2.4 GHz band, else 80)",
        ParamType::OneOf(&[
            ("160", "MHz"),
            ("20", "MHz"),
            ("320", "MHz"),
            ("40", "MHz"),
            ("80", "MHz"),
        ]),
    ),
    flag("disable", "Switch the radio off"),
    leaf(
        "transmit-power",
        "Strongest signal (default: what the country allows)",
        ParamType::Number(0, 36, &[("<0-36>", "dBm")]),
    ),
];
