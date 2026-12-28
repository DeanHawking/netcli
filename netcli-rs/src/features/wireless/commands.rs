//! The commands about WiFi. `show interfaces wireless` itself is in
//! `interfaces`.
use super::show;
use crate::cli::command::{command, Call, Command, Token};
use crate::config::param::ParamType;
use crate::output::Done;
use crate::show::{json, ubus};

const WLAN: Token = Token::Param {
    name: "interface",
    ty: ParamType::WirelessName,
};

pub const COMMANDS: &[Command] = &[
    command!(["show" "interfaces" "wireless" "info"], "Show name, channel and encryption of the networks", Run(info)),
    command!(["show" "interfaces" "wireless" WLAN "scan"], "Show the networks of others", Run(scan)),
    command!(["show" "interfaces" "wireless" WLAN "stations"], "Show the clients", Run(stations)),
    command!(["show" "system" "wireless"], "Show the radios", Run(radios)),
];

fn info(c: &Call) -> Done {
    json(c.env, &["iwinfo", "-j"], show::info)
}

fn scan(c: &Call) -> Done {
    json(
        c.env,
        &["iwinfo", "-j", c.param("interface"), "scan"],
        show::scan,
    )
}

fn stations(c: &Call) -> Done {
    json(
        c.env,
        &["iwinfo", "-j", c.param("interface"), "assoclist"],
        show::stations,
    )
}

fn radios(c: &Call) -> Done {
    ubus(c.env, "network.wireless", "status", show::radios)
}
