//! Two images of the system side by side: the running one, and another that is
//! older or newer.
//!
//! | Partition | Content |
//! | --- | --- |
//! | 1 | GRUB, its menu, and a kernel per image |
//! | 2, 3 | an image, read-only, and behind it what was changed since |
//!
//! OpenWrt finds the changes by itself, so each image has its own
//! configuration. The running image is never touched, and the menu only names
//! complete ones: at any time the power may fail.
use super::boot;
use super::disk::{sync_file_system, Disk, ROOTS};
use super::menu::{Image, Menu, STOCK};
use super::source::Source;
use crate::config::file;
use crate::system::disk::{at, fresh_dir, private_dir, R};
use crate::system::runner::Env;
use crate::system::signal::Postponed;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const LOCK_TRIES: u32 = 10;
const LOCK_STEP: Duration = Duration::from_millis(100);

/// How a gzip archive must begin for OpenWrt to restore it at the first boot.
pub const ARCHIVE: [u8; 4] = [0x1f, 0x8b, 8, 0];

pub struct Images<'a> {
    env: &'a Env,
    disk: Disk,
    menu: Menu,
    /// Held by those who change something. The kernel releases it with the
    /// process.
    _lock: Option<fs::File>,
}

/// The names for Tab, without complaints.
pub fn names(env: &Env) -> Vec<String> {
    let images = Images::new(env).map(|i| i.menu.images);
    images
        .unwrap_or_default()
        .into_iter()
        .map(|i| i.name)
        .collect()
}

impl<'a> Images<'a> {
    pub fn new(env: &'a Env) -> R<Images<'a>> {
        let disk = Disk::find(&env.paths)?;
        let path = grub_menu(env);
        let mut menu = Menu::parse(&at(&path, fs::read_to_string(&path))?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        for image in &mut menu.images {
            // OpenWrt gives every image the same title
            if image.name == STOCK {
                image.name = VERSION.into();
            }
        }
        if menu.images.iter().all(|i| i.partition != disk.running) {
            return Err(format!("{}: the running image is missing", path.display()));
        }
        Ok(Images {
            env,
            disk,
            menu,
            _lock: None,
        })
    }

    /// For changes, which only one session can make at a time.
    pub fn locked(env: &'a Env) -> R<Images<'a>> {
        private_dir(&env.paths.run)?;
        let path = env.paths.run.join("images.lock");
        let lock = at(&path, fs::File::create(&path))?;
        // a program that just starts can hold it for a moment
        let mut tries = 0..LOCK_TRIES;
        while lock.try_lock().is_err() {
            tries
                .next()
                .ok_or("Another session is changing the images")?;
            std::thread::sleep(LOCK_STEP);
        }
        // before the menu is read, which may be damaged, too
        repair(env)?;
        Ok(Images {
            _lock: Some(lock),
            ..Images::new(env)?
        })
    }

    fn is_running(&self, image: &Image) -> bool {
        image.partition == self.disk.running
    }

    fn named(&self, name: &str) -> R<usize> {
        let found = self.menu.images.iter().position(|i| i.name == name);
        found.ok_or_else(|| format!("There is no image \"{name}\""))
    }

    /// Name, whether it is the default, whether it runs.
    pub fn list(&self) -> Vec<(&str, bool, bool)> {
        let all = self.menu.images.iter().enumerate();
        all.map(|(n, i)| (i.name.as_str(), n == self.menu.default, self.is_running(i)))
            .collect()
    }

    /// The image that a new one replaces.
    pub fn replaced(&self) -> Option<&str> {
        let other = self.menu.images.iter().find(|i| !self.is_running(i));
        other.map(|i| i.name.as_str())
    }

    fn save_menu(&self) -> R<()> {
        let path = grub_menu(self.env);
        let text = self.menu.to_text(&self.disk.signature);
        self.put(&path, text.as_bytes())
    }

    /// Replaces a file of the boot partition in one step. That has no journal:
    /// without the first `sync` a power loss could leave a file whose place
    /// counts as free.
    fn put(&self, path: &Path, data: &[u8]) -> R<()> {
        let boot = &boot(self.env);
        let new = file::beside(path, ".new");
        at(&new, fs::write(&new, data))?;
        sync_file_system(boot)?;
        at(path, fs::rename(&new, path))?;
        sync_file_system(boot)
    }

    pub fn set_default(&mut self, name: &str) -> R<()> {
        self.menu.default = self.named(name)?;
        self.save_menu()
    }

    pub fn rename(&mut self, name: &str, new: &str) -> R<()> {
        let index = self.named(name)?;
        if self.named(new).is_ok() {
            return Err(format!("The image name \"{new}\" is already in use"));
        }
        self.menu.images[index].name = new.into();
        self.save_menu()
    }

    pub fn delete(&mut self, name: &str) -> R<()> {
        let index = self.named(name)?;
        if self.is_running(&self.menu.images[index]) {
            return Err("This image is running; start the other one to delete it".into());
        }
        if index == self.menu.default {
            return Err(
                "This image starts by default; choose the other one with 'set system image default-boot' first".into(),
            );
        }
        let partition = self.menu.images[index].partition;
        self.forget(partition)
    }

    /// Takes an image out of the menu, then its kernel off the disk.
    fn forget(&mut self, partition: u32) -> R<()> {
        self.menu.remove(partition);
        self.save_menu()?;
        let kernel = self.kernel(partition);
        for path in [file::beside(&kernel, ".new"), kernel] {
            at(&path, file::remove(&path))?;
        }
        sync_file_system(&boot(self.env))
    }

    fn kernel(&self, partition: u32) -> PathBuf {
        boot(self.env).join(kernel_name(partition))
    }

    /// Whether there is room for a second image.
    pub fn check_room(&self) -> R<()> {
        self.disk.second_root().map(drop)
    }

    /// Whether the image fits into its partition.
    pub fn check_size(&self, source: &Source) -> R<()> {
        let (place, _) = self.disk.second_root()?;
        let fits = source.fits(place).then_some(());
        fits.ok_or("The image is too large for its partition; nothing was changed".into())
    }

    /// Installs an image next to the running one and returns its name. `keep`
    /// takes over the configuration and the SSH host keys.
    pub fn add(&mut self, source: &Source, keep: bool, default: bool) -> R<String> {
        let _signals = Postponed::new();
        let run = &self.env.paths.run;
        let kept = run.join("keep.tgz");
        let mount = run.join("image");
        fresh_dir(&mount)?;
        let archive = match keep {
            true => self.archive(&kept),
            false => Ok(Vec::new()),
        };
        let _ = fs::remove_file(&kept);
        let archive = archive?;

        let partition = ROOTS[usize::from(self.disk.running == ROOTS[0])];
        let device = self.disk.root(self.env, partition)?;
        self.forget(partition)?;
        // from here on the other image is gone, the running one is not touched
        let (kernel, arguments) = source.write_to(self.env, &device, &archive, &mount)?;
        let path = self.kernel(partition);
        self.put(&path, &kernel)?;
        let version = self.version(&device, &mount)?;
        let name = self.unused(&version);
        self.menu.images.push(Image {
            name: name.clone(),
            partition,
            kernel: format!("/boot/{}", kernel_name(partition)),
            arguments,
        });
        if default {
            self.menu.default = self.menu.images.len() - 1;
        }
        self.save_menu()?;
        Ok(name)
    }

    /// What OpenWrt keeps when it upgrades itself.
    fn archive(&self, path: &Path) -> R<Vec<u8>> {
        let argv = ["sysupgrade", "-b", &*path.to_string_lossy()];
        let made = self.env.runner.run_shielded(&argv, "");
        let archive = fs::read(path).unwrap_or_default();
        match made.success && archive.starts_with(&ARCHIVE) {
            true => Ok(archive),
            false => Err(format!(
                "The configuration could not be copied\n{}",
                made.stderr
            )),
        }
    }

    /// Looks into the installed image, which also proves that it can be read.
    fn version(&self, device: &Path, mount: &Path) -> R<String> {
        mounted(self.env, device, "squashfs", mount, || {
            let release = mount.join("etc/openwrt_release");
            let release = at(&release, fs::read_to_string(&release))?;
            let program = mount.join("usr/bin/netcli");
            let argv = [&*program.to_string_lossy(), "--version"];
            let answer = self.env.runner.run_shielded(&argv, "");
            let netcli = answer.stdout.trim().strip_prefix("netcli ");
            if let (true, Some(version)) = (answer.success, netcli) {
                return Ok(version.into());
            }
            // OpenWrt without NetCLI, or a NetCLI that did not know the option
            let mut lines = release.lines();
            let version = lines.find_map(|l| l.strip_prefix("DISTRIB_RELEASE="));
            let version = version.unwrap_or("unknown").trim_matches(['\'', '"']);
            Ok(format!("openwrt-{version}"))
        })
    }

    /// A name that no image has: `1.0`, else `1.0-2`.
    fn unused(&self, version: &str) -> String {
        let numbered = (2..).map(|n| format!("{version}-{n}"));
        let mut names = std::iter::once(version.to_string()).chain(numbered);
        let unused = names.find(|name| self.named(name).is_err());
        unused.expect("there are endless names")
    }
}

/// Repairs what a power loss did to the boot partition. OpenWrt does not
/// check it, and the kernel refuses to write where it finds a mistake.
fn repair(env: &Env) -> R<()> {
    let _signals = Postponed::new();
    let disk = Disk::find(&env.paths)?;
    let boot = boot(env);
    let inner = boot.join("boot");
    let boot = boot.to_string_lossy();
    let device = disk.boot.to_string_lossy();
    let run = |argv: &[&str]| env.runner.run_shielded(argv, "");
    // the partition, and over it its directory `boot`
    let busy = "The boot partition is in use; nothing was changed";
    let unmount = || run(&["umount", &boot]).success;
    if !unmount() {
        return Err(busy.into());
    }
    let is_free = unmount();
    let checked = is_free && run(&["e2fsck", "-y", &device]).success;
    // it also reports what it has repaired as a failure
    let sound = checked || is_free && run(&["e2fsck", "-y", &device]).success;
    if is_free {
        let mount = run(&["mount", "-t", "ext4", "-o", "rw,noatime", &device, &boot]);
        mount.success.then_some(()).ok_or(mount.stderr)?;
    }
    let bind = run(&["mount", "--bind", &inner.to_string_lossy(), &boot]);
    bind.success.then_some(()).ok_or(bind.stderr)?;
    match (is_free, sound) {
        (false, _) => Err(busy.into()),
        (_, false) => Err("The boot partition is damaged; nothing was changed".into()),
        _ => Ok(()),
    }
}

pub fn grub_menu(env: &Env) -> PathBuf {
    boot(env).join("grub/grub.cfg")
}

/// OpenWrt has its kernel in `vmlinuz`, and knows no other.
fn kernel_name(partition: u32) -> String {
    match partition == ROOTS[0] {
        true => "vmlinuz".into(),
        false => format!("vmlinuz-{partition}"),
    }
}

/// Does something with a file system that is mounted read-only meanwhile.
pub fn mounted<T>(
    env: &Env,
    device: &Path,
    kind: &str,
    mount: &Path,
    work: impl FnOnce() -> R<T>,
) -> R<T> {
    let (from, to) = (device.to_string_lossy(), mount.to_string_lossy());
    let run = |argv: &[&str]| {
        let r = env.runner.run_shielded(argv, "");
        r.success.then_some(()).ok_or(r.stderr)
    };
    run(&["mount", "-t", kind, "-o", "ro", &from, &to])?;
    let done = work();
    run(&["umount", &to])?;
    done
}
