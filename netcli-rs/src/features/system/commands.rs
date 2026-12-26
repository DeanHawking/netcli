//! The commands about the router itself, and tools.
use super::status;
use crate::cli::command::SessionAction::Restart;
use crate::cli::command::{command, Call, Command, Rest, Token};
use crate::cli::options::{flag, value, Options};
use crate::cli::parser::Match;
use crate::config::param::ParamType;
use crate::output::Done;
use crate::show::{plain, ubus};

const HOST: Token = Token::Param {
    name: "host",
    ty: ParamType::Destination,
};

const PING_OPTIONS: Token = Token::Rest(Rest::Options(PING));
const TRACE_OPTIONS: Token = Token::Rest(Rest::Options(TRACEROUTE));

pub const COMMANDS: &[Command] = &[
    command!(["monitor" "log"], "Follow the system log until Ctrl-C", Watch(follow_log)),
    command!(["ping" HOST], "Ping a host until Ctrl-C", Watch(ping)),
    command!(["ping" HOST PING_OPTIONS], "Ping a host until Ctrl-C", Watch(ping)),
    command!(
        ["poweroff"],
        "Switch the router off",
        Run(|c| power(c, "poweroff"))
    ),
    command!(["poweroff" "now"], "Without asking", Run(|c| power(c, "poweroff"))),
    command!(
        ["reboot"],
        "Restart the router",
        Run(|c| power(c, "reboot"))
    ),
    command!(["reboot" "now"], "Without asking", Run(|c| power(c, "reboot"))),
    command!(["restart" "ntp"], "Restart the NTP service", Session(Restart("service ntp", "sysntpd"))),
    command!(["restart" "ssh"], "Restart the SSH server", Session(Restart("service ssh", "dropbear"))),
    command!(["show" "date"], "Show the clock of the router", Run(|c| plain(c.env, &["date"]))),
    command!(["show" "log"], "Show what the services have logged", Run(|c| plain(c.env, &["logread"]))),
    command!(["show" "system"], "Show model, release, load and memory", Run(status)),
    command!(["show" "system" "json"], "Show model, release, load and memory as raw JSON", Run(board)),
    command!(["show" "version"], "Show the versions of the software", Run(version)),
    command!(["traceroute" HOST], "Show the way to a host", Watch(traceroute)),
    command!(["traceroute" HOST TRACE_OPTIONS], "Show the way to a host", Watch(traceroute)),
];

const SECONDS: ParamType = ParamType::Number(1, 86_400, &[("<1-86400>", "Seconds")]);
const HOPS: ParamType = ParamType::Number(1, 255, &[("<1-255>", "Number of routers")]);

const PING: Options = Options(&[
    flag(
        "adaptive",
        &["-A"],
        "Send the next packet as soon as an answer comes",
    ),
    value(
        "count",
        &["-c"],
        ParamType::Number(1, 1_000_000, &[("<1-1000000>", "Packets")]),
        "Send so many packets",
    ),
    value("deadline", &["-w"], SECONDS, "Stop after this time"),
    value(
        "interface",
        &["-I"],
        ParamType::InterfaceName,
        "Send through this interface",
    ),
    value("interval", &["-i"], SECONDS, "Time between packets"),
    flag("ipv4", &["-4"], "Only use IPv4"),
    flag("ipv6", &["-6"], "Only use IPv6"),
    flag("quiet", &["-q"], "Only print the summary"),
    value(
        "size",
        &["-s"],
        ParamType::Number(0, 65_507, &[("<0-65507>", "Bytes")]),
        "Data in each packet (default 56)",
    ),
    value(
        "source-address",
        &["-I"],
        ParamType::Ip,
        "Send from this address",
    ),
    value("ttl", &["-t"], HOPS, "How many routers a packet may pass"),
]);

const TRACEROUTE: Options = Options(&[
    flag(
        "bypass",
        &["-r"],
        "Send directly, without the routing table",
    ),
    flag("do-not-fragment", &["-F"], "Do not fragment the packets"),
    value(
        "first-ttl",
        &["-f"],
        HOPS,
        "Start at this router (default 1)",
    ),
    value(
        "interface",
        &["-i"],
        ParamType::InterfaceName,
        "Send through this interface",
    ),
    flag("no-resolve", &["-n"], "Do not look up names"),
    value(
        "port",
        &["-p"],
        ParamType::Number(1, 65_535, &[("<1-65535>", "Port number")]),
        "First destination port (default 33434)",
    ),
    value(
        "source-address",
        &["-s"],
        ParamType::Ip,
        "Send from this address",
    ),
    value(
        "tos",
        &["-t"],
        ParamType::Number(0, 255, &[("<0-255>", "Value of the TOS field")]),
        "TOS field of the packets",
    ),
    value("ttl", &["-m"], HOPS, "Stop after so many routers"),
]);

/// `ping` in a script would otherwise never end.
const PINGS_IN_SCRIPT: &str = "3";

fn ping(m: &Match, interactive: bool) -> Result<Vec<String>, String> {
    let options = PING.arguments(&m.rest)?;
    let ends = options.iter().any(|a| a == "-c" || a == "-w");
    let mut argv = vec!["ping".to_string()];
    if !interactive && !ends {
        argv.extend(["-c", PINGS_IN_SCRIPT].map(String::from));
    }
    argv.extend(options);
    argv.extend(m.param("host").map(String::from));
    Ok(argv)
}

fn traceroute(m: &Match, _: bool) -> Result<Vec<String>, String> {
    let mut argv = vec!["traceroute".to_string()];
    argv.extend(TRACEROUTE.arguments(&m.rest)?);
    argv.extend(m.param("host").map(String::from));
    Ok(argv)
}

fn follow_log(_: &Match, _: bool) -> Result<Vec<String>, String> {
    Ok(["logread", "-l", "10", "-f"].map(String::from).into())
}

fn version(c: &Call) -> Done {
    ubus(c.env, "system", "board", status::version)
}

fn board(c: &Call) -> Done {
    plain(c.env, &["ubus", "call", "system", "board"])
}

fn status(c: &Call) -> Done {
    ubus(c.env, "system", "board", |board| {
        // without this, only uptime, load and memory are missing
        let info = c.env.runner.run(&["ubus", "call", "system", "info"]);
        status::system(board, info.success.then_some(info.stdout.as_str()))
    })
}

/// `reboot` or `poweroff`.
fn power(c: &Call, verb: &str) -> Done {
    if c.asks() {
        let question = format!("{}Really {verb} the router?", (c.unsaved)());
        if !c.env.confirm(&question, false)? {
            return Ok(String::new());
        }
    }
    let r = c.env.runner.run(&[verb]);
    match r.success {
        true => Ok(format!("The system will {verb} now\n")),
        false => Err(r.stderr),
    }
}
