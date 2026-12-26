//! The disk that the router started from.
use crate::system::disk::{at, R};
use crate::system::paths::Paths;
use crate::system::runner::Env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

/// Partitions that hold an image.
pub const ROOTS: [u32; 2] = [2, 3];

/// The first sector of a disk, with the partition table.
pub const SECTOR: usize = 512;
const SIGNATURE: usize = 440;
const TABLE: usize = 446;
const ENTRY: usize = 16;

const LINUX: u8 = 0x83;
/// Says that the real table is a GPT.
const PROTECTIVE: u8 = 0xee;

/// Partitions start at a whole mebibyte.
const ALIGNMENT: u64 = 2048;

/// In sectors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Partition {
    pub start: u64,
    pub size: u64,
}

impl Partition {
    fn end(self) -> u64 {
        self.start + self.size
    }
}

/// The partition with this number, counted from 1.
pub fn partition(sector: &[u8; SECTOR], number: u32) -> Option<Partition> {
    let entry = &sector[TABLE + (number as usize - 1) * ENTRY..][..ENTRY];
    let at = |i: usize| {
        u64::from(u32::from_le_bytes([
            entry[i],
            entry[i + 1],
            entry[i + 2],
            entry[i + 3],
        ]))
    };
    let known = entry[4] != 0 && entry[4] != PROTECTIVE;
    known.then(|| Partition {
        start: at(8),
        size: at(12),
    })
}

/// Where the partition for the second image is, or has to be made.
fn second_root(sector: &[u8; SECTOR], sectors: u64) -> R<(Partition, bool)> {
    let first = partition(sector, ROOTS[0]).ok_or("The disk has no partition 2")?;
    let wanted = Partition {
        start: first.end().next_multiple_of(ALIGNMENT),
        size: first.size,
    };
    // somebody else's data must survive
    let found = partition(sector, ROOTS[1]);
    if found == Some(wanted) {
        return Ok((wanted, true));
    }
    let overlaps = |p: Partition| p.start < wanted.end() && wanted.start < p.end();
    if found.is_some() || partition(sector, 4).is_some_and(overlaps) {
        return Err("The place for a second image is taken by another partition".into());
    }
    if wanted.end() > sectors {
        let missing = (wanted.end() - sectors).div_ceil(ALIGNMENT);
        return Err(format!(
            "The disk is too small for a second image: {missing} MiB are missing.\n\
             'sysupgrade' in the shell replaces the running image instead."
        ));
    }
    Ok((wanted, false))
}

pub struct Disk {
    /// `/dev/vda`
    device: PathBuf,
    /// Its directory in `/sys`, which contains those of the partitions.
    sys: PathBuf,
    sector: [u8; SECTOR],
    sectors: u64,
    /// In the names of its partitions: `96167327`.
    pub signature: String,
    /// The partition of the running image.
    pub running: u32,
    /// The device of the boot partition.
    pub boot: PathBuf,
}

impl Disk {
    pub fn find(paths: &Paths) -> R<Disk> {
        const UNKNOWN: &str = "Only OpenWrt's 'combined' image for x86 without EFI \
                               can have several images side by side";
        let read = |path: PathBuf| fs::read_to_string(path).unwrap_or_default();
        // the boot partition tells the disk
        let mounts = read(paths.root.join("proc/self/mountinfo"));
        let boot = mounts.lines().rev().find_map(|line| {
            let words: Vec<&str> = line.split(' ').collect();
            (words.get(4) == Some(&"/boot")).then(|| words[2])
        });
        let boot = boot.and_then(|numbers| {
            let partition = paths.root.join("sys/dev/block").join(numbers);
            fs::canonicalize(partition).ok()
        });
        let boot = boot.ok_or(UNKNOWN)?;
        let sys = boot.parent().ok_or(UNKNOWN)?.to_path_buf();
        let boot = paths
            .root
            .join("dev")
            .join(boot.file_name().ok_or(UNKNOWN)?);
        let device = paths.root.join("dev").join(sys.file_name().ok_or(UNKNOWN)?);
        let mut sector = [0; SECTOR];
        let file = fs::File::open(&device);
        at(&device, file.and_then(|mut f| f.read_exact(&mut sector)))?;
        let signature = [3, 2, 1, 0].map(|i| format!("{:02x}", sector[SIGNATURE + i]));
        let signature = signature.concat();

        let arguments = read(paths.root.join("proc/cmdline"));
        let root = format!("root=PARTUUID={signature}-");
        let mut roots = arguments
            .split_whitespace()
            .filter_map(|w| w.strip_prefix(&root));
        let running = roots.next().and_then(|n| u32::from_str_radix(n, 16).ok());
        let running = running.filter(|n| ROOTS.contains(n) && partition(&sector, *n).is_some());
        Ok(Disk {
            sectors: read(sys.join("size")).trim().parse().unwrap_or(0),
            device,
            sys,
            sector,
            signature,
            running: running.ok_or(UNKNOWN)?,
            boot,
        })
    }

    /// The place of the second image, and whether it is there already.
    pub fn second_root(&self) -> R<(Partition, bool)> {
        second_root(&self.sector, self.sectors)
    }

    /// The device of a partition for an image. Makes the second one if needed.
    pub fn root(&mut self, env: &Env, number: u32) -> R<PathBuf> {
        let (place, exists) = self.second_root()?;
        if !exists {
            self.create(env, place)?;
        }
        let device = self.device_of(&env.paths, number);
        device.ok_or_else(|| format!("The kernel does not know partition {number}"))
    }

    fn create(&mut self, env: &Env, place: Partition) -> R<()> {
        let mut entry = [0; ENTRY];
        // cylinders and heads are not used any more
        entry[1..4].fill(0xff);
        entry[4] = LINUX;
        entry[5..8].fill(0xff);
        for (at, value) in [(8, place.start), (12, place.size)] {
            let value = u32::try_from(value).map_err(|_| "The disk is too large for its table")?;
            entry[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut sector = self.sector;
        sector[TABLE + (ROOTS[1] as usize - 1) * ENTRY..][..ENTRY].copy_from_slice(&entry);
        let written = fs::OpenOptions::new().write(true).open(&self.device);
        let written = written.and_then(|mut disk| {
            disk.write_all(&sector)?;
            disk.sync_all()
        });
        at(&self.device, written)?;
        self.sector = sector;
        let [number, start, size] =
            [u64::from(ROOTS[1]), place.start, place.size].map(|n| n.to_string());
        let device = self.device.to_string_lossy();
        // the disk is in use, so the kernel does not read the table again
        let r = env
            .runner
            .run_shielded(&["addpart", &device, &number, &start, &size], "");
        r.success.then_some(()).ok_or(r.stderr)
    }

    /// `/dev/vda3`, or `/dev/nvme0n1p3`.
    fn device_of(&self, paths: &Paths, number: u32) -> Option<PathBuf> {
        let is_it = |dir: &Path| {
            let found = fs::read_to_string(dir.join("partition"));
            found.is_ok_and(|n| n.trim().parse() == Ok(number))
        };
        let mut parts = fs::read_dir(&self.sys).ok()?.flatten().map(|e| e.path());
        let dir = parts.find(|dir| is_it(dir))?;
        Some(paths.root.join("dev").join(dir.file_name()?))
    }
}

/// Writes everything of a file system to the disk, also what `fsync` leaves
/// out if there is no journal.
pub fn sync_file_system(path: &Path) -> R<()> {
    let dir = at(path, fs::File::open(path))?;
    // SAFETY: the descriptor is open until the end of this function
    let done = unsafe { libc::syncfs(dir.as_raw_fd()) };
    at(
        path,
        if done == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        },
    )
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A partition table with these starts and sizes.
    pub fn table(partitions: &[(u32, u32)]) -> [u8; SECTOR] {
        let mut sector = [0; SECTOR];
        sector[SIGNATURE..SIGNATURE + 4].copy_from_slice(&[0x27, 0x73, 0x16, 0x96]);
        for (i, (start, size)) in partitions.iter().enumerate() {
            let entry = &mut sector[TABLE + i * ENTRY..][..ENTRY];
            entry[4] = LINUX;
            entry[8..12].copy_from_slice(&start.to_le_bytes());
            entry[12..].copy_from_slice(&size.to_le_bytes());
        }
        sector
    }

    #[test]
    fn the_second_root_never_takes_the_place_of_others() {
        // as in the image of OpenWrt
        let (boot, root) = ((512, 32768), (33792, 212992));
        let place = Partition {
            start: 247808,
            size: 212992,
        };
        let find = |others: &[(u32, u32)], sectors| {
            let all: Vec<_> = [boot, root].iter().chain(others).copied().collect();
            second_root(&table(&all), sectors)
        };
        assert_eq!(find(&[], 460800), Ok((place, false)));
        assert!(find(&[], 460799).unwrap_err().contains("1 MiB are missing"));
        assert_eq!(find(&[(247808, 212992)], 460800), Ok((place, true)));
        assert!(find(&[(247808, 212991)], 1 << 30).is_err());
        assert!(find(&[(1 << 29, 5000)], 1 << 30).is_err());
        let mut fourth = table(&[boot, root, (0, 0), (300000, 10)]);
        fourth[TABLE + 2 * ENTRY + 4] = 0;
        assert!(second_root(&fourth, 1 << 30).is_err());
        let mut gpt = table(&[(1, u32::MAX)]);
        gpt[TABLE + 4] = PROTECTIVE;
        assert!(second_root(&gpt, 1 << 30).is_err());
    }
}
