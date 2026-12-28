//! The data model of commands. The commands of the core are in
//! `src/commands/`, those of a feature with the feature.
use super::options::Options;
use super::parser::Match;
use crate::config::param::ParamType;
use crate::config::schema::Schema;
use crate::config::tree::Node;
use crate::output::Done;
use crate::system::runner::Env;

/// The two modes of the CLI, each with its commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Operational,
    Configuration,
}

/// One word of a command.
#[derive(Clone, Copy, Debug)]
pub enum Token {
    Literal(&'static str),
    Param {
        name: &'static str,
        ty: ParamType,
    },
    /// The rest of the line (at least one word). Always the last token.
    Rest(Rest),
}

#[derive(Clone, Copy, Debug)]
pub enum Rest {
    /// A path in the configuration tree that may not exist yet.
    NewPath,
    /// A path in the candidate configuration.
    ExistingPath,
    /// An operational command.
    Operational,
    /// `rule 10 to rule 20`: a tag instance and its new name.
    Copy,
    /// A path in the candidate configuration and a text.
    Comment,
    /// Options of a program, see `options.rs`.
    Options(Options),
}

/// What a command does.
#[derive(Clone, Copy, Debug)]
pub enum Action {
    /// Acts on the session or the configuration.
    Session(SessionAction),
    /// Belongs to a feature.
    Run(fn(&Call) -> Done),
    /// Starts a program that the user watches and may end with Ctrl-C.
    /// `interactive`: there is somebody who can.
    Watch(fn(&Match, interactive: bool) -> Result<Vec<String>, String>),
}

/// What a feature gets to know when its command runs.
pub struct Call<'a> {
    pub env: &'a Env,
    pub command: &'a Match,
    /// The running configuration, or an empty one if it cannot be read: most
    /// commands should also help then.
    pub running: &'a dyn Fn() -> Node,
    /// A line for questions before a restart: empty, or that the running
    /// configuration is not saved.
    pub unsaved: &'a dyn Fn() -> &'static str,
}

impl<'a> Call<'a> {
    pub fn tree(&self) -> Node {
        (self.running)()
    }

    /// The value of a parameter, empty if it was not typed.
    pub fn param(&self, name: &str) -> &'a str {
        self.command.param(name).unwrap_or_default()
    }

    /// Whether the command does not end with `now`.
    pub fn asks(&self) -> bool {
        !matches!(
            self.command.command.tokens.last(),
            Some(Token::Literal("now"))
        )
    }
}

impl Action {
    pub fn is(self, action: SessionAction) -> bool {
        matches!(self, Action::Session(own) if own == action)
    }

    /// Enters or leaves a mode, which `run` cannot do.
    pub fn is_about_the_session(self) -> bool {
        matches!(
            self,
            Action::Session(SessionAction::Configure | SessionAction::Quit)
        )
    }
}

/// Commands that act on the session, see `session/run.rs`. `commands`: as `set`
/// and `delete` commands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SessionAction {
    // the session itself
    Configure,
    Quit,
    Run,
    Exit,
    ExitDiscard,
    // the candidate configuration
    Set,
    Delete,
    Copy,
    Rename,
    Comment,
    Show,
    Discard,
    Load,
    Merge,
    Import,
    Rollback,
    Edit,
    Up,
    Top,
    // the running configuration
    Commit,
    CommitConfirm,
    Confirm,
    Save,
    ShowConfiguration {
        commands: bool,
    },
    // earlier configurations
    Compare {
        commands: bool,
    },
    CompareSaved,
    ShowCommits,
    ShowCommitDiff,
    ShowCommitFile,
    ShowCommitCompare {
        commands: bool,
    },
    /// The node of a service and its init script.
    Restart(&'static str, &'static str),
}

/// A command as the user types it.
#[derive(Clone, Debug)]
pub struct Command {
    pub tokens: &'static [Token],
    pub help: &'static str,
    pub action: Action,
}

impl Command {
    /// For sorting: what is not a keyword comes last.
    fn words(&self) -> impl Iterator<Item = &'static str> {
        self.tokens.iter().map(|t| match t {
            Token::Literal(word) => word,
            _ => "~",
        })
    }
}

/// `command!(["save" FILE], "Save to a file", Session(Save))`: the words of a command, its
/// help, and its `Action`.
macro_rules! command {
    (@token $word:literal) => { $crate::cli::command::Token::Literal($word) };
    (@token $token:ident) => { $token };
    ([$($token:tt)+], $help:literal, $($action:tt)+) => {
        $crate::cli::command::Command {
            tokens: &[$(command!(@token $token)),+],
            help: $help,
            action: $crate::cli::command::Action::$($action)+,
        }
    };
}

pub(crate) use command;

/// Everything that can be typed.
pub struct CommandRegistry {
    operational: Vec<&'static Command>,
    configuration: Vec<&'static Command>,
    pub config_tree: &'static [Schema],
}

impl CommandRegistry {
    /// The commands of operational mode come from several features, so they are
    /// sorted here.
    pub fn new(
        operational: impl Iterator<Item = &'static Command>,
        configuration: &'static [Command],
        config_tree: &'static [Schema],
    ) -> CommandRegistry {
        let mut operational: Vec<_> = operational.collect();
        operational.sort_by(|a, b| a.words().cmp(b.words()));
        CommandRegistry {
            operational,
            configuration: configuration.iter().collect(),
            config_tree,
        }
    }

    /// In the order in which `?` shows them.
    pub fn of(&self, mode: Mode) -> &[&'static Command] {
        match mode {
            Mode::Operational => &self.operational,
            Mode::Configuration => &self.configuration,
        }
    }
}
