//! `--autostart`: root gets NetCLI at login instead of the shell.
use crate::config::file::replace;
use crate::system::disk::{at, private_dir, read_if_there, R};
use crate::system::paths::Paths;
use std::path::Path;

const SHELL: &str = "/bin/ash";
/// Not NetCLI itself: an update of OpenWrt may keep the users but remove the
/// package, and then nobody could log in. This file is kept, too.
const LOGIN: &str = "/etc/netcli/login";
const SCRIPT: &str = r#"#!/bin/sh
# NetCLI, or the shell if it is not installed
[ -x /usr/bin/netcli ] && exec /usr/bin/netcli "$@"
[ $# -eq 0 ] && exec /bin/ash -l
exec /bin/ash "$@"
"#;

pub fn enable(paths: &Paths) -> R<()> {
    let script = paths.etc.join("netcli/login");
    private_dir(&paths.etc.join("netcli"))?;
    at(&script, replace(&script, SCRIPT.as_bytes(), 0o755))?;
    // SSH refuses shells that are not listed
    let shells = paths.etc.join("shells");
    let mut listed = text(&shells)?;
    if !listed.lines().any(|l| l == LOGIN) {
        if !listed.is_empty() && !listed.ends_with('\n') {
            listed.push('\n');
        }
        listed += &format!("{LOGIN}\n");
        at(&shells, replace(&shells, listed.as_bytes(), 0o644))?;
    }
    // last, when everything it needs is there
    set_shell(paths, LOGIN)
}

pub fn disable(paths: &Paths) -> R<()> {
    set_shell(paths, SHELL)
}

fn text(path: &Path) -> R<String> {
    let bytes = read_if_there(path)?;
    String::from_utf8(bytes).map_err(|_| format!("{}: not a text", path.display()))
}

/// Writes the login shell of root into `/etc/passwd`.
fn set_shell(paths: &Paths, shell: &str) -> R<()> {
    let passwd = paths.etc.join("passwd");
    let old = text(&passwd)?;
    let mut found = false;
    let mut new = String::new();
    for line in old.lines() {
        match line.rsplit_once(':') {
            Some((user, _)) if line.starts_with("root:") => {
                found = true;
                new += &format!("{user}:{shell}\n");
            }
            _ => new += &format!("{line}\n"),
        }
    }
    if !found {
        return Err(format!("{}: there is no root", passwd.display()));
    }
    match new == old {
        true => Ok(()),
        false => at(&passwd, replace(&passwd, new.as_bytes(), 0o644)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::disk::{fresh_dir, mode};
    use std::fs;

    const PASSWD: &str = "root:x:0:0:root:/root:/bin/ash\nftp:*:55:55:ftp:/home/ftp:/bin/false\n";

    /// A router with these users and shells.
    fn router(name: &str, passwd: &str) -> Paths {
        let root = std::env::temp_dir().join(format!("netcli-login-{name}-{}", std::process::id()));
        fresh_dir(&root).unwrap();
        let paths = Paths::below(&root);
        fs::create_dir(&paths.etc).unwrap();
        fs::write(paths.etc.join("passwd"), passwd).unwrap();
        fs::write(paths.etc.join("shells"), "/bin/ash").unwrap();
        paths
    }

    #[test]
    fn the_login_of_root_changes_and_comes_back() {
        let paths = router("both", PASSWD);
        let read = |name: &str| fs::read_to_string(paths.etc.join(name)).unwrap();
        for _ in 0..2 {
            enable(&paths).unwrap();
            assert_eq!(read("passwd"), PASSWD.replace("/bin/ash", LOGIN));
            assert_eq!(read("shells"), format!("/bin/ash\n{LOGIN}\n"));
            assert_eq!(mode(&paths.etc.join("netcli/login")), 0o755);
            assert_eq!(mode(&paths.etc.join("passwd")), 0o644);
        }
        disable(&paths).unwrap();
        assert_eq!(read("passwd"), PASSWD);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn without_the_script_the_login_stays() {
        let paths = router("broken", PASSWD);
        fs::write(paths.etc.join("netcli"), "in the way").unwrap();
        assert!(enable(&paths).is_err());
        let passwd = fs::read_to_string(paths.etc.join("passwd")).unwrap();
        assert_eq!(passwd, PASSWD);
        fs::remove_dir_all(&paths.root).unwrap();
    }

    #[test]
    fn a_missing_root_is_an_error() {
        let paths = router("empty", "");
        assert!(disable(&paths).unwrap_err().contains("no root"));
        fs::remove_dir_all(&paths.root).unwrap();
    }
}
