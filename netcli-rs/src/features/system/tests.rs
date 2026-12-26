//! Users, SSH, clock, log, restarts and images.
use super::login::{KEYS, SHADOW};
use crate::apply::tests::*;
use crate::config::param::ParamType;

const SHADOW_FILE: &str = "root:::0:99999:7:::\ndaemon:*:0:0:99999:7:::\n";

const USER: &str = "set system login user root authentication";

fn login_rig() -> Option<Rig> {
    let r = zone_rig()?;
    fs::write(r.system().place(SHADOW), SHADOW_FILE).unwrap();
    fs::create_dir_all(r.env.paths.etc.join("dropbear")).unwrap();
    fs::write(r.system().place(KEYS), "ssh-rsa AAAA old@host\n").unwrap();
    Some(r)
}

#[test]
fn a_password_is_hashed_and_never_stored_in_plain_text() {
    let Some(mut r) = login_rig() else { return };
    r.ok("set system host-name r1");
    assert!(r.ok("commit").contains("root has no password"));
    assert_eq!(r.file(SHADOW), SHADOW_FILE, "not ours yet");

    r.ok(&format!("{USER} plaintext-password 'pass word'"));
    assert!(!r.ok("commit").contains("no password"));
    let shadow = r.file(SHADOW);
    let hash = shadow[5..].split(':').next().unwrap().to_string();
    assert!(hash.starts_with("$6$") && ParamType::PasswordHash.matches(&hash));
    assert_eq!(shadow, SHADOW_FILE.replacen("::", &format!(":{hash}:"), 1));
    let tree = r.ok("show system login");
    assert!(
        tree.contains(&hash) && !tree.contains("plaintext"),
        "{tree}"
    );
    assert!(r.ok("compare").contains("No changes"));
    r.ok("save");
    r.ok("set system host-name r2");
    r.ok("commit");
    assert_eq!(r.file(SHADOW), shadow, "hashed once");
    let etc = &r.env.paths.etc;
    let out = std::process::Command::new("grep")
        .args(["-r", "pass word"])
        .args([etc, &r.env.paths.run])
        .output();
    assert!(out.unwrap().stdout.is_empty());

    // from a file it is hashed at boot, too
    let boot = r.env.paths.boot_file();
    let text = fs::read_to_string(&boot).unwrap();
    let text = text.replace("encrypted-password", "plaintext-password");
    let text = text.replace(&hash, "x");
    assert!(text.contains("plaintext-password") && !text.contains("$6$"));
    fs::write(&boot, text).unwrap();
    r.reboot();
    assert!(r.file(SHADOW).starts_with("root:$6$") && r.file(SHADOW) != shadow);

    r.ok("delete system login");
    assert!(r.ok("commit").contains("stay as they are"));
    assert!(r.file(SHADOW).starts_with("root:$6$"));
}

#[test]
fn ssh_keys_and_rollback_of_a_password() {
    let Some(mut r) = login_rig() else { return };
    let key = format!("{USER} public-keys me@laptop");
    r.ok(&format!("{key} key AAAAC3Nz"));
    assert!(r.err("commit").contains("'type' must be set"));
    r.ok(&format!("{key} type ssh-ed25519"));
    assert!(r.ok("commit-confirm 1").contains("1 SSH key(s)"));
    assert_eq!(
        r.file(KEYS),
        "ssh-rsa AAAA old@host\nssh-ed25519 AAAAC3Nz me@laptop (netcli)\n"
    );
    assert!(r.file(SHADOW).starts_with("root:!:"), "no password");
    r.expire_timer();
    assert_eq!(r.file(KEYS), "ssh-rsa AAAA old@host\n");
    assert_eq!(r.file(SHADOW), SHADOW_FILE);

    fs::write(r.system().place(KEYS), "").unwrap();
    r.ok("discard");
    r.ok("set service ssh disable-password-authentication");
    assert!(r.ok("commit").contains("nobody can log in over SSH"));
}

#[test]
fn ssh_ports_and_turning_it_off() {
    let Some(mut r) = login_rig() else { return };
    let stock = "config dropbear main\n\toption enable '1'\n\toption PasswordAuth 'on'\n\
                 \toption RootPasswordAuth 'on'\n\toption Port '22'\n\toption mdns '0'\n";
    fs::write(r.env.paths.uci("dropbear"), stock).unwrap();
    r.ok("delete service ssh");
    r.ok("commit");
    assert_eq!(r.uci("dropbear", "main", "enable"), "1", "not ours yet");
    r.ok("set service ssh port 22");
    r.ok("set service ssh port 2222");
    r.ok("set service ssh disable-password-authentication");
    r.ok("commit");
    assert_eq!(r.uci("dropbear", "main", "PasswordAuth"), "off");
    assert_eq!(r.uci("dropbear", "main", "mdns"), "0", "not ours");
    assert_eq!(r.uci("dropbear", "netcli_ssh2", "Port"), "2222");
    assert_eq!(r.uci("dropbear", "netcli_ssh2", "RootPasswordAuth"), "off");
    r.ok("delete service ssh");
    r.ok("commit");
    assert_eq!(r.uci("dropbear", "main", "enable"), "0");
    assert!(!r.file("dropbear").contains("2222"));
}

#[test]
fn clock_and_log() {
    let Some(mut r) = login_rig() else { return };
    r.ok("delete service ntp");
    r.ok("commit");
    assert_eq!(
        r.uci("system", "@system[0]", "timezone"),
        "UTC",
        "not ours yet"
    );
    for line in [
        "set system time-zone Europe/Kyiv",
        "set system syslog host 192.168.1.9 protocol tcp",
        "set service ntp server 0.pool.ntp.org",
        "set service ntp server 2001:db8::1",
        "set service ntp interface eth0",
    ] {
        r.ok(line);
    }
    r.ok("commit");
    r.err("set system time-zone Europe/Nowhere");
    r.ok("discard");
    let get = |r: &Rig, o: &str| r.uci("system", "@system[0]", o);
    assert_eq!(get(&r, "zonename"), "Europe/Kyiv");
    assert_eq!(get(&r, "timezone"), "EET-2EEST,M3.5.0/3,M10.5.0/4");
    assert_eq!(get(&r, "log_ip"), "192.168.1.9");
    assert_eq!(get(&r, "log_port"), "514");
    assert_eq!(get(&r, "log_proto"), "tcp");
    assert_eq!(
        r.uci("system", "ntp", "server"),
        "0.pool.ntp.org 2001:db8::1"
    );
    assert_eq!(r.uci("system", "ntp", "enable_server"), "1");
    assert_eq!(r.uci("system", "ntp", "interface"), "eth0");
    r.ok("set system syslog host 192.168.1.10");
    assert!(r.err("commit").contains("one host only"));
    r.ok("delete system syslog");
    r.ok("delete system time-zone");
    r.ok("delete service ntp");
    r.ok("commit");
    assert_eq!(get(&r, "log_ip"), "");
    assert_eq!(get(&r, "timezone"), "UTC0");
    assert_eq!(r.uci("system", "ntp", "enabled"), "0");
}

#[test]
fn odhcpd_hears_about_the_network() {
    let Some(mut r) = zone_rig() else { return };
    let init = r.env.paths.etc.join("init.d");
    fs::copy(init.join("dnsmasq"), init.join("odhcpd")).unwrap();
    r.ok("commit");
    r.log();
    r.ok("set interfaces ethernet eth0 mtu 1400");
    r.ok("commit");
    assert_eq!(r.log(), ["network reload", "odhcpd reload"]);

    // the LAN goes to a bridge, and back
    r.ok("delete interfaces ethernet eth0 address");
    r.ok("set interfaces bridge br0 address 192.168.1.1/24");
    r.ok("set interfaces bridge br0 member interface eth0");
    for line in [
        "delete firewall zone LAN interface eth0",
        "set firewall zone LAN interface br0",
        "delete interfaces ethernet eth1 dhcpv6-options",
        "delete service router-advert",
    ] {
        r.ok(line);
    }
    r.ok("commit-confirm 1");
    assert!(r.log().contains(&"odhcpd restart".to_string()));
    r.expire_timer();
    assert!(r.log().contains(&"odhcpd restart".to_string()));
}

#[test]
fn reboot_asks_unless_told_otherwise() {
    let Some(mut r) = zone_rig() else { return };
    r.log();
    assert!(r.err("run reboot").contains("put 'now' after"));
    assert!(r.log().is_empty());
    r.ok("run reboot now");
    assert_eq!(r.log().len(), 1);
}

/// A setting that the tree never had belongs to somebody else.
#[test]
fn host_name_and_dns_servers_of_others_stay() {
    let Some(r) = rig() else { return };
    let set = |line: &str| {
        let dir = r.env.paths.etc.join("config");
        let mut uci = std::process::Command::new("uci");
        assert!(uci
            .arg("-c")
            .arg(dir)
            .args(line.split(' '))
            .status()
            .unwrap()
            .success());
    };
    set("set system.@system[0].hostname=attic");
    set("add_list dhcp.@dnsmasq[0].server=9.9.9.9");
    set("commit");
    let mut r = r.booted();
    r.ok("set interfaces ethernet eth0 mtu 1400");
    r.ok("commit");
    let name = |r: &Rig| r.uci("system", "@system[0]", "hostname");
    let dns = |r: &Rig| r.uci("dhcp", "@dnsmasq[0]", "server");
    assert_eq!(name(&r), "attic");
    assert_eq!(dns(&r), "/corp/10.9.9.9 9.9.9.9");

    r.ok("set system host-name r1");
    r.ok("set system name-server 1.1.1.1");
    r.ok("commit");
    assert_eq!(name(&r), "r1");
    assert_eq!(dns(&r), "/corp/10.9.9.9 1.1.1.1");
    r.ok("delete system");
    r.ok("commit");
    assert_eq!(name(&r), "OpenWrt", "the default");
    assert_eq!(dns(&r), "/corp/10.9.9.9");
}
