//! An image file of OpenWrt: a whole disk with a boot partition and a system.
use super::disk::{partition, Partition, SECTOR};
use super::images::mounted;
use super::menu::Menu;
use crate::system::disk::{at, R};
use crate::system::runner::Env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// Where sysupgrade puts what it downloads.
const DOWNLOADED: &str = "sysupgrade.img";

/// OpenWrt looks for the changes behind the system at such a border.
const BORDER: u64 = 64 << 10;

/// Room for changes that an image should have at least.
const CHANGES: u64 = 16 << 20;

/// Overwrites what OpenWrt could take for the changes of an earlier image.
const WIPED: usize = 1 << 20;

/// An image that was checked.
pub struct Source {
    path: PathBuf,
    is_download: bool,
    boot: Partition,
    /// Where the system starts, in bytes.
    root: u64,
    /// Length of the system in bytes.
    length: u64,
}

impl Drop for Source {
    fn drop(&mut self) {
        if self.is_download {
            let _ = fs::remove_file(&self.path);
        }
    }
}

impl Source {
    /// Takes a file or a URL and checks all of it.
    pub fn new(env: &Env, image: &str) -> R<Source> {
        let is_download = image.starts_with("http://") || image.starts_with("https://");
        let mut source = Source {
            path: match is_download {
                true => env.paths.root.join("tmp").join(DOWNLOADED),
                false => image.into(),
            },
            is_download,
            boot: Partition { start: 0, size: 0 },
            root: 0,
            length: 0,
        };
        // downloads it, and looks whether it is for this kind of device
        if !env.runner.run_visible(&["sysupgrade", "-T", image]) {
            return Err("This image cannot be installed; nothing was changed".into());
        }
        let mut found = Err(String::new());
        let complete = source.read(env, &mut |data| found = inspect(data));
        // a download that broke off looks right at the beginning
        let (boot, root, length) = found
            .and_then(|found| complete.then_some(found).ok_or("it is damaged".into()))
            .map_err(|e| format!("This image cannot be installed: {e}. Nothing was changed"))?;
        (source.boot, source.root, source.length) = (boot, root, length);
        Ok(source)
    }

    /// Whether it fits into a partition with some room for changes.
    pub fn fits(&self, partition: Partition) -> bool {
        self.length + CHANGES <= partition.size * SECTOR as u64
    }

    /// Passes on the unpacked image. False if it could not be read to its end.
    fn read(&self, env: &Env, reader: &mut dyn FnMut(&mut dyn Read)) -> bool {
        let mut magic = [0; 2];
        let start = fs::File::open(&self.path).and_then(|mut f| f.read_exact(&mut magic));
        let is_packed = start.is_ok() && magic == [0x1f, 0x8b];
        let path = self.path.to_string_lossy();
        match is_packed {
            true => env.runner.stream(&["gunzip", "-c", &path], true, reader),
            false => env.runner.stream(&["cat", &path], true, reader),
        }
    }

    /// Writes the system and behind it `kept`, an archive that it unpacks when
    /// it first starts. Returns the kernel and its arguments.
    pub fn write_to(
        &self,
        env: &Env,
        device: &Path,
        kept: &[u8],
        mount: &Path,
    ) -> R<(Vec<u8>, String)> {
        let mut result = Err(String::new());
        self.read(env, &mut |data| {
            result = self.write(env, data, device, kept, mount);
        });
        result
    }

    fn write(
        &self,
        env: &Env,
        data: &mut dyn Read,
        device: &Path,
        kept: &[u8],
        mount: &Path,
    ) -> R<(Vec<u8>, String)> {
        let start = self.boot.start * SECTOR as u64;
        let size = self.boot.size * SECTOR as u64;
        let mut target = at(device, fs::OpenOptions::new().write(true).open(device))?;
        // the boot partition only stays until its files are read
        at(device, skip(data, start))?;
        at(device, copy(data, &mut target, size))?;
        at(device, target.sync_all())?;
        let boot = mounted(env, device, "ext4", mount, || {
            let read = |name: &str| {
                let path = mount.join("boot").join(name);
                at(&path, fs::read(&path))
            };
            let menu = Menu::parse(&String::from_utf8_lossy(&read("grub/grub.cfg")?))?;
            Ok((read("vmlinuz")?, menu.images[0].arguments.clone()))
        })?;

        let mut target = at(device, fs::OpenOptions::new().write(true).open(device))?;
        at(device, skip(data, self.root - start - size))?;
        at(device, copy(data, &mut target, self.length))?;
        let mut rest = vec![0; (self.length.next_multiple_of(BORDER) - self.length) as usize];
        rest.extend_from_slice(kept);
        rest.resize(rest.len().next_multiple_of(SECTOR) + WIPED, 0);
        at(device, target.write_all(&rest))?;
        at(device, target.sync_all())?;
        Ok(boot)
    }
}

/// Finds the parts of an image, and reads it to its end.
fn inspect(data: &mut dyn Read) -> R<(Partition, u64, u64)> {
    const FOREIGN: &str = "it is not a 'squashfs-combined' image for x86 without EFI";
    let mut sector = [0; SECTOR];
    data.read_exact(&mut sector).map_err(|_| FOREIGN)?;
    let part = |n| partition(&sector, n).ok_or(FOREIGN);
    let (boot, root) = (part(1)?, part(2)?);
    let start = root.start * SECTOR as u64;
    if boot.start == 0 || boot.start + boot.size > root.start {
        return Err(FOREIGN.into());
    }
    // the header of squashfs, with its length
    let mut header = [0; 48];
    let found = skip(data, start - SECTOR as u64).and_then(|()| data.read_exact(&mut header));
    let (magic, length) = (&header[..4], &header[40..]);
    if found.is_err() || magic != b"hsqs" {
        return Err(FOREIGN.into());
    }
    let length = u64::from_le_bytes(length.try_into().expect("8 bytes"));
    let rest = length.checked_sub(header.len() as u64).ok_or(FOREIGN)?;
    if skip(data, rest).is_err() || io::copy(data, &mut io::sink()).is_err() {
        return Err("it is damaged".into());
    }
    Ok((boot, start, length))
}

/// Copies exactly so many bytes.
fn copy(from: &mut dyn Read, to: &mut dyn Write, bytes: u64) -> io::Result<()> {
    match io::copy(&mut from.take(bytes), to)? == bytes {
        true => Ok(()),
        false => Err(io::ErrorKind::UnexpectedEof.into()),
    }
}

fn skip(from: &mut dyn Read, bytes: u64) -> io::Result<()> {
    copy(from, &mut io::sink(), bytes)
}
