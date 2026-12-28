//! Signals: Ctrl-C ends the program that is running, never the CLI or a
//! commit halfway. Also the other calls of the C library.
use libc::{c_int, sigset_t, SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP};
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::process::CommandExt;
use std::process::Command;
use std::ptr::null_mut;

/// Keeps the CLI alive on Ctrl-C and Ctrl-\; programs it starts still end.
pub fn survive_ctrl_c() {
    // an empty handler, because programs would inherit SIG_IGN
    extern "C" fn nothing(_: c_int) {}
    // SAFETY: zero is valid for every field of the structure, and the handler
    // does nothing, so it may run at any moment.
    unsafe {
        let mut action: libc::sigaction = MaybeUninit::zeroed().assume_init();
        action.sa_sigaction = nothing as *const () as usize;
        // without SA_RESTART, so that Ctrl-C also ends a question
        libc::sigaction(SIGINT, &action, null_mut());
        libc::sigaction(SIGQUIT, &action, null_mut());
    }
}

/// Rows and columns; what is common if the terminal does not tell, as a
/// serial console.
pub fn terminal_size() -> (usize, usize) {
    // SAFETY: zero is valid for every field, and the call only fills them in.
    let size = unsafe {
        let mut size: libc::winsize = MaybeUninit::zeroed().assume_init();
        libc::ioctl(libc::STDOUT_FILENO, libc::TIOCGWINSZ, &mut size);
        size
    };
    let or = |n: u16, default| if n == 0 { default } else { usize::from(n) };
    (or(size.ws_row, 24), or(size.ws_col, 80))
}

/// While this exists, signals that would end or stop the process wait.
pub struct Postponed {
    previous: sigset_t,
}

impl Postponed {
    pub fn new() -> Postponed {
        // SAFETY: both sets are initialized by the calls that receive them.
        unsafe {
            let mut set = MaybeUninit::uninit();
            libc::sigemptyset(set.as_mut_ptr());
            for signal in [SIGHUP, SIGINT, SIGQUIT, SIGTERM, SIGTSTP] {
                libc::sigaddset(set.as_mut_ptr(), signal);
            }
            let mut previous = MaybeUninit::zeroed();
            libc::pthread_sigmask(libc::SIG_BLOCK, set.as_ptr(), previous.as_mut_ptr());
            Postponed {
                previous: previous.assume_init(),
            }
        }
    }
}

impl Drop for Postponed {
    fn drop(&mut self) {
        // SAFETY: `previous` is the mask that `new` got from the system.
        unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &self.previous, null_mut()) };
    }
}

/// Gives a program a session of its own: the SIGHUP that comes when an SSH
/// connection drops does not reach it.
pub fn detach(program: &mut Command) {
    // SAFETY: the call may be made between fork and exec.
    unsafe {
        program.pre_exec(|| match libc::setsid() {
            -1 => Err(io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
}

/// Lets signals reach a program even if they are postponed here.
pub fn deliver_to(program: &mut Command) {
    // SAFETY: both calls may be made between fork and exec, and the first one
    // initializes the set.
    unsafe {
        program.pre_exec(|| {
            let mut none = MaybeUninit::uninit();
            libc::sigemptyset(none.as_mut_ptr());
            libc::sigprocmask(libc::SIG_SETMASK, none.as_ptr(), null_mut());
            Ok(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::runner::{Runner, SystemRunner};

    fn blocked(status: &str) -> u64 {
        let line = status.lines().find_map(|l| l.strip_prefix("SigBlk:"));
        u64::from_str_radix(line.unwrap().trim(), 16).unwrap()
    }

    #[test]
    fn signals_wait_here_but_not_in_programs() {
        let own = || blocked(&std::fs::read_to_string("/proc/thread-self/status").unwrap());
        let bit = 1 << (SIGINT - 1) | 1 << (SIGTSTP - 1);
        assert_eq!(own() & bit, 0);
        {
            let _postponed = Postponed::new();
            assert_eq!(own() & bit, bit);
            let program = SystemRunner.run_shielded(&["cat", "/proc/self/status"], "");
            assert_eq!(blocked(&program.stdout) & bit, 0);
        }
        assert_eq!(own() & bit, 0);
    }
}
