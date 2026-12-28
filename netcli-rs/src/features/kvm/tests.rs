//! The disk is a directory with files; mounting is played by a `Fake`.
use super::disk;
use super::disk::tests::table;
use super::images::{names, Images, ARCHIVE, VERSION};
use super::menu::tests::GRUB;
use crate::features::REGISTRY;
use crate::session::Session;
use crate::system::disk::fresh_dir;
use crate::system::paths::Paths;
use crate::system::runner::{Env, RunResult, Runner, SystemRunner, NOBODY};
use std::fs;
use std::io::Read;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const MIB: usize = 1 << 20;
const SYSTEM: usize = 100_000;

#[derive(Default)]
struct Fake {
    log: Mutex<Vec<String>>,
    answers: Mutex<Vec<&'static str>>,
    /// Programs with this in their arguments fail.
    fails: Mutex<&'static str>,
    /// What `netcli --version` of the new image says.
    version: Mutex<&'static str>,
}

struct TestRunner(Arc<Fake>, PathBuf);

impl Runner for TestRunner {
    fn run(&self, argv: &[&str]) -> RunResult {
        self.0.log.lock().unwrap().push(argv[..2].join(" "));
        let mut stdout = String::new();
        match argv {
            ["mount", "-t", kind, "-o", "ro", device, to] => {
                let data = fs::read(device).unwrap();
                let to = Path::new(to);
                let write = |name: &str, text: &str| {
                    let path = to.join(name);
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(path, text).unwrap();
                };
                if *kind == "ext4" {
                    assert!(data.starts_with(b"boot files"));
                    write("boot/vmlinuz", "new kernel");
                    write(
                        "boot/grub/grub.cfg",
                        &GRUB.replace("rootwait", "rootwait new"),
                    );
                } else {
                    assert!(data.starts_with(b"hsqs"));
                    write(
                        "etc/openwrt_release",
                        "DISTRIB_ID='OpenWrt'\nDISTRIB_RELEASE='25.12.7'\n",
                    );
                }
            }
            ["umount", from] if from.ends_with("/boot") => {}
            ["umount", from] => {
                fresh_dir(from.as_ref()).unwrap();
            }
            ["addpart", _, number, ..] => add_partition(&self.1, number),
            ["sysupgrade", "-b", to] => {
                fs::write(to, [&ARCHIVE[..], b"kept"].concat()).unwrap();
            }
            [_, "--version"] => stdout = self.0.version.lock().unwrap().to_string(),
            _ => {}
        }
        RunResult {
            stdout,
            stderr: "broken\n".into(),
            success: match *self.0.fails.lock().unwrap() {
                "" => true,
                fails => !argv.join(" ").contains(fails),
            },
        }
    }
    fn run_visible(&self, argv: &[&str]) -> bool {
        self.run(argv).success
    }
    fn stream(&self, argv: &[&str], shielded: bool, reader: &mut dyn FnMut(&mut dyn Read)) -> bool {
        SystemRunner.stream(argv, shielded, reader)
    }
    fn ask(&self, _question: &str) -> Result<String, String> {
        let answer = self.0.answers.lock().unwrap().pop();
        answer.map(String::from).ok_or(NOBODY.into())
    }
}

fn add_partition(dir: &Path, number: &str) {
    let sys = dir.join(format!("sys/devices/vda/vda{number}"));
    fs::create_dir_all(&sys).unwrap();
    fs::write(sys.join("partition"), format!("{number}\n")).unwrap();
    fs::write(dir.join(format!("dev/vda{number}")), vec![0xaa; 3 * MIB]).unwrap();
}

struct Rig {
    dir: PathBuf,
    env: Env,
    fake: Arc<Fake>,
    session: Session,
    image: String,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// An image with a system of `length` bytes.
fn image(length: usize) -> Vec<u8> {
    let mut data = vec![0; MIB / 2];
    data[..512].copy_from_slice(&table(&[(512, 512), (1024, 40960)]));
    data[512 * 512..][..10].copy_from_slice(b"boot files");
    let mut system = vec![7; length];
    system[..4].copy_from_slice(b"hsqs");
    system[40..48].copy_from_slice(&(length as u64).to_le_bytes());
    data.extend(system);
    data.extend([0; 5000]);
    data
}

fn rig() -> Rig {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("netcli-images-{}-{n}", std::process::id()));
    let paths = Paths::below(&dir);
    let sys = dir.join("sys/devices/vda");
    for d in [
        &paths.run,
        &sys,
        &dir.join("tmp"),
        &dir.join("dev"),
        &dir.join("boot/grub"),
        &dir.join("proc/self"),
        &dir.join("sys/dev/block"),
        &paths.etc.join("netcli"),
    ] {
        fs::create_dir_all(d).unwrap();
    }
    for number in ["1", "2"] {
        add_partition(&dir, number);
    }
    symlink(sys.join("vda1"), dir.join("sys/dev/block/254:1")).unwrap();
    fs::write(sys.join("size"), "200000\n").unwrap();
    fs::write(dir.join("dev/vda"), table(&[(512, 32768), (33792, 40960)])).unwrap();
    let mounts = "20 1 254:2 / /rom ro - squashfs /dev/root ro\n\
                  21 1 254:1 / /boot rw,noatime - ext4 /dev/vda1 rw\n\
                  22 21 254:1 /boot /boot rw,noatime - ext4 /dev/vda1 rw\n";
    fs::write(dir.join("proc/self/mountinfo"), mounts).unwrap();
    fs::write(dir.join("boot/grub/grub.cfg"), GRUB).unwrap();
    fs::write(dir.join("boot/vmlinuz"), "old kernel").unwrap();
    let file = dir.join("a.img");
    fs::write(&file, image(SYSTEM)).unwrap();
    let fake = Arc::new(Fake::default());
    *fake.version.lock().unwrap() = "netcli 9.0\n";
    let rig = Rig {
        env: Env {
            paths,
            runner: Box::new(TestRunner(fake.clone(), dir.clone())),
        },
        image: file.to_string_lossy().into(),
        dir,
        fake,
        session: Session::new(&REGISTRY),
    };
    rig.start(2);
    rig
}

impl Rig {
    /// As if this partition had been started.
    fn start(&self, partition: u32) {
        let line = format!("BOOT_IMAGE=x root=PARTUUID=96167327-0{partition} rootwait\n");
        fs::write(self.dir.join("proc/cmdline"), line).unwrap();
    }
    fn run(&mut self, line: &str) -> (bool, String) {
        let mut out = Vec::new();
        let step = self.session.process_line(&self.env, &mut out, line);
        (step.ok, String::from_utf8(out).unwrap())
    }
    fn ok(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(ok, "{line}: {out}");
        out
    }
    fn err(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(!ok, "{line} must fail: {out}");
        out
    }
    fn add(&mut self) -> String {
        self.ok(&format!("add system image {} now", self.image))
    }
    fn answer(&self, answers: &[&'static str]) {
        *self.fake.answers.lock().unwrap() = answers.iter().rev().copied().collect();
    }
    fn list(&self) -> Vec<(String, bool, bool)> {
        let images = Images::new(&self.env).unwrap();
        let list = images.list().into_iter();
        list.map(|(n, d, r)| (n.to_string(), d, r)).collect()
    }
    fn boot(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join("boot").join(name)).unwrap_or_default()
    }
    fn device(&self, name: &str) -> Vec<u8> {
        fs::read(self.dir.join("dev").join(name)).unwrap()
    }
}

fn entry(name: &str, default: bool, running: bool) -> (String, bool, bool) {
    (name.into(), default, running)
}

#[test]
fn an_image_is_installed_next_to_the_running_one() {
    let mut r = rig();
    assert_eq!(r.list(), [entry(VERSION, true, true)]);
    let before = r.device("vda2");
    assert!(r.add().contains("The image \"9.0\" is installed"));
    assert_eq!(
        r.list(),
        [entry(VERSION, false, true), entry("9.0", true, false)]
    );
    assert_eq!(r.device("vda2"), before, "the running image is untouched");
    assert_eq!(r.boot("vmlinuz"), "old kernel");
    assert_eq!(r.boot("vmlinuz-3"), "new kernel");
    let menu = r.boot("grub/grub.cfg");
    assert!(
        menu.contains("linux /boot/vmlinuz-3 root=PARTUUID=96167327-03 rootwait new "),
        "{menu}"
    );
    assert!(menu.starts_with("set default=\"2\"\n"), "{menu}");

    // the system, then the archive at the next border of 64 KiB, then nothing
    let written = r.device("vda3");
    assert_eq!(written[..SYSTEM], image(SYSTEM)[MIB / 2..][..SYSTEM]);
    let changes = &written[2 * 65536..];
    assert!(changes.starts_with(&[0x1f, 0x8b, 8, 0, b'k', b'e', b'p', b't', 0]));
    assert!(changes[8..MIB].iter().all(|b| *b == 0));
    let table = r.device("vda");
    let place = disk::partition(table[..].try_into().unwrap(), 3).unwrap();
    assert_eq!((place.start, place.size), (75776, 40960));
    assert!(!r.env.paths.run.join("keep.tgz").exists());

    let shown = r.ok("show system image");
    let titles = shown.lines().any(|l| {
        l.split_whitespace()
            .eq(["Name", "Default", "boot", "Running"])
    });
    assert!(titles, "{shown}");
}

#[test]
fn the_images_take_turns() {
    let mut r = rig();
    r.add();
    r.start(3);
    *r.fake.version.lock().unwrap() = "netcli 9.0\n";
    assert_eq!(r.list()[1], entry("9.0", true, true));
    // replaces the first one, whose kernel has the name that OpenWrt expects
    r.answer(&["n"]);
    let image = r.image.clone();
    assert_eq!(r.ok(&format!("add system image {image}")), "");
    // Ctrl-C at the last question
    r.answer(&["y", "n"]);
    let before = (r.list(), r.boot("vmlinuz"));
    r.err(&format!("add system image {image}"));
    assert_eq!((r.list(), r.boot("vmlinuz")), before);
    r.answer(&["y", "n", "n"]);
    let out = r.ok(&format!("add system image {image}"));
    assert!(out.contains("set system image default-boot 9.0-2"), "{out}");
    assert_eq!(
        r.list(),
        [entry("9.0", true, true), entry("9.0-2", false, false)]
    );
    assert_eq!(r.boot("vmlinuz"), "new kernel");
    let changes = &r.device("vda2")[2 * 65536..];
    assert!(changes[..MIB].iter().all(|b| *b == 0), "nothing was kept");
}

#[test]
fn images_are_chosen_renamed_and_deleted() {
    let mut r = rig();
    r.add();
    assert!(r
        .err("delete system image 9.0 now")
        .contains("starts by default"));
    assert!(r
        .err(&format!("delete system image {VERSION} now"))
        .contains("is running"));
    r.ok(&format!("set system image default-boot {VERSION}"));
    assert_eq!(r.list()[0], entry(VERSION, true, true));
    assert!(r
        .err("set system image default-boot 8")
        .contains("There is no image"));
    assert!(r
        .err(&format!("rename system image 9.0 to {VERSION}"))
        .contains("already in use"));
    r.ok("rename system image 9.0 to new");
    r.err("rename system image new to a\"b");
    assert!(r.err("delete system image new").contains("put 'now'"));
    r.ok("delete system image new now");
    assert_eq!(r.list(), [entry(VERSION, true, true)]);
    assert_eq!(r.boot("vmlinuz-3"), "");
    // its partition is used again
    r.add();
    assert_eq!(r.list().len(), 2);
}

#[test]
fn bad_images_change_nothing() {
    let mut r = rig();
    r.add();
    let before = (r.device("vda3"), r.boot("grub/grub.cfg"));
    let good = image(SYSTEM);
    let mut foreign = good.clone();
    foreign[MIB / 2] = b'x';
    let large = image(6 * MIB);
    for (data, why) in [
        (&good[..MIB / 2 + 5000], "it is damaged"),
        (&foreign[..], "not a 'squashfs-combined'"),
        (&[][..], "not a 'squashfs-combined'"),
        (&large[..], "too large"),
    ] {
        fs::write(&r.image, data).unwrap();
        let line = format!("add system image {} now", r.image);
        let e = r.err(&line);
        assert!(e.contains(why), "{why}: {e}");
    }
    fs::write(&r.image, &good).unwrap();
    *r.fake.fails.lock().unwrap() = "sysupgrade";
    let line = format!("add system image {} now", r.image);
    assert!(r.err(&line).contains("nothing was changed"));
    assert_eq!((r.device("vda3"), r.boot("grub/grub.cfg")), before);
}

#[test]
fn a_failed_installation_leaves_only_the_running_image() {
    let mut r = rig();
    r.add();
    *r.fake.fails.lock().unwrap() = "-o ro";
    let line = format!("add system image {} now", r.image);
    let e = r.err(&line);
    assert!(e.contains("The running one is unchanged"), "{e}");
    assert_eq!(r.list(), [entry(VERSION, true, true)]);
}

#[test]
fn other_disks_are_refused_before_a_download() {
    let mut r = rig();
    fs::write(r.dir.join("sys/devices/vda/size"), "80000\n").unwrap();
    assert!(r
        .err("add system image http://192.0.2.1/a.img now")
        .contains("too small"));
    fs::write(r.dir.join("proc/self/mountinfo"), "").unwrap();
    assert!(r.err("show system image").contains("without EFI"));
    assert!(names(&r.env).is_empty());
    let log = r.fake.log.lock().unwrap();
    assert!(!log.iter().any(|l| l.starts_with("sysupgrade")));
}

#[test]
fn an_older_image_is_named_after_openwrt() {
    let mut r = rig();
    *r.fake.version.lock().unwrap() = "";
    r.add();
    assert_eq!(r.list()[1].0, "openwrt-25.12.7");
}

#[test]
fn only_one_session_changes_the_images() {
    let mut r = rig();
    let env = Env {
        paths: r.env.paths.clone(),
        runner: Box::new(TestRunner(r.fake.clone(), r.dir.clone())),
    };
    let other = Images::locked(&env).unwrap();
    let line = format!("set system image default-boot {VERSION}");
    assert!(r.err(&line).contains("Another session"));
    r.ok("show system image");
    drop(other);
    r.ok(&line);
}

#[test]
fn the_boot_partition_is_checked_before_it_changes() {
    let mut r = rig();
    let line = format!("set system image default-boot {VERSION}");
    r.fake.log.lock().unwrap().clear();
    r.ok(&line);
    let log = std::mem::take(&mut *r.fake.log.lock().unwrap());
    let boot = r.dir.join("boot").to_string_lossy().to_string();
    let umount = format!("umount {boot}");
    let expected = [&umount, &umount, "e2fsck -y", "mount -t", "mount --bind"];
    assert_eq!(log, expected);
    let before = r.boot("grub/grub.cfg");
    r.add();
    let added = r.boot("grub/grub.cfg");
    assert_ne!(before, added);
    for (fails, why) in [("e2fsck", "damaged"), ("umount", "in use")] {
        *r.fake.fails.lock().unwrap() = fails;
        assert!(r.err(&line).contains(why));
    }
    assert_eq!(r.boot("grub/grub.cfg"), added);
}

#[test]
fn tab_offers_the_installed_images() {
    let r = rig();
    let session = Session::interactive(&REGISTRY);
    let offered = |line| {
        let (_, entries) = session.entries_at(&r.env, line);
        entries.into_iter().map(|e| e.label).collect::<Vec<_>>()
    };
    let expected = ["<name>", VERSION];
    assert_eq!(offered("set system image default-boot "), expected);
    assert_eq!(offered("run add "), Vec::<String>::new());
    assert_eq!(offered("add system image ")[0], "<file>");
    let words = offered("");
    assert!(words.is_sorted(), "{words:?}");
}

#[test]
fn factory_reset() {
    let mut r = rig();
    r.answer(&["n"]);
    r.ok("reset system factory-default");
    assert!(r.fake.log.lock().unwrap().is_empty());
    r.ok("reset system factory-default now");
    assert_eq!(*r.fake.log.lock().unwrap(), ["firstboot -y"]);
}
