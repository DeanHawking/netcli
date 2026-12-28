//! Reading and atomically replacing configuration files.
use super::schema::Schema;
use super::text::{from_text, to_text};
use super::tree::Node;
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub fn load(schemas: &'static [Schema], path: &Path) -> Result<Node, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    from_text(schemas, &text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Writes the tree, readable for root only. The previous file stays as
/// `<name>.prev`, or as `<name>.unreadable` if it is damaged or has settings
/// that this build does not know.
pub fn save(schemas: &'static [Schema], tree: &Node, path: &Path) -> Result<(), String> {
    let text = to_text(schemas, tree);
    let write = || -> io::Result<()> {
        if fs::read_to_string(path).is_ok_and(|old| old == text) {
            return Ok(()); // do not lose the previous version for nothing
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        if path.exists() {
            let is_good = load(schemas, path).is_ok();
            let kept = beside(path, if is_good { ".prev" } else { ".unreadable" });
            remove(&kept)?;
            // a link, not a rename: there is no moment without a config file;
            // FAT on a USB stick has no links
            fs::hard_link(path, &kept).or_else(|_| fs::copy(path, &kept).map(drop))?;
        }
        replace(path, text.as_bytes(), 0o600)
    };
    write().map_err(|e| format!("cannot save {}: {e}", path.display()))
}

/// `<path><suffix>`
pub fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Replaces a file in one step. Once this returns, the new content survives a
/// power loss; before, the file is the old or the new one.
pub fn replace(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let tmp = beside(path, ".netcli-new");
    remove(&tmp)?;
    let written = write_new(&tmp, data, mode).and_then(|()| fs::rename(&tmp, path));
    // on a full disk its space is needed
    written.inspect_err(|_| drop(remove(&tmp)))?;
    // the rename itself is only on disk once the directory is
    match path.parent() {
        Some(dir) if dir != Path::new("") => fs::File::open(dir)?.sync_all(),
        _ => fs::File::open(".")?.sync_all(),
    }
}

fn write_new(path: &Path, data: &[u8], mode: u32) -> io::Result<()> {
    let mut options = fs::OpenOptions::new();
    let mut file = options.write(true).create_new(true).mode(mode).open(path)?;
    // whatever the umask of the user is
    file.set_permissions(fs::Permissions::from_mode(mode))?;
    file.write_all(data)?;
    file.sync_all()
}

/// Removes a file that may be missing.
pub fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::schema::walk;
    use crate::features::REGISTRY;

    #[test]
    fn a_failed_write_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("netcli-failed-{}", std::process::id()));
        // a directory cannot be replaced by a file
        fs::create_dir_all(dir.join("target")).unwrap();
        assert!(replace(&dir.join("target"), b"x", 0o644).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        // every bit of the mode counts, also those that the umask takes
        replace(&dir.join("file"), b"x", 0o666).unwrap();
        let mode = fs::metadata(dir.join("file")).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o666);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn save_is_private_keeps_the_previous_version_and_loads_back() {
        let dir = std::env::temp_dir().join(format!("netcli-file-{}", std::process::id()));
        let path = dir.join("config.boot");
        let host = |h| {
            let mut t = Node::default();
            t.set(&walk(REGISTRY.parts.tree, &["system", "host-name", h], false).unwrap());
            t
        };
        for h in ["r1", "r2", "r2"] {
            save(REGISTRY.parts.tree, &host(h), &path).unwrap();
        }
        assert_eq!(load(REGISTRY.parts.tree, &path), Ok(host("r2")));
        assert_eq!(
            load(REGISTRY.parts.tree, &dir.join("config.boot.prev")),
            Ok(host("r1"))
        );
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            2,
            "no temporary leftovers"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
