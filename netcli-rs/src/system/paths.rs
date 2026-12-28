//! Where the files of the system are.
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    /// `/`, or another directory in tests.
    pub root: PathBuf,
    pub etc: PathBuf,
    /// Must be lost at reboot.
    pub run: PathBuf,
}

impl Default for Paths {
    fn default() -> Self {
        Paths::below("/".as_ref())
    }
}

impl Paths {
    /// With another directory in place of `/`, for tests.
    pub fn below(root: &Path) -> Paths {
        Paths {
            root: root.into(),
            etc: root.join("etc"),
            run: root.join("var/run/netcli"),
        }
    }

    pub fn uptime(&self) -> PathBuf {
        self.root.join("proc/uptime")
    }
    pub fn boot_file(&self) -> PathBuf {
        self.etc.join("netcli/config.boot")
    }
    pub fn init_script(&self, service: &str) -> PathBuf {
        self.etc.join("init.d").join(service)
    }
    pub fn archive(&self) -> PathBuf {
        self.etc.join("netcli/archive")
    }
    /// Files from before the first commit.
    pub fn original(&self) -> PathBuf {
        self.etc.join("netcli/original")
    }
    pub fn running(&self) -> PathBuf {
        self.run.join("running")
    }
    pub fn pending(&self) -> PathBuf {
        self.run.join("pending")
    }
    /// The init hook has run.
    pub fn booted(&self) -> PathBuf {
        self.run.join("booted")
    }
    /// The file of a UCI package.
    pub fn uci(&self, package: &str) -> PathBuf {
        self.etc.join("config").join(package)
    }
}
