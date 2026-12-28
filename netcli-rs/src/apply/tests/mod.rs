//! These tests use the real `uci`, see `tests/build-uci.sh`. Only the services
//! are played by a `Fake`.
mod boot;
mod commit;
mod home;
mod import;
mod random;
mod recipes;
mod whole_tree;

use super::*;
pub use crate::features::REGISTRY;
pub use crate::registry::Registry;
pub use crate::session::Session;
pub use crate::system::runner::{RunResult, Runner, SystemRunner, NOBODY};
use crate::uci;
pub use std::fs;
pub use std::path::PathBuf;
pub use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
pub use std::sync::{Arc, Mutex};

/// What OpenWrt generates on x86 with two ports.
pub const NETWORK: &str = "
config interface 'loopback'
	option device 'lo'
	option proto 'static'
	option ipaddr '127.0.0.1'
	option netmask '255.0.0.0'

config globals 'globals'
	option ula_prefix 'fd00:1::/48'

config device
	option name 'br-lan'
	option type 'bridge'
	list ports 'eth0'

config interface 'lan'
	option device 'br-lan'
	option proto 'static'
	option ipaddr '192.168.1.1'
	option netmask '255.255.255.0'
	option ip6assign '60'

config interface 'wan'
	option device 'eth1'
	option proto 'dhcp'

config interface 'wan6'
	option device 'eth1'
	option proto 'dhcpv6'
";
pub const DHCP: &str = "
config dnsmasq
	option domainneeded '1'
	list server '/corp/10.9.9.9'

config dhcp 'lan'
	option interface 'lan'

config dhcp 'wan'
	option interface 'wan'
	option ignore '1'
";
pub const SYSTEM: &str = "
config system
	option hostname 'OpenWrt'
	option timezone 'UTC'
";
pub const FIREWALL: &str = "
config defaults
	option input 'REJECT'
	option output 'ACCEPT'
	option forward 'REJECT'

config zone
	option name 'wan'
	list network 'wan'
	option masq '1'

config rule
	option name 'Allow-Hidden'
	option src 'wan'
	option target 'ACCEPT'

config include
	option path '/etc/firewall.user'
";
/// As OpenWrt writes it for two radios.
pub const WIRELESS: &str = "
config wifi-device 'radio0'
	option type 'mac80211'
	option path 'platform/soc/18000000.wifi'
	option band '2g'
	option channel '1'
	option htmode 'HE20'

config wifi-iface 'default_radio0'
	option device 'radio0'
	option network 'lan'
	option mode 'ap'
	option ssid 'OpenWrt'
	option encryption 'none'
	option disabled '1'

config wifi-device 'radio1'
	option type 'mac80211'
	option path 'platform/soc/18000000.wifi+1'
	option band '5g'
	option channel '36'
	option htmode 'HE80'

config wifi-iface 'default_radio1'
	option device 'radio1'
	option network 'lan'
	option mode 'ap'
	option ssid 'OpenWrt'
	option encryption 'none'
	option disabled '1'
";
pub const BOOT: &str =
    "interfaces {\n    ethernet eth0 {\n        address 192.168.1.1/24\n    }\n    \
                    ethernet eth1 {\n        address dhcp\n    }\n}\n";

#[derive(Default)]
pub struct Fake {
    pub log: Mutex<Vec<String>>,
    pub spawned: Mutex<Vec<Vec<String>>>,
    pub spawn_fails: AtomicBool,
    /// Name of the init script that kills its caller.
    pub dies_in: Mutex<String>,
    pub reload_fails: AtomicBool,
    /// A directory to be made by the first service that is reloaded.
    pub blocks: Mutex<Option<PathBuf>>,
    /// A service that ends with this text in its file, and the file.
    pub crash: Mutex<Option<(&'static str, PathBuf, &'static str)>>,
    /// It is started again and only seldom found stopped.
    pub flaps: AtomicBool,
    pub looks: AtomicU32,
    pub answers: Mutex<Vec<&'static str>>,
}

struct TestRunner(Arc<Fake>);

impl Runner for TestRunner {
    fn run(&self, argv: &[&str]) -> RunResult {
        let name = argv[0].rsplit('/').next().unwrap();
        let entry = match name {
            "logger" => format!("log {}", argv[3]),
            "ubus" => argv.join(" "),
            _ => format!("{name} {}", argv.get(1).unwrap_or(&"")),
        };
        if argv.contains(&"reload") {
            if let Some(dir) = self.0.blocks.lock().unwrap().take() {
                fs::create_dir(dir).unwrap();
            }
        }
        if !argv.contains(&"list") && !["fw4", "ip"].contains(&name) {
            self.0.log.lock().unwrap().push(entry);
        }
        assert_ne!(*self.0.dies_in.lock().unwrap(), name, "killed here");
        let crash = self.0.crash.lock().unwrap().clone();
        let crashed =
            crash.filter(|(_, file, text)| fs::read_to_string(file).unwrap().contains(text));
        let stdout = match crashed {
            Some((service, ..)) if argv.contains(&"list") => {
                let look = self.0.looks.fetch_add(1, Ordering::SeqCst);
                let runs = self.0.flaps.load(Ordering::SeqCst) && look % 4 != 1;
                format!(r#"{{"{service}": {{"instances": {{"a": {{"running": {runs}}}}}}}}}"#)
            }
            _ if name == "ip" => "2: eth0: mtu 1500\\    minmtu 68 maxmtu 4000 ".into(),
            _ => String::new(),
        };
        RunResult {
            stdout,
            stderr: String::new(),
            success: !self.0.reload_fails.load(Ordering::SeqCst),
        }
    }
    fn run_shielded(&self, argv: &[&str], stdin: &str) -> RunResult {
        match argv[0] {
            "uci" => SystemRunner.run_shielded(argv, stdin),
            _ => self.run(argv),
        }
    }
    fn run_visible(&self, argv: &[&str]) -> bool {
        self.0.log.lock().unwrap().push(argv.join(" "));
        !self.0.reload_fails.load(Ordering::SeqCst)
    }
    fn pause(&self, _: Duration) {}
    fn ask(&self, _question: &str) -> Result<String, String> {
        let answer = self.0.answers.lock().unwrap().pop();
        answer.map(String::from).ok_or(NOBODY.into())
    }
    fn spawn_detached(&self, argv: &[&str]) -> bool {
        let argv = argv.iter().map(|a| a.to_string()).collect();
        self.0.spawned.lock().unwrap().push(argv);
        !self.0.spawn_fails.load(Ordering::SeqCst)
    }
}

pub struct Rig {
    pub dir: PathBuf,
    pub env: Env,
    pub fake: Arc<Fake>,
    pub session: Session,
    registry: &'static Registry,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// `None` where `uci` is not installed; CI must have it.
pub fn rig() -> Option<Rig> {
    rig_of(&REGISTRY)
}

/// With the features of this registry.
pub fn rig_of(registry: &'static Registry) -> Option<Rig> {
    if std::process::Command::new("uci").output().is_err() {
        assert!(std::env::var_os("CI").is_none(), "uci is not on PATH");
        eprintln!("skipped: uci is not on PATH, see tests/build-uci.sh");
        return None;
    }
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("netcli-apply-{}-{n}", std::process::id()));
    let paths = Paths::below(&dir);
    // settings of the kernel
    for (path, value) in [
        ("net/ipv4/tcp_fin_timeout", "60\n"),
        ("net/netfilter/nf_conntrack_max", "15360\n"),
    ] {
        let path = paths.root.join("proc/sys").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, value).unwrap();
    }
    for d in ["config", "init.d", "netcli"] {
        fs::create_dir_all(paths.etc.join(d)).unwrap();
    }
    fs::write(paths.uci("network"), NETWORK).unwrap();
    fs::write(paths.uci("dhcp"), DHCP).unwrap();
    fs::write(paths.uci("system"), SYSTEM).unwrap();
    fs::write(paths.uci("firewall"), FIREWALL).unwrap();
    fs::write(paths.uci("wireless"), WIRELESS).unwrap();
    fs::write(paths.boot_file(), BOOT).unwrap();
    for s in ["network", "system", "dnsmasq", "firewall"] {
        fs::write(paths.etc.join("init.d").join(s), "").unwrap();
    }
    let protocols = paths.root.join("lib/netifd/proto");
    fs::create_dir_all(&protocols).unwrap();
    for p in ["ppp", "wireguard"] {
        fs::write(protocols.join(p).with_extension("sh"), "").unwrap();
    }
    let programs = paths.root.join("usr/sbin");
    fs::create_dir_all(&programs).unwrap();
    fs::write(programs.join("hostapd"), "").unwrap();
    let fake = Arc::new(Fake::default());
    Some(Rig {
        dir,
        env: Env {
            paths,
            runner: Box::new(TestRunner(fake.clone())),
        },
        fake,
        session: Session::new(registry),
        registry,
    })
}

impl Rig {
    pub fn system(&self) -> System<'_> {
        System {
            env: &self.env,
            parts: &self.registry.parts,
        }
    }
    pub fn run(&mut self, line: &str) -> (bool, String) {
        let mut out = Vec::new();
        let step = self.session.process_line(&self.env, &mut out, line);
        (step.ok, String::from_utf8(out).unwrap())
    }
    pub fn ok(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(ok, "{line}: {out}");
        out
    }
    pub fn err(&mut self, line: &str) -> String {
        let (ok, out) = self.run(line);
        assert!(!ok, "{line} must fail: {out}");
        out
    }
    pub fn booted(mut self) -> Rig {
        self.system().boot().unwrap();
        self.log();
        self.ok("configure");
        self
    }
    /// Power off and on: tmpfs and processes are gone.
    pub fn reboot(&mut self) {
        fs::remove_dir_all(&self.env.paths.run).unwrap();
        self.system().boot().unwrap();
        self.session = Session::new(self.registry);
        self.ok("configure");
    }
    pub fn log(&self) -> Vec<String> {
        std::mem::take(&mut self.fake.log.lock().unwrap())
    }
    pub fn file(&self, package: &str) -> String {
        fs::read_to_string(self.system().place(package)).unwrap()
    }
    /// `uci get`, list values separated by spaces.
    pub fn uci(&self, package: &str, section: &str, option: &str) -> String {
        let out = std::process::Command::new("uci")
            .arg("-c")
            .arg(self.env.paths.etc.join("config"))
            .args(["-q", "get", &format!("{package}.{section}.{option}")])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }
    pub fn lan(&self) -> String {
        self.uci("network", "lan", "ipaddr")
    }
    pub fn expire_timer(&self) {
        let argv = self.fake.spawned.lock().unwrap().last().unwrap().clone();
        assert_eq!(argv[1], "--rollback-timer");
        let seconds = argv[3].parse().unwrap();
        self.system().run_timer(&argv[2], seconds, Duration::ZERO);
    }
}

pub const NEW_LAN: &str = "set interfaces ethernet eth0 address 10.0.0.1/24";
pub const DEL_LAN: &str = "delete interfaces ethernet eth0 address";

/// The configuration to start with.
pub const DEFAULT: &str = include_str!("../../../../tests/config.boot");

/// A configuration with firewall zones.
pub const ZONES: &str = include_str!("zones.boot");

/// A router with the ports as in `NETWORK`: LAN on eth0.
pub fn rig_with(config: &str) -> Option<Rig> {
    let r = rig()?;
    fs::write(r.env.paths.boot_file(), swapped(config)).unwrap();
    Some(r.booted())
}

pub fn swapped(config: &str) -> String {
    let config = config.replace("eth0", "eth-").replace("eth1", "eth0");
    config.replace("eth-", "eth1")
}

pub fn default_rig() -> Option<Rig> {
    rig_with(DEFAULT)
}

pub fn zone_rig() -> Option<Rig> {
    rig_with(ZONES)
}

/// Names of the firewall rules with their target, in order.
pub fn rules(r: &Rig) -> Vec<String> {
    let dir = r.env.paths.etc.join("config").display().to_string();
    let argv = ["uci", "-X", "-c", &dir, "show", "firewall"];
    let sections = uci::parse(&SystemRunner.run(&argv).stdout);
    let rules = sections.iter().filter(|s| s.kind == "rule");
    rules
        .filter(|s| !s.options.contains_key("enabled"))
        .map(|s| {
            let target = s.options.get("target").map_or("", |t| &t[0]);
            format!("{}: {target}", s.options["name"][0])
        })
        .collect()
}
