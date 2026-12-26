//! What holds for all features, and some of their commands.
use super::*;
use crate::cli::command::{Mode, Token};
use crate::config::schema::{Kind, Schema};
use crate::output::Output;
use crate::session::Session;
use crate::system::paths::Paths;
use crate::system::runner::{Env, RunResult, Runner};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

#[test]
fn command_signatures_are_unique_and_rest_comes_last() {
    for mode in [Mode::Operational, Mode::Configuration] {
        let mut signatures = BTreeSet::new();
        for command in REGISTRY.commands.of(mode) {
            let signature = format!("{:?}", command.tokens);
            assert!(signatures.insert(signature), "duplicate {command:?}");
            let (_, init) = command.tokens.split_last().unwrap();
            assert!(!init.iter().any(|t| matches!(t, Token::Rest(_))));
        }
    }
}

#[test]
fn the_commands_are_listed_as_they_are_shown() {
    for feature in FEATURES {
        let own = Registry::new(&[feature]).commands;
        let mut shown = own.of(Mode::Operational).iter();
        // those of the core are among them
        assert!(feature
            .commands
            .iter()
            .all(|c| shown.any(|s| s.help == c.help)));
    }
}

#[test]
fn the_configuration_tree_is_sorted() {
    fn check(schemas: &[Schema]) {
        assert!(schemas.windows(2).all(|w| w[0].name < w[1].name));
        for s in schemas {
            if let Kind::Node(children) | Kind::Tag(_, children) = s.kind {
                check(children);
            }
        }
    }
    FEATURES.iter().for_each(|f| check(f.tree));
    check(REGISTRY.parts.tree);
}

#[test]
fn every_file_belongs_to_one_feature_and_has_a_reader() {
    let mut names = BTreeSet::new();
    for package in &REGISTRY.parts.packages {
        assert!(names.insert(package.name), "{} twice", package.name);
        let mut services = REGISTRY.parts.services.iter();
        assert!(services.any(|s| s.reads.contains(&package.name)));
    }
}

#[test]
fn needs_are_about_nodes_that_exist() {
    for need in &REGISTRY.parts.needs {
        let words: Vec<&str> = need.node.split(' ').collect();
        let walk = crate::config::schema::walk(REGISTRY.parts.tree, &words, false);
        assert!(walk.is_ok(), "{}", need.node);
    }
}

/// Answers `ubus call` with canned text; everything else fails.
struct Ubus {
    dump: Option<&'static str>,
    board: Option<&'static str>,
    info: Option<&'static str>,
}

impl Runner for Ubus {
    fn run(&self, argv: &[&str]) -> RunResult {
        let answer = match argv {
            ["ubus", "call", "network.interface", "dump"] => self.dump,
            ["ubus", "call", "system", "board"] => self.board,
            ["ubus", "call", "system", "info"] => self.info,
            _ => None,
        };
        match answer {
            Some(t) => RunResult {
                stdout: t.to_string(),
                stderr: String::new(),
                success: true,
            },
            None => RunResult {
                stdout: String::new(),
                stderr: "Command failed: Not found\n".to_string(),
                success: false,
            },
        }
    }
}

/// Runs a command, with somebody at the terminal.
fn show(line: &str, runner: impl Runner + 'static) -> Output {
    let env = Env {
        paths: Paths::default(),
        runner: Box::new(runner),
    };
    let mut session = Session::interactive(&REGISTRY);
    let mut out = Vec::new();
    let step = session.process_line(&env, &mut out, line);
    Output {
        text: String::from_utf8(out).unwrap(),
        ok: step.ok,
    }
}

/// Notes what would run.
struct Recorder(Rc<RefCell<String>>);

impl Runner for Recorder {
    fn run(&self, argv: &[&str]) -> RunResult {
        *self.0.borrow_mut() = argv.join(" ");
        RunResult {
            stdout: String::new(),
            stderr: String::new(),
            success: true,
        }
    }
}

#[test]
fn the_program_behind_a_command() {
    for (command, program) in [
        ("show conntrack table ipv6", "cat /proc/net/nf_conntrack"),
        ("show interfaces json", "ubus call network.interface dump"),
        ("show system json", "ubus call system board"),
        ("show log", "logread"),
        ("ping example.com", "ping example.com"),
        ("ping example.com count 5", "ping -c 5 example.com"),
        ("ping ::1 size 9 ttl 3", "ping -s 9 -t 3 ::1"),
        ("traceroute example.com", "traceroute example.com"),
        ("traceroute ::1 no-res", "traceroute -n ::1"),
        ("show interfaces wireguard wg0 peers", "wg show wg0 peers"),
        (
            "show ip neighbors state stale",
            "ip -4 neigh show nud stale",
        ),
        (
            "monitor traffic interface eth0 numeric",
            "tcpdump -l -i eth0 -nn",
        ),
    ] {
        let ran = Rc::new(RefCell::new(String::new()));
        assert!(show(command, Recorder(ran.clone())).ok, "{command}");
        assert_eq!(*ran.borrow(), program);
    }
}

const DUMP: &str = r#"{"interface":[{"interface":"lan","up":true,"uptime":5,"proto":"static","l3_device":"br-lan","ipv4-address":[{"address":"10.0.0.1","mask":24}]}]}"#;

#[test]
fn show_interfaces_json_keeps_the_raw_output() {
    let o = show(
        "show interfaces json",
        Ubus {
            dump: Some(DUMP),
            board: None,
            info: None,
        },
    );
    assert_eq!(o.text.trim_end(), DUMP);
}

#[test]
fn show_system_combines_board_and_info() {
    let board = r#"{"hostname":"r1","kernel":"6.12"}"#;
    let info = r#"{"uptime":61}"#;
    let o = show(
        "show system",
        Ubus {
            dump: None,
            board: Some(board),
            info: Some(info),
        },
    );
    assert!(o.ok);
    assert!(o.text.contains("Hostname  r1"), "{}", o.text);
    assert!(o.text.contains("Uptime    00:01:01"), "{}", o.text);
}

#[test]
fn show_system_survives_a_failing_info_call() {
    let board = r#"{"hostname":"r1"}"#;
    let o = show(
        "show system",
        Ubus {
            dump: None,
            board: Some(board),
            info: None,
        },
    );
    assert!(o.ok);
    assert!(o.text.contains("Hostname  r1"));
    assert!(!o.text.contains("Uptime"));
}
