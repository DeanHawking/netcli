//! Starts the programs of OpenWrt. There is no shell in between: every argument
//! is passed on as it is.
use super::debug::Traced;
use super::paths::Paths;
use super::signal;
use libc::SIGINT;
use std::io::Read;
use std::io::{BufRead, BufReader, ErrorKind, IsTerminal, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

/// Outcome of running one program.
pub struct RunResult {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
}

pub trait Runner {
    /// Runs a program and collects its output.
    fn run(&self, argv: &[&str]) -> RunResult;

    /// Like `run`, for changes of the system: Ctrl-C does not reach the
    /// program. It reads `stdin`, which test doubles may ignore.
    fn run_shielded(&self, argv: &[&str], _stdin: &str) -> RunResult {
        self.run(argv)
    }

    /// Runs a program whose output the user sees while it works. Returns
    /// whether it succeeded.
    fn run_visible(&self, argv: &[&str]) -> bool {
        self.run(argv).success
    }

    /// Like `run_visible`, for a program that the user may end with Ctrl-C.
    /// It may also use the terminal.
    fn watch(&self, argv: &[&str]) -> bool {
        self.run_visible(argv)
    }

    /// Like `watch`, but passes the output on line by line.
    fn watch_lines(&self, argv: &[&str], line: &mut dyn FnMut(&str)) -> bool {
        self.stream(argv, false, &mut |output| {
            let output = BufReader::new(output);
            for bytes in output.split(b'\n').map_while(Result::ok) {
                line(&String::from_utf8_lossy(&bytes));
            }
        })
    }

    /// Runs a program and passes on what it writes, which need not be text.
    /// Returns whether it succeeded, which it cannot if not all was read.
    /// `shielded`: Ctrl-C does not reach it, otherwise the user may end it so.
    fn stream(
        &self,
        argv: &[&str],
        _shielded: bool,
        reader: &mut dyn FnMut(&mut dyn Read),
    ) -> bool {
        let r = self.run(argv);
        reader(&mut r.stdout.as_bytes());
        r.success
    }

    /// Waits; test doubles need not.
    fn pause(&self, time: Duration) {
        std::thread::sleep(time);
    }

    /// Shows a text page by page. False if that is not possible.
    fn page(&self, _text: &str) -> bool {
        false
    }

    /// Asks the user. The error tells why there is no answer.
    fn ask(&self, _question: &str) -> Result<String, String> {
        Err(NOBODY.into())
    }

    /// Starts a program fully detached from the calling session (it must
    /// survive a dropped SSH connection). Returns whether it was started.
    fn spawn_detached(&self, _argv: &[&str]) -> bool {
        false
    }
}

/// Why there is no answer to a question.
pub const NOBODY: &str = "Nobody to ask; put 'now' after the command";
const INTERRUPTED: &str = "Interrupted; nothing was changed";

/// Spawns real processes.
pub struct SystemRunner;

/// Where programs are searched: dropbear's PATH may lack `/sbin`. Tests keep
/// the PATH they were started with.
#[cfg(not(feature = "test-hooks"))]
const CHILD_PATH: &str = "/usr/sbin:/usr/bin:/sbin:/bin";

/// A program that is ready to start.
fn command(argv: &[&str]) -> Command {
    let mut c = Command::new(argv[0]);
    c.args(&argv[1..]);
    signal::deliver_to(&mut c);
    #[cfg(not(feature = "test-hooks"))]
    c.env("PATH", CHILD_PATH);
    c
}

/// Programs that OpenWrt does not install by itself, and their packages.
const OPTIONAL: [(&str, &str); 3] = [
    ("conntrack", "conntrack"),
    ("tcpdump", "tcpdump-mini"),
    ("wg", "wireguard-tools"),
];

/// Why a program could not start.
fn not_started(program: &str, e: &std::io::Error) -> String {
    let package = OPTIONAL.iter().find(|(name, _)| *name == program);
    match package.filter(|_| e.kind() == ErrorKind::NotFound) {
        Some((_, package)) => needs_package(package),
        None => format!("error running {program}: {e}"),
    }
}

/// Tells which package something needs.
pub fn needs_package(package: &str) -> String {
    format!("This needs the package '{package}'. In the shell: apk update && apk add {package}")
}

/// The outcome of a program that has ended or could not start.
fn collect(argv: &[&str], out: std::io::Result<std::process::Output>) -> RunResult {
    match out {
        Ok(out) => RunResult {
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            success: out.status.success(),
        },
        Err(e) => RunResult {
            stdout: String::new(),
            stderr: format!("{}\n", not_started(argv[0], &e)),
            success: false,
        },
    }
}

impl Runner for SystemRunner {
    fn run(&self, argv: &[&str]) -> RunResult {
        collect(argv, command(argv).output())
    }

    fn run_shielded(&self, argv: &[&str], stdin: &str) -> RunResult {
        let mut child = match command(argv)
            .process_group(0) // the terminal only signals its own group
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => return collect(argv, Err(e)),
        };
        // write from a thread so a chatty child cannot deadlock us
        let writer = child.stdin.take().map(|mut pipe| {
            let data = stdin.as_bytes().to_vec();
            std::thread::spawn(move || {
                let _ = pipe.write_all(&data);
            })
        });
        let out = child.wait_with_output();
        if let Some(w) = writer {
            let _ = w.join();
        }
        collect(argv, out)
    }

    fn run_visible(&self, argv: &[&str]) -> bool {
        // stdin may hold the rest of a script
        let status = command(argv).stdin(Stdio::null()).status();
        status.is_ok_and(|s| s.success())
    }

    fn watch(&self, argv: &[&str]) -> bool {
        // `ssh` and the like read the terminal, but never the rest of a script
        let stdin = match std::io::stdin().is_terminal() {
            true => Stdio::inherit(),
            false => Stdio::null(),
        };
        match command(argv).stdin(stdin).status() {
            Ok(s) => s.success() || s.signal() == Some(SIGINT),
            Err(e) => {
                eprintln!("{}", not_started(argv[0], &e));
                false
            }
        }
    }

    fn stream(&self, argv: &[&str], shielded: bool, reader: &mut dyn FnMut(&mut dyn Read)) -> bool {
        let mut c = command(argv);
        c.stdin(Stdio::null()).stdout(Stdio::piped());
        if shielded {
            c.process_group(0) // the terminal only signals its own group
                .stderr(Stdio::null());
        }
        let mut child = match c.spawn() {
            Ok(child) => child,
            Err(e) => {
                eprintln!("{}", not_started(argv[0], &e));
                return false;
            }
        };
        reader(&mut child.stdout.take().expect("piped"));
        let ended = |s: ExitStatus| s.success() || !shielded && s.signal() == Some(SIGINT);
        child.wait().is_ok_and(ended)
    }

    fn page(&self, text: &str) -> bool {
        if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
            return false;
        }
        let (rows, columns) = signal::terminal_size();
        let height = |l: &str| l.chars().count().max(1).div_ceil(columns);
        if text.lines().map(height).sum::<usize>() < rows {
            return false;
        }
        // it ends by itself after the last page
        let pager = command(&["less", "-EF"]).stdin(Stdio::piped()).spawn();
        let Ok(mut pager) = pager else {
            return false;
        };
        if let Some(mut pipe) = pager.stdin.take() {
            // it need not read everything
            let _ = pipe.write_all(text.as_bytes());
        }
        pager.wait().is_ok_and(|s| s.success())
    }

    fn ask(&self, question: &str) -> Result<String, String> {
        // A script on stdin would answer with its next line. It also holds the
        // lock, so look before taking it.
        if !std::io::stdin().is_terminal() {
            return Err(NOBODY.into());
        }
        let mut stdin = std::io::stdin().lock();
        let mut stdout = std::io::stdout();
        let asked = write!(stdout, "{question}").and_then(|()| stdout.flush());
        asked.map_err(|_| NOBODY)?;
        // Ctrl-C is an error here, and Ctrl-D the end of the input
        let mut answer = String::new();
        let is_there = stdin.fill_buf().is_ok_and(|typed| !typed.is_empty());
        if !is_there || stdin.read_line(&mut answer).is_err() {
            let _ = writeln!(stdout);
            return Err(INTERRUPTED.into());
        }
        Ok(answer)
    }

    fn spawn_detached(&self, argv: &[&str]) -> bool {
        let mut c = command(argv);
        c.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        signal::detach(&mut c);
        let Ok(mut child) = c.spawn() else {
            return false;
        };
        // reap it eventually without blocking the caller; if netcli exits first
        // the child is adopted by init and keeps running
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        true
    }
}

pub struct Env {
    pub paths: Paths,
    pub runner: Box<dyn Runner>,
}

impl Default for Env {
    fn default() -> Self {
        Env {
            paths: Paths::default(),
            runner: Box::new(SystemRunner),
        }
    }
}

impl Env {
    /// The real system, telling about every program that runs.
    pub fn traced() -> Self {
        Env {
            runner: Box::new(Traced(SystemRunner)),
            ..Env::default()
        }
    }

    /// Whether the user wants it; `default` is the answer to an empty line.
    pub fn confirm(&self, question: &str, default: bool) -> Result<bool, String> {
        let choice = if default { "[Y/n]" } else { "[y/N]" };
        let answer = self.runner.ask(&format!("{question} {choice} "))?;
        Ok(match answer.trim().to_ascii_lowercase().as_str() {
            "" => default,
            answer => matches!(answer, "y" | "yes"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_on_stdin_is_not_asked() {
        if std::io::stdin().is_terminal() {
            return;
        }
        let (done, answer) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _script = std::io::stdin().lock();
            done.send(SystemRunner.ask("Sure?")).unwrap();
        });
        let limit = std::time::Duration::from_secs(5);
        assert_eq!(answer.recv_timeout(limit), Ok(Err(NOBODY.into())));
    }

    #[test]
    fn system_runner_feeds_stdin() {
        let r = SystemRunner.run_shielded(&["cat"], "hello\nworld\n");
        assert!(r.success, "{}", r.stderr);
        assert_eq!(r.stdout, "hello\nworld\n");
    }

    #[test]
    fn system_runner_survives_large_stdin() {
        let big = "x".repeat(1 << 20);
        let r = SystemRunner.run_shielded(&["cat"], &big);
        assert!(r.success);
        assert_eq!(r.stdout.len(), big.len());
    }

    #[test]
    fn detached_processes_are_started_and_keep_running() {
        let file = std::env::temp_dir().join(format!("netcli-detach-{}", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let script = format!("sleep 0.3; echo done > {}", file.display());
        assert!(!SystemRunner.spawn_detached(&["/nonexistent/program"]));
        assert!(SystemRunner.spawn_detached(&["sh", "-c", &script]));
        // spawn_detached returned at once; the work finishes on its own
        assert!(!file.exists());
        for _ in 0..100 {
            if file.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(file.exists(), "detached process did not run to completion");
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn system_runner_reports_a_missing_program() {
        let r = SystemRunner.run(&["/nonexistent/netcli-test-program"]);
        assert!(!r.success);
        assert!(r.stderr.contains("error running"));
        let missing = std::io::Error::from(ErrorKind::NotFound);
        assert!(not_started("tcpdump", &missing).contains("apk add tcpdump-mini"));
    }
}
