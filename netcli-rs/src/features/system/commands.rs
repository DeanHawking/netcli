//! The commands about the router itself.
use super::status;
use crate::cli::command::SessionAction::Restart;
use crate::cli::command::{command, Call, Command};
use crate::cli::parser::Match;
use crate::output::Done;
use crate::show::{plain, ubus};

pub const COMMANDS: &[Command] = &[
    command!(["monitor" "log"], "Follow the system log until Ctrl-C", Watch(follow_log)),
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
    command!(["show" "system" "connections"], "Show open ports and connections of the router itself", Run(|c| plain(c.env, &["netstat", "-tunap"]))),
    command!(["show" "system" "json"], "Show model, release, load and memory as raw JSON", Run(board)),
    command!(["show" "system" "processes"], "Show the programs that run", Run(|c| plain(c.env, &["top", "-b", "-n", "1"]))),
    command!(["show" "system" "storage"], "Show the space on the disks", Run(|c| plain(c.env, &["df", "-h"]))),
    command!(["show" "version"], "Show the versions of the software", Run(version)),
];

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
