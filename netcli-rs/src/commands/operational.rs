//! The commands of operational mode that are about the configuration.
use crate::cli::command::SessionAction::*;
use crate::cli::command::{command, Command, Token};

const REVISION: Token = Token::Param {
    name: "n",
    ty: super::REVISION,
};

const OLDER: Token = Token::Param {
    name: "m",
    ty: super::REVISION,
};

pub const COMMANDS: &[Command] = &[
    command!(
        ["configure"],
        "Start changing the configuration",
        Session(Configure)
    ),
    command!(["exit"], "Leave NetCLI", Session(Quit)),
    command!(["logout"], "Leave NetCLI", Session(Quit)),
    command!(["show" "configuration"], "Show the running configuration", Session(ShowConfiguration { commands: false })),
    command!(["show" "configuration" "commands"], "Show the running configuration as set commands", Session(ShowConfiguration { commands: true })),
    command!(["show" "system" "commit"], "Show the commit log", Session(ShowCommits)),
    command!(["show" "system" "commit" "diff" REVISION], "Show what a commit changed", Session(ShowCommitDiff)),
    command!(["show" "system" "commit" "file" REVISION], "Show a revision of the configuration", Session(ShowCommitFile)),
    command!(["show" "system" "commit" "file" REVISION "compare" OLDER], "Compare it with an older revision", Session(ShowCommitCompare { commands: false })),
    command!(["show" "system" "commit" "file" REVISION "compare" OLDER "commands"], "The same as set and delete commands", Session(ShowCommitCompare { commands: true })),
];
