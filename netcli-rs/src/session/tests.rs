use super::*;
use crate::features::REGISTRY;
use crate::system::paths::Paths;
use crate::system::runner::{RunResult, Runner};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

type Calls = Rc<RefCell<Vec<Vec<String>>>>;

/// Records every invocation; fails all of them if `fail`.
struct Recorder {
    calls: Calls,
    fail: bool,
}

impl Runner for Recorder {
    fn pause(&self, _: std::time::Duration) {}
    fn run(&self, argv: &[&str]) -> RunResult {
        let argv = argv.iter().map(|a| a.to_string()).collect();
        self.calls.borrow_mut().push(argv);
        RunResult {
            stdout: String::new(),
            stderr: if self.fail { "boom\n" } else { "" }.to_string(),
            success: !self.fail,
        }
    }
}

struct Rig {
    dir: PathBuf,
    env: Env,
    calls: Calls,
    session: Session,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Rig {
    fn new(saved: &str) -> Rig {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("netcli-session-{}-{n}", std::process::id()));
        let paths = Paths::below(&dir);
        std::fs::create_dir_all(paths.etc.join("netcli")).unwrap();
        let boot_file = paths.boot_file();
        if !saved.is_empty() {
            std::fs::write(&boot_file, saved).unwrap();
        }
        let calls = Calls::default();
        let runner = Recorder {
            calls: calls.clone(),
            fail: false,
        };
        Rig {
            dir,
            env: Env {
                paths,
                runner: Box::new(runner),
            },
            calls,
            session: Session::new(&REGISTRY),
        }
    }

    fn run(&mut self, line: &str) -> (bool, String) {
        let mut out = Vec::new();
        let step = self.session.process_line(&self.env, &mut out, line);
        (step.ok, String::from_utf8(out).unwrap())
    }

    /// The line must succeed; returns its output.
    fn ok(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(ok, "{line}: {out}");
        out
    }

    fn err(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(!ok, "{line} must fail: {out}");
        out
    }
}

const SAVED: &str = "interfaces {\n    ethernet eth0 {\n        address 10.0.0.1/24\n    }\n}\n\
                     system {\n    host-name r1\n}\n";

#[test]
fn editing_session() {
    let mut r = Rig::new(SAVED);
    assert_eq!(r.ok("show configuration"), SAVED);
    r.ok("configure");
    assert!(r.ok("compare").starts_with("No changes"));
    r.ok("set system host-name r2");
    r.ok("edit interfaces ethernet eth0");
    assert_eq!(
        r.session.banner().unwrap(),
        "[edit interfaces ethernet eth0]"
    );
    r.ok("set description 'to the  lab'");
    r.ok("delete address");
    assert_eq!(
        r.ok("show"),
        "-address 10.0.0.1/24\n+description \"to the  lab\"\n"
    );
    r.ok("up");
    assert_eq!(r.session.banner().unwrap(), "[edit interfaces]");
    r.ok("exit");
    assert_eq!(r.session.banner().unwrap(), "[edit]");
    assert_eq!(r.ok("show system host-name"), ">host-name r2\n");
    assert_eq!(
        r.ok("compare"),
        "[edit interfaces ethernet eth0]\n- address 10.0.0.1/24\n+ description \"to the  lab\"\n\
         [edit system]\n- host-name r1\n+ host-name r2\n"
    );
    assert!(r.err("exit").contains("exit discard"));
    assert_eq!(r.session.mode, Mode::Configuration);
    r.ok("discard");
    r.ok("exit");
    assert_eq!(r.session.mode, Mode::Operational);
    assert!(
        r.calls.borrow().is_empty(),
        "editing must not touch the system"
    );
    assert_eq!(
        std::fs::read_to_string(r.env.paths.boot_file()).unwrap(),
        SAVED
    );
}

#[test]
fn filters_behind_commands() {
    let mut r = Rig::new(SAVED);
    assert_eq!(r.ok("show configuration | match address | count"), "1\n");
    assert!(r.err("show configuration | frob").contains("Unknown"));
    assert!(r
        .err("show configuration | commands")
        .contains("only works"));
    assert_eq!(r.ok("ping 1.1.1.1 | count"), "0\n");
    // a script does not wait for Ctrl-C
    assert_eq!(r.calls.borrow()[0], ["ping", "-c", "3", "1.1.1.1"]);
    r.ok("configure");
    assert_eq!(
        r.ok("run show configuration | match r1"),
        "    host-name r1\n"
    );
    let command = "set system host-name 'r1'\n";
    assert_eq!(r.ok("show system | commands"), command);
    assert_eq!(r.ok("show | commands | match system"), command);
    r.ok("edit system");
    assert_eq!(r.ok("show | commands"), command);
    assert_eq!(
        r.ok("show host-name | json"),
        "{\"system\": {\"host-name\": \"r1\"}}\n"
    );
    r.ok("top");
    r.ok("set interfaces ethernet eth0 description 'a|b' | count | match 9");
    assert!(r.err("show | commands").contains("uncommitted"));
    assert!(r.err("compare | commands").contains("only works"));
    // help follows the filter
    assert!(r.session.help(&r.env, "show | ").contains("no-match"));
    assert!(!r.session.help(&r.env, "show | ").contains("ethernet"));
    assert!(r
        .session
        .help(&r.env, "show | match ")
        .contains("<pattern>"));
}

#[test]
fn copy_and_rename() {
    let mut r = Rig::new(SAVED);
    r.ok("configure");
    r.ok("edit firewall ipv4 name IN");
    r.ok("set rule 10 action accept");
    r.ok("set rule 10 destination address 10.0.0.9");
    r.ok("copy rule 10 to rule 20");
    r.ok("set rule 20 destination address 10.0.0.8");
    r.ok("ren rule 10 to rule 5");
    let rules = "+rule 5 {\n+    action accept\n+    destination {\n+        address 10.0.0.9\n+    }\n+}\n\
                 +rule 20 {\n+    action accept\n+    destination {\n+        address 10.0.0.8\n+    }\n+}\n";
    assert_eq!(r.ok("show"), rules);
    for (line, why) in [
        ("copy rule 5", "needs two names"),
        ("copy rule 5 as rule 6", "'to' must stand"),
        ("copy rule 5 to default-action 6", "different things"),
        (
            "copy default-action drop to default-action accept",
            "has no entries to copy",
        ),
        ("copy rule 7 to rule 8", "no 'rule 7'"),
        ("rename rule 5 to rule 20", "a 'rule 20' already"),
        ("rename rule 5 to rule x", "Invalid value"),
    ] {
        let out = r.err(line);
        assert!(out.contains(why), "{line}: {out}");
    }
    assert_eq!(r.ok("show"), rules);
}

#[test]
fn comments() {
    let mut r = Rig::new(SAVED);
    r.ok("configure");
    r.ok("comment system 'who we are'");
    assert_eq!(
        r.ok("compare"),
        "[edit]\n+ /* who we are */\n  system { ... }\n"
    );
    r.ok("edit interfaces");
    r.ok("comment ethernet eth0 uplink");
    assert_eq!(
        r.ok("show"),
        "+/* uplink */\n ethernet eth0 {\n     address 10.0.0.1/24\n }\n"
    );
    r.ok("comment ethernet eth0 ''");
    r.ok("top");
    for (line, why) in [
        ("comment interfaces ethernet all", "at this place"),
        ("comment 'the root'", "at this place"),
        (
            "comment interfaces ethernet eth0 address 10.0.0.1/24 x",
            "A single value",
        ),
        ("comment service ssh x", "Only something that is set"),
        ("comment system 'a */ b'", "'*'"),
        ("comment system two words", "not valid"),
    ] {
        let out = r.err(line);
        assert!(out.contains(why), "{line}: {out}");
    }
    assert_eq!(
        r.ok("compare"),
        "[edit]\n+ /* who we are */\n  system { ... }\n"
    );
}

#[test]
fn merge_adds_a_file() {
    let mut r = Rig::new(SAVED);
    let file = r.dir.join("part").display().to_string();
    std::fs::write(
        &file,
        "interfaces {\n    ethernet eth0 {\n        address 10.0.0.2/24\n        address 10.0.0.1/24\n    }\n}\n\
         /* new */\nsystem {\n    host-name r2\n}\n",
    )
    .unwrap();
    r.ok("configure");
    assert!(r
        .ok(&format!("merge {file}"))
        .contains("is added to the candidate"));
    assert_eq!(
        r.ok("compare"),
        "[edit interfaces ethernet eth0]\n+ address 10.0.0.2/24\n\
         [edit]\n+ /* new */\n  system { ... }\n[edit system]\n- host-name r1\n+ host-name r2\n"
    );
    assert!(r.err(&format!("merge {file}")).contains("'merge' needs"));
    r.ok("discard");
    let saved = r.env.paths.boot_file().display().to_string();
    assert!(r
        .ok(&format!("merge {saved}"))
        .contains("Nothing to commit"));
}

#[test]
fn exit_discard_drops_the_candidate() {
    let mut r = Rig::new(SAVED);
    r.ok("configure");
    r.ok("set system host-name r2");
    r.ok("exit discard");
    r.ok("configure");
    assert!(r.ok("compare").starts_with("No changes"));
}

#[test]
fn invalid_paths_and_values_change_nothing() {
    let mut r = Rig::new(SAVED);
    r.ok("configure");
    for (line, why) in [
        ("set system", "needs something"),
        ("set system host-name", "requires a value"),
        ("set system host-name -x", "Invalid value"),
        ("set system host-name a b", "not valid"),
        ("set system host-name r1", "is already set"),
        ("set interfaces ethernet wlan0", "Invalid value"),
        ("set interfaces ethernet eth00", "Invalid value"),
        (
            "set interfaces ethernet eth0 address 10.0.0.1",
            "Invalid value",
        ),
        (
            "set interfaces ethernet eth0 address 10.0.0.1/33",
            "Invalid value",
        ),
        ("set interfaces ethernet eth0 mtu 67", "Invalid value"),
        ("set frob x", "not valid"),
        ("delete system name-server", "nothing to delete"),
        ("edit system host-name", "a part that contains settings"),
        ("edit interfaces ethernet", "a part that contains settings"),
        ("up", "the top"),
        ("set system host-name it's", "Missing closing quote"),
        ("run configure", "cannot be run"),
        ("run exit", "cannot be run"),
    ] {
        let out = r.err(line);
        assert!(out.contains(why), "{line}: {out}");
    }
    assert!(r.ok("compare").starts_with("No changes"));
}

#[test]
fn save_and_load() {
    let mut r = Rig::new(SAVED);
    let copy = r.dir.join("copy").display().to_string();
    r.ok("configure");
    r.ok(&format!("save {copy}"));
    assert_eq!(std::fs::read_to_string(&copy).unwrap(), SAVED);
    r.ok("delete system");
    assert!(r.ok("save").contains("not committed"));
    assert_eq!(
        std::fs::read_to_string(r.env.paths.boot_file()).unwrap(),
        SAVED
    );
    assert!(r.err(&format!("load {copy}")).contains("'load' needs"));
    r.ok("discard");
    r.ok(&format!("load {copy}"));
    assert!(r.ok("compare").starts_with("No changes"));
    std::fs::write(&copy, "junk\n").unwrap();
    assert!(r.err(&format!("load {copy}")).contains("line 1"));
    assert!(r.ok("compare").starts_with("No changes"));
}

#[test]
fn an_unreadable_saved_configuration_is_never_overwritten() {
    let mut r = Rig::new("#!/bin/sh\n");
    assert!(r.err("show configuration").contains("line 1"));
    assert!(r.err("configure").contains("Warning"));
    assert_eq!(
        r.session.mode,
        Mode::Configuration,
        "so that it can be repaired"
    );
    assert!(r.err("save").contains("line 1"));
    assert_eq!(
        std::fs::read_to_string(r.env.paths.boot_file()).unwrap(),
        "#!/bin/sh\n"
    );
}

#[test]
fn sessions_do_not_share_a_candidate() {
    let mut a = Rig::new(SAVED);
    a.ok("configure");
    a.ok("set system host-name r2");
    let mut other = Session::new(&REGISTRY);
    let mut out = Vec::new();
    other.process_line(&a.env, &mut out, "configure");
    other.process_line(&a.env, &mut out, "compare");
    assert!(String::from_utf8(out).unwrap().starts_with("No changes"));
}

#[test]
fn run_and_failures() {
    let mut r = Rig::new("");
    r.ok("configure");
    r.ok("run show log");
    assert_eq!(*r.calls.borrow(), vec![vec!["logread".to_string()]]);
    r.env.runner = Box::new(Recorder {
        calls: r.calls.clone(),
        fail: true,
    });
    assert_eq!(r.err("run show log"), "boom\n");
    assert_eq!(r.session.mode, Mode::Configuration);
}

#[test]
fn help_filters_by_the_word_being_typed() {
    let mut r = Rig::new(SAVED);
    assert!(r
        .ok("show ?")
        .contains("Show what the services have logged"));
    assert!(r.session.help(&r.env, "sh").contains("show"));
    assert!(!r.session.help(&r.env, "sh").contains("ping"));
    assert!(r.ok("show log ?").contains("No completions"));
    r.ok("configure");
    assert!(r
        .ok("set interfaces ethernet eth0 ?")
        .contains("Largest packet"));
    assert!(r.ok("delete interfaces ethernet ?").contains("eth0"));
    // glued to a value it is part of the value
    r.ok("set interfaces ethernet eth0 description why?");
    assert!(r.ok("show").contains("\"why?\""));
}

#[test]
fn batch_reports_failure_but_runs_later_lines() {
    let r = Rig::new("");
    let mut out = Vec::new();
    let script = "frobnicate\nping -f\nshow log\nexit\nshow system\n";
    assert!(!run_batch(&REGISTRY, script.as_bytes(), &r.env, &mut out));
    let out = String::from_utf8(out).unwrap();
    assert!(out.contains("% Unknown command"));
    assert!(out.contains("% Invalid value for 'host': -f"));
    assert_eq!(*r.calls.borrow(), vec![vec!["logread".to_string()]]);
}

#[test]
fn unreadable_input_is_reported() {
    let r = Rig::new("");
    let mut out = Vec::new();
    assert!(!run_batch(&REGISTRY, &b"\xff\n"[..], &r.env, &mut out));
    assert!(String::from_utf8(out).unwrap().contains("Cannot read"));
}

#[test]
fn closed_output_pipe_does_not_panic() {
    struct Closed;
    impl Write for Closed {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Err(std::io::ErrorKind::BrokenPipe.into())
        }
    }
    let r = Rig::new("");
    assert!(run_batch(
        &REGISTRY,
        "show log\n".as_bytes(),
        &r.env,
        &mut Closed
    ));
}

/// Random lines never panic nor pass an option for a host, and the tree they
/// make survives the file format.
#[test]
fn random_lines_are_safe_and_round_trip() {
    let words = [
        "show",
        "set",
        "delete",
        "edit",
        "up",
        "top",
        "exit",
        "configure",
        "compare",
        "run",
        "ping",
        "discard",
        "interfaces",
        "ethernet",
        "eth0",
        "eth1",
        "address",
        "dhcp",
        "10.0.0.1/24",
        "description",
        "disable",
        "mtu",
        "1500",
        "system",
        "host-name",
        "name-server",
        "1.1.1.1",
        "?",
        "-f",
        "\"",
        "'",
        "\\",
        "{",
        "}",
        "\u{1F980}",
        "",
        "\t",
    ];
    let mut seed: u64 = 0x2545F4914F6CDD1D;
    let mut next = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut r = Rig::new(SAVED);
    r.ok("configure");
    for i in 0..20_000 {
        let mut line: Vec<&str> = (0..next(6)).map(|_| words[next(words.len())]).collect();
        if i % 2 == 0 {
            line.insert(0, "set");
        }
        r.run(&line.join(" "));
        r.session.help(&r.env, &line.join(" "));
        let t = &r.session.candidate;
        let text = text::to_text(REGISTRY.parts.tree, t);
        assert_eq!(
            text::from_text(REGISTRY.parts.tree, &text).as_ref(),
            Ok(t),
            "{line:?}"
        );
    }
    for c in r.calls.borrow().iter().filter(|c| c[0] == "ping") {
        assert!(!c[3].starts_with('-'), "{c:?}");
    }
}

#[test]
fn restart_needs_a_configured_service() {
    let mut r = Rig::new("service {\n    ssh {\n        port 22\n    }\n}\n");
    r.ok("restart ssh");
    let script = r.env.paths.init_script("dropbear");
    let script = script.to_string_lossy().into_owned();
    assert_eq!(r.calls.borrow()[0], [script, "restart".into()]);
    assert_eq!(
        r.err("restart ntp"),
        "'service ntp' is not in the configuration\n"
    );
    assert_eq!(
        r.err("restart dns forwarding"),
        "'service dns forwarding' is not in the configuration\n"
    );
}

#[test]
fn conntrack_is_only_reset_after_a_yes() {
    let mut r = Rig::new("");
    assert!(r.err("reset conntrack").contains("put 'now'"));
    r.ok("reset conntrack now");
    assert_eq!(*r.calls.borrow(), [["conntrack", "-F"]]);
}
