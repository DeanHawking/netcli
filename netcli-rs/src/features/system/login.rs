//! The password and the SSH keys of `root`. They are not in UCI but in
//! `/etc/shadow` and in dropbear's `authorized_keys`.
//!
//! Without `system login user root` in the tree both stay as they are. With
//! it the password is the one of the tree, or none can be used.
//! Keys that somebody else added are kept, `advice` tells about them.
use super::tree::TREE;
use crate::apply::Outcome;
use crate::config::schema::walk;
use crate::config::tree::{at, instances, value, Node};
use crate::system::runner::Env;
use std::ffi::{c_char, CStr, CString};
use std::io::Read;

/// Ends the lines of `authorized_keys` that NetCLI wrote.
const MARK: &str = " (netcli)";

/// Names of the two files.
pub const SHADOW: &str = "shadow";
pub const KEYS: &str = "authorized_keys";

const NO_PASSWORD: &str = "!";

/// The only user, if the tree has something to say about it.
fn root_user(tree: &Node) -> Option<&Node> {
    at(tree, "system login user root")
}

/// Replaces a password in plain text by its hash.
pub fn hash_password(tree: &mut Node) -> Result<(), String> {
    let path = "system login user root authentication";
    let Some(password) = value(tree, &format!("{path} plaintext-password")) else {
        return Ok(());
    };
    let hash = hash(password)?;
    let to = |last: &str| {
        let words: Vec<&str> = path.split(' ').chain(last.split(' ')).collect();
        walk(TREE, &words, false).map_err(|e| e.to_string())
    };
    tree.set(&to(&format!("encrypted-password {hash}"))?);
    tree.delete(TREE, &to("plaintext-password")?.path);
    Ok(())
}

/// `/etc/shadow` with the password of the tree.
pub fn shadow(_: &Env, old: &str, tree: &Node) -> Result<String, String> {
    let Some(user) = root_user(tree) else {
        return Ok(old.into());
    };
    let hash = value(user, "authentication encrypted-password").unwrap_or(NO_PASSWORD);
    let line = |line: &str| match line.strip_prefix("root:") {
        Some(rest) => {
            let after = rest.split_once(':').map_or("", |(_, after)| after);
            format!("root:{hash}:{after}\n")
        }
        None => format!("{line}\n"),
    };
    Ok(old.lines().map(line).collect())
}

/// dropbear's `authorized_keys` with the keys of the tree.
pub fn authorized_keys(_: &Env, old: &str, tree: &Node) -> Result<String, String> {
    let Some(user) = root_user(tree) else {
        return Ok(old.into());
    };
    let foreign = old.lines().filter(|l| !l.ends_with(MARK));
    let mut lines: Vec<String> = foreign.map(String::from).collect();
    for (name, key) in instances(user, "authentication public-keys") {
        let part = |part: &str| {
            value(key, part).ok_or(format!(
                "[system login user root authentication public-keys {name}] '{part}' must be set"
            ))
        };
        lines.push(format!("{} {} {name}{MARK}", part("type")?, part("key")?));
    }
    Ok(lines.iter().map(|l| format!("{l}\n")).collect())
}

/// What is worth knowing about the new files.
pub fn advice(outcome: &Outcome) -> Vec<String> {
    let (old, tree) = (root_user(outcome.old), outcome.new);
    let (shadow, keys) = (outcome.file(SHADOW), outcome.file(KEYS));
    let mut found = Vec::new();
    if old.is_some() && root_user(tree).is_none() {
        found.push("the password and the SSH keys of root stay as they are".into());
    }
    let is_key = |l: &&str| !l.trim().is_empty() && !l.starts_with('#');
    let foreign = |l: &&str| is_key(l) && !l.ends_with(MARK);
    let password = shadow.lines().find_map(|l| l.strip_prefix("root:"));
    let password = password.and_then(|p| p.split(':').next());
    let usable = password.is_some_and(|p| !p.starts_with(['!', '*']));
    if password == Some("") {
        found.push("root has no password: set 'system login user root authentication'".into());
    }
    let n = keys.lines().filter(foreign).count();
    if root_user(tree).is_some() && n > 0 {
        found.push(format!(
            "{n} SSH key(s) in /etc/dropbear/authorized_keys are not from the configuration"
        ));
    }
    let ssh = at(tree, "service ssh");
    let only_keys = ssh.is_some_and(|s| s.get("disable-password-authentication").is_some());
    let has_key = keys.lines().any(|l| is_key(&l));
    if ssh.is_some() && password.is_some() && !has_key && (only_keys || !usable) {
        found.push("nobody can log in over SSH: there is no usable password and no key".into());
    }
    found
}

#[cfg_attr(target_env = "gnu", link(name = "crypt"))]
extern "C" {
    /// The C library's own; with musl it is the one OpenWrt checks with.
    fn crypt(key: *const c_char, salt: *const c_char) -> *const c_char;
}

/// The SHA-512 hash of a password, for `/etc/shadow`.
fn hash(password: &str) -> Result<String, String> {
    const DIGITS: &[u8; 64] = b"./0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let mut random = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .map_err(|e| format!("/dev/urandom: {e}"))?;
    let salt = random.map(|b| char::from(DIGITS[usize::from(b % 64)]));
    let salt = format!("$6${}", salt.iter().collect::<String>());
    hash_with(password, &salt)
}

/// Hashes a password with a given `$6$` salt.
fn hash_with(password: &str, salt: &str) -> Result<String, String> {
    // the result is in a static buffer
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = ONE_AT_A_TIME.lock().map_err(|e| e.to_string())?;
    let failed = || "the password could not be hashed".to_string();
    let key = CString::new(password).map_err(|_| failed())?;
    let salt = CString::new(salt).map_err(|_| failed())?;
    // SAFETY: both strings live until the call is over, and the result is
    // copied before anybody else can call it.
    let hash = unsafe {
        let hash = crypt(key.as_ptr(), salt.as_ptr());
        if hash.is_null() {
            return Err(failed());
        }
        CStr::from_ptr(hash).to_string_lossy().into_owned()
    };
    // musl answers `*` if it cannot do it, for example if the key is too long
    match hash.starts_with("$6$") {
        true => Ok(hash),
        false => Err(failed()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_like_everybody_else() {
        // from the specification of SHA-crypt
        assert_eq!(
            hash_with("Hello world!", "$6$saltstring").unwrap(),
            "$6$saltstring$svn8UoSVapNtMuq1ukKS4tPQd8iKwSMHWjl/O817G3uBnIFNjnQJu\
             esI68u4OTLiBFdcbYEdFCoEOfaS35inz1"
        );
        let (a, b) = (hash("пароль").unwrap(), hash("пароль").unwrap());
        assert!(a.len() == 106 && a != b);
    }
}
