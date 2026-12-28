//! The commands of configuration mode. What can be configured comes
//! from the features.
use crate::cli::command::SessionAction::*;
use crate::cli::command::{command, Command, Rest, Token};
use crate::config::param::ParamType;

/// What `commit` leaves in the history.
const COMMENT: Token = Token::Param {
    name: "comment",
    ty: ParamType::Text,
};

const MINUTES: Token = Token::Param {
    name: "minutes",
    ty: ParamType::Number(
        1,
        1440,
        &[("<1-1440>", "Minutes until automatic rollback (default 10)")],
    ),
};

const FILE: Token = Token::Param {
    name: "file",
    ty: ParamType::Path,
};

const BACK: Token = Token::Param {
    name: "n",
    ty: ParamType::Number(1, 20, &[("<1-20>", "Number of commits to go back")]),
};

const REVISION: Token = Token::Param {
    name: "n",
    ty: super::REVISION,
};

const OLDER: Token = Token::Param {
    name: "m",
    ty: super::REVISION,
};

const PATH: Token = Token::Rest(Rest::ExistingPath);
const NEW_PATH: Token = Token::Rest(Rest::NewPath);
const COMMENTED: Token = Token::Rest(Rest::Comment);
const COPY: Token = Token::Rest(Rest::Copy);
const OPERATIONAL: Token = Token::Rest(Rest::Operational);

pub const COMMANDS: &[Command] = &[
    command!(["comment" COMMENTED], "Put a remark on a part of the configuration", Session(Comment)),
    command!(
        ["commit"],
        "Apply the candidate configuration",
        Session(Commit)
    ),
    command!(["commit" "comment" COMMENT], "Comment for the commit log", Session(Commit)),
    command!(
        ["commit-confirm"],
        "Apply the candidate and roll back unless confirmed in time",
        Session(CommitConfirm)
    ),
    command!(["commit-confirm" MINUTES], "Apply the candidate and roll back unless confirmed in time", Session(CommitConfirm)),
    command!(["commit-confirm" "comment" COMMENT], "Comment for the commit log", Session(CommitConfirm)),
    command!(["commit-confirm" MINUTES "comment" COMMENT], "Comment for the commit log", Session(CommitConfirm)),
    command!(
        ["compare"],
        "Compare the candidate with the running configuration",
        Session(Compare { commands: false })
    ),
    command!(["compare" "commands"], "The same as set and delete commands", Session(Compare { commands: true })),
    command!(["compare" "saved"], "Compare the candidate with the saved configuration", Session(CompareSaved)),
    command!(["compare" REVISION], "Compare the candidate with revision N", Session(Compare { commands: false })),
    command!(["compare" REVISION "commands"], "The same as set and delete commands", Session(Compare { commands: true })),
    command!(["compare" REVISION OLDER], "Compare revision N with the older revision M", Session(Compare { commands: false })),
    command!(["compare" REVISION OLDER "commands"], "The same as set and delete commands", Session(Compare { commands: true })),
    command!(
        ["confirm"],
        "Keep the configuration of the last commit-confirm",
        Session(Confirm)
    ),
    command!(["copy" COPY], "Make a copy under another name", Session(Copy)),
    command!(["delete" PATH], "Remove a setting and all below it", Session(Delete)),
    command!(
        ["discard"],
        "Drop all changes since the last commit",
        Session(Discard)
    ),
    command!(["edit" NEW_PATH], "Work inside a part of the configuration", Session(Edit)),
    command!(["exit"], "Go to the top, from there leave", Session(Exit)),
    command!(["exit" "discard"], "Drop the changes and leave", Session(ExitDiscard)),
    command!(
        ["import" "configuration"],
        "Take the settings that OpenWrt has as candidate",
        Session(Import)
    ),
    command!(
        ["load"],
        "Take the saved configuration as candidate",
        Session(Load)
    ),
    command!(["load" FILE], "Take a file as candidate", Session(Load)),
    command!(["merge" FILE], "Add a configuration file to the candidate", Session(Merge)),
    command!(["rename" COPY], "Give an entry another name", Session(Rename)),
    command!(["rollback" BACK], "Load the configuration before the last N commits into the candidate", Session(Rollback)),
    command!(["rollback-soft" BACK], "The same as rollback, which needs no reboot here", Session(Rollback)),
    command!(["run" OPERATIONAL], "Use a command of operational mode", Session(Run)),
    command!(
        ["save"],
        "Save the running configuration for the next boot",
        Session(Save)
    ),
    command!(["save" FILE], "Save the running configuration to a file", Session(Save)),
    command!(["set" NEW_PATH], "Add a setting or change its value", Session(Set)),
    command!(["show"], "Show the candidate configuration", Session(Show)),
    command!(["show" PATH], "Show a part of the candidate configuration", Session(Show)),
    command!(["top"], "Go to the top of the configuration", Session(Top)),
    command!(["up"], "Go one level up", Session(Up)),
];
