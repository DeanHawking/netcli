//! The commands about rules and tracked connections.
use super::connections::connections;
use super::show;
use crate::cli::command::{command, Call, Command};
use crate::config::address::Family;
use crate::output::Done;
use crate::show::table;

pub const COMMANDS: &[Command] = &[
    command!(["reset" "conntrack"], "Forget all tracked connections", Run(reset_conntrack)),
    command!(["reset" "conntrack" "now"], "Without asking", Run(reset_conntrack)),
    command!(["show" "conntrack" "table" "ipv4"], "Show the tracked IPv4 connections", Run(|c| conntrack(c, Family::V4))),
    command!(["show" "conntrack" "table" "ipv6"], "Show the tracked IPv6 connections", Run(|c| conntrack(c, Family::V6))),
    command!(["show" "firewall"], "Show firewall rules and their counters", Run(rules)),
    command!(["show" "nat" "destination" "rules"], "Show destination NAT rules and their counters", Run(nat_destination)),
    command!(["show" "nat" "source" "rules"], "Show source NAT rules and their counters", Run(nat_source)),
];

/// The rules of the firewall and of NAT.
const RULES: [&str; 5] = ["nft", "list", "table", "inet", "fw4"];

fn rules(c: &Call) -> Done {
    table(c.env, &RULES, show::firewall)
}

fn nat_source(c: &Call) -> Done {
    table(c.env, &RULES, show::nat_source)
}

fn nat_destination(c: &Call) -> Done {
    table(c.env, &RULES, show::nat_destination)
}

fn conntrack(c: &Call, family: Family) -> Done {
    let argv = ["cat", "/proc/net/nf_conntrack"];
    table(c.env, &argv, |text| connections(text, family))
}

fn reset_conntrack(c: &Call) -> Done {
    let question = "The router forgets all connections, and some will break. Continue?";
    if c.asks() && !c.env.confirm(question, false)? {
        return Ok(String::new());
    }
    let r = c.env.runner.run(&["conntrack", "-F"]);
    r.success.then(String::new).ok_or(r.stderr)
}
