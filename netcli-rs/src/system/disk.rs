//! Files and directories, with errors that name them.
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::Path;

/// The error is a message for the user.
pub type R<T> = Result<T, String>;

/// Names the file in an error.
pub fn at<T>(path: &Path, r: io::Result<T>) -> R<T> {
    r.map_err(|e| format!("{}: {e}", path.display()))
}

pub fn remove_dir(path: &Path) -> io::Result<()> {
    match fs::remove_dir_all(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// The content of a file, empty if there is none.
pub fn read_if_there(path: &Path) -> R<Vec<u8>> {
    match fs::read(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        r => at(path, r),
    }
}

/// An empty private directory.
pub fn fresh_dir(path: &Path) -> R<()> {
    at(path, remove_dir(path))?;
    private_dir(path)
}

/// A directory that only root may read, unless it is there already.
pub fn private_dir(path: &Path) -> R<()> {
    let mut builder = fs::DirBuilder::new();
    at(path, builder.recursive(true).mode(0o700).create(path))
}

/// Permissions of a file that is about to be replaced.
pub fn mode(path: &Path) -> u32 {
    fs::metadata(path).map_or(0o600, |m| m.permissions().mode() & 0o777)
}
