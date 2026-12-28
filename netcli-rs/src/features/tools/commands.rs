//! The commands, and the arguments of the programs behind them.
use crate::cli::command::{command, Command, Rest, Token};
use crate::cli::options::{flag, value, Options};
use crate::cli::parser::Match;
use crate::config::param::{CustomType, ParamType};

const HOST: Token = Token::Param {
    name: "host",
    ty: ParamType::Destination,
};
const LOGIN: Token = Token::Param {
    name: "login",
    ty: ParamType::Custom(&CustomType {
        is_valid: is_login,
        help: &[(
            "<[user@]host>",
            "User and host; the user is root by default",
        )],
        names: None,
    }),
};
const FROM: Token = Token::Param {
    name: "from",
    ty: PLACE,
};
const TO: Token = Token::Param {
    name: "to",
    ty: PLACE,
};
const URL: Token = Token::Param {
    name: "url",
    ty: ParamType::Custom(&CustomType {
        is_valid: is_url,
        help: &[("<URL>", "http:// or https://")],
        names: None,
    }),
};
const FILE: Token = Token::Param {
    name: "file",
    ty: ParamType::Path,
};
const SERVER: Token = Token::Param {
    name: "server",
    ty: ParamType::Destination,
};

const PLACE: ParamType = ParamType::Custom(&CustomType {
    is_valid: |s| ParamType::Path.matches(s),
    help: &[
        ("<file>", "File on this router"),
        ("<[user@]host:file>", "File on another machine"),
    ],
    names: None,
});

const PING_OPTIONS: Token = Token::Rest(Rest::Options(PING));
const SCP_OPTIONS: Token = Token::Rest(Rest::Options(SCP));
const SSH_OPTIONS: Token = Token::Rest(Rest::Options(SSH));
const TRACE_OPTIONS: Token = Token::Rest(Rest::Options(TRACEROUTE));

pub const COMMANDS: &[Command] = &[
    command!(
        ["ash"],
        "Open the shell of OpenWrt; 'exit' comes back",
        Watch(ash)
    ),
    command!(["nslookup" HOST], "Look up a name in the DNS", Watch(nslookup)),
    command!(["nslookup" HOST SERVER], "Ask this DNS server", Watch(nslookup)),
    command!(["ping" HOST], "Ping a host until Ctrl-C", Watch(ping)),
    command!(["ping" HOST PING_OPTIONS], "Ping a host until Ctrl-C", Watch(ping)),
    command!(["scp" FROM TO], "Copy a file from or to another machine", Watch(scp)),
    command!(["scp" FROM TO SCP_OPTIONS], "Copy a file from or to another machine", Watch(scp)),
    command!(["ssh" LOGIN], "Log in to another machine", Watch(ssh)),
    command!(["ssh" LOGIN SSH_OPTIONS], "Log in to another machine", Watch(ssh)),
    command!(
        ["top"],
        "Show the busiest programs until Ctrl-C",
        Watch(top)
    ),
    command!(["traceroute" HOST], "Show the way to a host", Watch(traceroute)),
    command!(["traceroute" HOST TRACE_OPTIONS], "Show the way to a host", Watch(traceroute)),
    command!(["wget" URL], "Download a file", Watch(wget)),
    command!(["wget" URL "to" FILE], "Download to this file", Watch(wget)),
];

const PORT: ParamType = ParamType::Number(1, 65_535, &[("<1-65535>", "Port number")]);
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
        PORT,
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

const SSH: Options = Options(&[
    value(
        "identity",
        &["-i"],
        ParamType::Path,
        "Private key (default ~/.ssh/id_dropbear)",
    ),
    value("port", &["-p"], PORT, "Port of the server (default 22)"),
    value(
        "source-address",
        &["-b"],
        ParamType::Ip,
        "Connect from this address",
    ),
]);

const SCP: Options = Options(&[
    value(
        "identity",
        &["-i"],
        ParamType::Path,
        "Private key (default ~/.ssh/id_dropbear)",
    ),
    value("port", &["-P"], PORT, "Port of the server (default 22)"),
    flag("recursive", &["-r"], "Copy a directory with its contents"),
]);

fn is_login(s: &str) -> bool {
    let (user, host) = s.split_once('@').unwrap_or(("root", s));
    ParamType::Word.matches(user) && ParamType::Destination.matches(host)
}

fn is_url(s: &str) -> bool {
    let rest = ["http://", "https://"]
        .iter()
        .find_map(|p| s.strip_prefix(p));
    rest.is_some_and(|r| {
        !r.is_empty() && !r.contains(|c: char| c.is_whitespace() || c.is_control())
    })
}

/// A program, its options, and the parameters that were typed.
fn program(name: &str, options: Vec<String>, m: &Match, params: &[&str]) -> Vec<String> {
    let params = params.iter().filter_map(|p| m.param(p)).map(String::from);
    let name = std::iter::once(name.to_string());
    name.chain(options).chain(params).collect()
}

fn nslookup(m: &Match, _: bool) -> Result<Vec<String>, String> {
    Ok(program("nslookup", Vec::new(), m, &["host", "server"]))
}

fn scp(m: &Match, _: bool) -> Result<Vec<String>, String> {
    Ok(program("scp", SCP.arguments(&m.rest)?, m, &["from", "to"]))
}

fn ssh(m: &Match, _: bool) -> Result<Vec<String>, String> {
    Ok(program("ssh", SSH.arguments(&m.rest)?, m, &["login"]))
}

fn ash(_: &Match, interactive: bool) -> Result<Vec<String>, String> {
    match interactive {
        true => Ok(["ash", "-l"].map(String::from).into()),
        false => Err("The shell needs a terminal".into()),
    }
}

fn top(_: &Match, interactive: bool) -> Result<Vec<String>, String> {
    // it would never end in a script
    let argv: &[&str] = match interactive {
        true => &["top"],
        false => &["top", "-b", "-n", "1"],
    };
    Ok(argv.iter().map(|a| a.to_string()).collect())
}

fn wget(m: &Match, _: bool) -> Result<Vec<String>, String> {
    let to = m.param("file").map(|f| vec!["-O".to_string(), f.into()]);
    Ok(program("wget", to.unwrap_or_default(), m, &["url"]))
}

/// `ping` in a script would otherwise never end.
const PINGS_IN_SCRIPT: &str = "3";

fn ping(m: &Match, interactive: bool) -> Result<Vec<String>, String> {
    let options = PING.arguments(&m.rest)?;
    let ends = options.iter().any(|a| a == "-c" || a == "-w");
    let mut all = Vec::new();
    if !interactive && !ends {
        all.extend(["-c", PINGS_IN_SCRIPT].map(String::from));
    }
    all.extend(options);
    Ok(program("ping", all, m, &["host"]))
}

fn traceroute(m: &Match, _: bool) -> Result<Vec<String>, String> {
    Ok(program(
        "traceroute",
        TRACEROUTE.arguments(&m.rest)?,
        m,
        &["host"],
    ))
}
