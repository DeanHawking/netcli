//! `commit`, `commit-confirm`, `rollback` and the archive.
use super::*;
use crate::apply::archive::KEEP_REVISIONS;
use crate::config::file;

#[test]
fn commit_applies_and_reloads_only_what_changed() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok("set interfaces ethernet eth0 address 10.0.0.1/24");
    r.ok("set interfaces ethernet eth0 address 10.0.1.1/24");
    r.ok("set interfaces ethernet eth0 mtu 1400");
    r.ok("set interfaces ethernet eth2 disable");
    assert_eq!(r.lan(), "192.168.1.1/24", "not applied before commit");
    assert_eq!(r.ok("commit"), "");
    assert_eq!(r.lan(), "10.0.0.1/24 10.0.1.1/24");
    assert_eq!(r.uci("network", "netcli_eth0", "mtu"), "1400");
    assert_eq!(r.uci("network", "eth2", "disabled"), "1");
    assert_eq!(r.log(), ["network reload"]);

    r.ok("set system host-name r1");
    r.ok("set system name-server 9.9.9.9");
    r.ok("set system name-server 1.1.1.1");
    r.ok("commit");
    assert_eq!(r.uci("system", "@system[0]", "hostname"), "r1");
    assert_eq!(r.uci("system", "@system[0]", "timezone"), "UTC");
    assert_eq!(
        r.uci("dhcp", "@dnsmasq[0]", "server"),
        "/corp/10.9.9.9 9.9.9.9 1.1.1.1"
    );
    assert_eq!(r.log(), ["system reload", "dnsmasq reload"]);
    assert!(r.ok("commit").contains("Nothing to commit"));

    r.ok("delete system");
    r.ok("delete interfaces ethernet eth0 mtu");
    r.ok("commit");
    assert_eq!(r.uci("dhcp", "@dnsmasq[0]", "server"), "/corp/10.9.9.9");
    // as an `option`, dnsmasq's init script would ignore it
    assert!(r.file("dhcp").contains("list server '/corp/10.9.9.9'"));
    assert_eq!(r.uci("system", "@system[0]", "hostname"), "OpenWrt");
    assert_eq!(r.uci("network", "netcli_eth0", "mtu"), "");
}

/// `rollback` only changes the candidate.
#[test]
fn rollback_loads_the_candidate_and_commit_applies_it() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    r.ok("commit");
    r.log();
    r.ok("rollback 1");
    assert_eq!(r.lan(), "10.0.0.1/24");
    assert!(r.log().is_empty());
    assert!(r.ok("compare").contains("+ address 192.168.1.1/24"));
    r.ok("commit");
    assert_eq!(r.lan(), "192.168.1.1/24");
    assert_eq!(r.log(), ["network reload"]);
    r.ok("rollback 1");
    assert!(r.ok("compare").contains("+ address 10.0.0.1/24"));
    r.ok("discard");
    assert!(r.err("rollback 3").contains("no configuration 3"));
}

#[test]
fn the_commit_log_and_old_revisions() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name r1");
    r.ok("commit comment 'new name'");
    r.ok("save");
    r.ok("set system host-name r2");
    r.ok("commit");
    let log = r.ok("run show system commit");
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 4, "{log}");
    assert!(lines[0].starts_with("0 ") && lines[0].ends_with("via cli"));
    assert!(lines[1].starts_with("1 ") && lines[1].ends_with("via cli"));
    assert_eq!(lines[2], "    new name");
    assert!(lines[3].starts_with("2 ") && lines[3].ends_with("via init"));

    let r2 = "[edit system]\n- host-name r1\n+ host-name r2\n";
    assert_eq!(r.ok("run show system commit diff 0"), r2);
    assert_eq!(r.ok("compare 0 1"), r2);
    assert_eq!(r.ok("compare saved"), r2);
    assert!(r
        .err("run show system commit diff 2")
        .contains("no configuration 3"));
    assert_eq!(
        r.ok("run show system commit file 0 compare 1 commands"),
        "set system host-name 'r2'\n"
    );
    let file = r.ok("run show system commit file 1");
    assert!(file.contains("host-name r1") && !file.contains("new name"));
    assert_eq!(r.ok("compare 0"), "No changes since revision 0.\n");
    assert_eq!(r.ok("compare 1 1"), "No changes from revision 1 to 1.\n");
    r.ok("set system host-name r3");
    assert!(r.ok("compare 1").contains("- host-name r1\n+ host-name r3"));
    assert_eq!(r.ok("compare commands"), "set system host-name 'r3'\n");
    r.ok("edit interfaces");
    assert!(r.ok("compare").starts_with("No changes"));
    r.ok("top");

    // only what stays is logged
    r.ok("commit-confirm 1 comment risky");
    assert!(r.ok("run show system commit").contains("risky"));
    r.expire_timer();
    assert_eq!(r.ok("run show system commit"), log);
    r.ok("discard");
    r.ok("set system host-name r3");
    r.ok("commit-confirm comment kept");
    r.ok("confirm");
    assert!(r.ok("run show system commit").contains("    kept\n"));

    // booting returns to the saved configuration, which is a change
    r.reboot();
    let log = r.ok("run show system commit");
    assert!(log.lines().next().unwrap().ends_with("via boot"), "{log}");
    r.reboot();
    assert_eq!(r.ok("run show system commit"), log);
    r.ok("rollback-soft 1");
    assert!(r.ok("compare").contains("+ host-name r3"));
}

/// Up to 0.2.8 the archive had no log, and not the running configuration.
#[test]
fn an_archive_of_an_older_version() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name r1");
    r.ok("commit");
    r.ok("save");
    let archive = r.system().paths().archive();
    for (_, path) in r.system().revisions() {
        let text = fs::read_to_string(&path).unwrap();
        fs::write(path, text.split_once('\n').unwrap().1).unwrap();
    }
    fs::remove_file(archive.join("000002")).unwrap();
    let log = r.ok("run show system commit");
    assert_eq!(log.matches("before NetCLI kept").count(), 2, "{log}");
    let changes = r.ok("compare 1");
    assert!(changes.contains("+     host-name r1"), "{changes}");
    r.ok("set system host-name r2");
    r.ok("commit");
    assert!(r.ok("compare 1").contains("- host-name r1"));
    assert!(r.ok("compare 2").contains("host-name r2"));
    assert!(!r.ok("compare 2").contains("r1"));
}

#[test]
fn commits_that_cannot_work_change_nothing() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    let before = (r.file("network"), r.file("dhcp"));
    let mut refused = |lines: &[&str], why: &str| {
        for l in lines {
            r.ok(l);
        }
        for commit in ["commit", "commit-confirm 1"] {
            let out = r.err(commit);
            assert!(
                out.contains(why) && out.contains("Nothing was committed"),
                "{out}"
            );
        }
        assert_eq!((r.file("network"), r.file("dhcp")), before);
        assert!(!r.env.paths.pending().exists());
        r.ok("discard");
    };
    refused(
        &["set interfaces ethernet eth0 address dhcp"],
        "cannot be combined",
    );
    r.fake.spawn_fails.store(true, Ordering::SeqCst);
    r.ok(NEW_LAN);
    assert!(r.err("commit-confirm 1").contains("nothing was changed"));
    assert_eq!(r.file("network"), before.0);
    assert!(!r.env.paths.pending().exists());
    assert!(
        r.err("rollback 1").contains("no configuration"),
        "no revision left behind"
    );
    assert!(r.log().is_empty());
}

#[test]
fn staged_changes_of_other_tools_are_neither_applied_nor_lost() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    // fixed location; leave alone what this machine really has there
    let delta = Path::new("/tmp/.uci/network");
    if delta.exists() || fs::create_dir_all("/tmp/.uci").is_err() {
        return;
    }
    fs::write(delta, "network.lan.foreign='1'\n").unwrap();
    r.ok("commit");
    let kept = fs::read_to_string(delta);
    fs::remove_file(delta).unwrap();
    assert!(!r.file("network").contains("foreign"));
    assert_eq!(kept.unwrap(), "network.lan.foreign='1'\n");
}

#[test]
fn a_commit_of_another_session_is_not_overwritten() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name mine");
    let mut other = Session::new(&REGISTRY);
    for line in ["configure", DEL_LAN, NEW_LAN, "commit"] {
        assert!(
            other.process_line(&r.env, &mut Vec::new(), line).ok,
            "{line}"
        );
    }
    assert!(r.err("commit").contains("Another session"));
    assert_eq!(r.lan(), "10.0.0.1/24");
    r.ok("discard");
    r.ok("set system host-name mine");
    r.ok("commit");
    assert_eq!(r.lan(), "10.0.0.1/24");
}

#[test]
fn a_commit_that_does_not_work_is_undone() {
    for commit in ["commit", "commit-confirm 1"] {
        let Some(r) = rig() else { return };
        let mut r = r.booted();
        let files = |r: &Rig| ["network", "system", "dhcp"].map(|p| r.file(p));
        let (before, revisions) = (files(&r), r.system().revisions().len());
        *r.fake.crash.lock().unwrap() = Some(("dnsmasq", r.env.paths.uci("system"), "broken"));
        r.ok(DEL_LAN);
        r.ok(NEW_LAN);
        r.ok("set system host-name broken");
        let out = r.err(commit);
        assert!(
            out.contains("dnsmasq does not run: see 'show log | match dnsmasq'"),
            "{out}"
        );
        assert!(
            out.contains("in effect again") && out.contains("Nothing was committed"),
            "{out}"
        );
        assert_eq!(files(&r), before);
        assert_eq!(r.system().revisions().len(), revisions);
        assert!(r.err("confirm").contains("no commit to confirm"));
        // the changes are still there, to be corrected
        assert!(r.ok("compare").contains("10.0.0.1/24"));
        r.ok("set system host-name fine");
        assert_eq!(r.ok("commit"), "");
        assert_eq!(r.lan(), "10.0.0.1/24");
    }
}

#[test]
fn a_service_that_keeps_restarting_is_named() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    *r.fake.crash.lock().unwrap() = Some(("dnsmasq", r.env.paths.uci("system"), "broken"));
    r.fake.flaps.store(true, Ordering::SeqCst);
    r.ok("set system host-name broken");
    assert!(r.err("commit").contains("dnsmasq does not run"));
}

/// Otherwise nothing could be committed any more.
#[test]
fn a_service_that_did_not_run_before_is_only_mentioned() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    *r.fake.crash.lock().unwrap() = Some(("dnsmasq", r.env.paths.uci("system"), "config"));
    r.ok("set system host-name x");
    assert!(r.ok("commit").contains("Warning: dnsmasq does not run"));
}

#[test]
fn an_old_configuration_that_cannot_be_restored_is_not_claimed_to_be() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    let system = r.env.paths.uci("system");
    r.ok("set system host-name broken");
    *r.fake.crash.lock().unwrap() = Some(("dnsmasq", system.clone(), "broken"));
    // in the way of the temporary file, once the commit has written its own
    *r.fake.blocks.lock().unwrap() = Some(file::beside(&system, ".netcli-new"));
    let out = r.err("commit");
    assert!(out.contains("could NOT be restored"), "{out}");
    assert!(!out.contains("in effect again"), "{out}");
}

#[test]
fn addresses_of_networks_are_refused() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set interfaces ethernet eth0 address 10.0.0.0/24");
    assert!(r
        .err("commit")
        .contains("10.0.0.0/24 is not the address of a host"));
    assert!(r.log().is_empty());
}

#[test]
fn an_mtu_beyond_the_hardware_is_refused() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set interfaces ethernet eth0 mtu 4001");
    assert!(r.err("commit").contains("supports an MTU of 4000 at most"));
    r.ok("set interfaces ethernet eth0 mtu 4000");
    r.ok("commit");
}

#[test]
fn a_failing_reload_is_undone() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    r.fake.reload_fails.store(true, Ordering::SeqCst);
    let out = r.err("commit-confirm 1");
    assert!(out.contains("reload failed for: network"), "{out}");
    assert!(out.contains("was restored, but"), "{out}");
    assert_eq!(r.lan(), "192.168.1.1/24");
}

#[test]
fn a_failed_line_stops_the_commit() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok("set system host-name x");
    r.err("set system host-name x"); // is there already
    r.err("delete system name-server");
    r.ok("commit");
    r.err("configure"); // a script starts with it
    r.err("show version");
    r.ok("set system host-name y");
    r.err("set system hostname z");
    r.err("sett system");
    r.err("show nonsense");
    let out = r.err("commit");
    assert!(
        out.contains("  set system hostname z\n  sett system\nNothing"),
        "{out}"
    );
    assert!(
        r.err("commit").contains("These lines failed"),
        "a script goes on"
    );
    assert!(r.file("system").contains("'x'"));
    r.ok("discard");
    r.ok("set system host-name y");
    r.ok("commit");

    // somebody at the terminal may insist
    r.session = Session::interactive(&REGISTRY);
    r.ok("configure");
    r.ok("set system host-name z");
    r.err("set system hostname z");
    assert!(r.err("commit").contains("repeat 'commit'"));
    r.ok("commit");
    // and has seen an error that nothing followed at once
    r.ok("set system host-name a");
    r.err("set system hostname a");
    std::thread::sleep(Duration::from_millis(1100));
    r.ok("set system time-zone UTC");
    r.ok("commit");
}

#[test]
fn revisions_are_pruned() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    for i in 0..KEEP_REVISIONS + 3 {
        r.ok(&format!("set system host-name r{i}"));
        r.ok("commit");
    }
    assert_eq!(r.system().revisions().len(), KEEP_REVISIONS + 1);
    r.ok("rollback 2");
    assert!(r.ok("show system").contains("host-name r20"));
}

#[test]
fn unconfirmed_commit_is_undone_byte_for_byte() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    let before = r.file("network");
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    r.ok("delete interfaces ethernet eth1");
    r.ok("commit-confirm 1");
    assert_eq!(r.lan(), "10.0.0.1/24");
    r.expire_timer();
    assert_eq!(r.file("network"), before);
    assert_eq!(r.log().iter().filter(|l| *l == "network reload").count(), 2);
    assert!(r.ok("compare").starts_with("No changes"));
    assert!(r.ok("show interfaces").contains("192.168.1.1/24"));
    assert!(r.err("confirm").contains("no commit to confirm"));
}

#[test]
fn confirmed_commit_stays() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    assert!(r.ok("commit-confirm").contains("10 minute(s)"));
    r.ok("confirm");
    r.expire_timer();
    assert_eq!(r.lan(), "10.0.0.1/24");
}

/// The timer is armed before the reload.
#[test]
fn dying_during_the_reload_is_still_undone() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    *r.fake.dies_in.lock().unwrap() = "network".into();
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.run("commit-confirm 1")));
    assert!(died.is_err());
    assert_eq!(r.lan(), "10.0.0.1/24");
    r.fake.log.clear_poison();
    r.fake.dies_in.clear_poison();
    r.fake.dies_in.lock().unwrap().clear();
    r.expire_timer();
    assert_eq!(r.lan(), "192.168.1.1/24");
}

/// `commit` and `save` wait for the confirmation.
#[test]
fn nothing_else_happens_while_a_commit_is_unconfirmed() {
    let Some(r) = rig() else { return };
    let mut r = r.booted();
    r.ok(DEL_LAN);
    r.ok(NEW_LAN);
    r.ok("commit-confirm 1");
    assert!(r.err("save").contains("not confirmed yet"));
    r.ok("set system host-name r9");
    assert!(r.err("commit").contains("not confirmed yet"));
    assert!(r.err("commit-confirm 1").contains("not confirmed yet"));
    assert_eq!(r.uci("system", "@system[0]", "hostname"), "OpenWrt");
    r.reboot();
    assert_eq!(
        r.lan(),
        "192.168.1.1/24",
        "reboot returns to the saved state"
    );
    r.reboot();
    assert_eq!(r.lan(), "192.168.1.1/24");
}
