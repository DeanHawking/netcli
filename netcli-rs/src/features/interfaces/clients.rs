//! DHCP and PPPoE clients. netifd runs them, under the names of UCI sections:
//! `lan`.
use crate::config::address::Family;
use crate::config::interfaces::configured;
use crate::config::tree::Node;
use crate::output::Done;
use crate::show::columns::{aligned, uptime};
use crate::system::json::{flag, list, parse, text, texts, Value};
use crate::system::runner::Env;

/// The interfaces of netifd.
fn netifd(env: &Env) -> Result<Vec<Value>, String> {
    let r = env
        .runner
        .run(&["ubus", "call", "network.interface", "dump"]);
    let dump = parse(&r.stdout).filter(|_| r.success);
    let all = dump.as_ref().map(|d| list(d, "interface").to_vec());
    all.ok_or_else(|| format!("netifd does not answer\n{}", r.stderr))
}

/// Tells netifd what to do with an interface.
fn order(env: &Env, section: &str, verb: &str) -> Result<(), String> {
    let object = format!("network.interface.{section}");
    let r = env.runner.run(&["ubus", "call", &object, verb]);
    r.success.then_some(()).ok_or(r.stderr)
}

/// The DHCP client on an interface, if the configuration has one there.
fn client(env: &Env, tree: &Node, name: &str, family: Family) -> Result<Value, String> {
    let protocol = match family {
        Family::V4 => "dhcp",
        Family::V6 => "dhcpv6",
    };
    let all = configured(tree);
    let config = all.get(name);
    let address = config.and_then(|c| c.get("address"));
    let has = address.is_some_and(|a| a.get(protocol).is_some());
    // a bridge with VLANs has its addresses in VLAN 1
    let device = match config.is_some_and(|c| c.get("enable-vlan").is_some()) {
        true => format!("{name}.1"),
        false => name.to_string(),
    };
    let mut found = netifd(env)?.into_iter().filter(|i| {
        text(i, "proto") == Some(protocol) && text(i, "device") == Some(device.as_str())
    });
    let missing = || format!("{name} has no 'address {protocol}'");
    found.next().filter(|_| has).ok_or_else(missing)
}

fn section(interface: &Value) -> &str {
    text(interface, "interface").unwrap_or("")
}

/// `renew dhcp interface eth0`
pub fn renew(env: &Env, tree: &Node, name: &str, family: Family) -> Done {
    let client = client(env, tree, name, family)?;
    // after `release` the client is not running
    let verb = if flag(&client, "autostart") {
        "renew"
    } else {
        "up"
    };
    order(env, section(&client), verb)?;
    Ok(format!("{name} asks for its lease again\n"))
}

/// `release dhcp interface eth0`
pub fn release(env: &Env, tree: &Node, name: &str, family: Family) -> Done {
    let client = client(env, tree, name, family)?;
    order(env, section(&client), "down")?;
    Ok(format!(
        "{name} gives its lease back; 'renew' or a reboot gets a new one\n"
    ))
}

/// The section of a PPPoE connection and its state.
fn connection(env: &Env, tree: &Node, name: &str) -> Result<Value, String> {
    let missing = || format!("There is no interface {name}");
    let all = configured(tree);
    let config = all.get(name).ok_or_else(missing)?;
    if config.get("disable").is_some() {
        return Err(format!("Interface {name} is disabled"));
    }
    // netifd does not know the name of the device while it is down
    let uci = env.runner.run(&["uci", "-q", "show", "network"]).stdout;
    let value = format!(".pppname='{name}'");
    let section_id = uci.lines().find_map(|l| {
        let path = l.strip_suffix(value.as_str())?;
        path.strip_prefix("network.")
    });
    let section_id = section_id.ok_or_else(missing)?;
    let mut found = netifd(env)?.into_iter();
    found.find(|i| section(i) == section_id).ok_or_else(missing)
}

/// `connect interface pppoe0`
pub fn connect(env: &Env, tree: &Node, name: &str) -> Done {
    let i = connection(env, tree, name)?;
    let state = match (flag(&i, "up"), flag(&i, "pending")) {
        (true, _) => "is connected already",
        (_, true) => "is connecting already",
        _ => {
            order(env, section(&i), "up")?;
            "connects now"
        }
    };
    Ok(format!("{name} {state}\n"))
}

/// `disconnect interface pppoe0`
pub fn disconnect(env: &Env, tree: &Node, name: &str) -> Done {
    let i = connection(env, tree, name)?;
    let running = flag(&i, "up") || flag(&i, "pending");
    if running {
        order(env, section(&i), "down")?;
    }
    let state = match running {
        true => "disconnects now",
        false => "is not connected anyway",
    };
    Ok(format!("{name} {state}\n"))
}

/// `show dhcp client leases`
pub fn leases(env: &Env, only: Option<&str>) -> Done {
    let mut blocks = Vec::new();
    for i in netifd(env)? {
        let device = text(&i, "l3_device").or_else(|| text(&i, "device"));
        // VLAN 1 of a bridge with VLANs is the bridge itself
        let is_it = |name| device == Some(name) || device == Some(&format!("{name}.1"));
        if text(&i, "proto") != Some("dhcp") || only.is_some_and(|name| !is_it(name)) {
            continue;
        }
        let Some(address) = list(&i, "ipv4-address").first() else {
            continue;
        };
        let mask = address.get("mask").and_then(Value::as_u64).unwrap_or(32);
        let mut lines = vec![
            ("Interface", device.unwrap_or("-").to_string()),
            (
                "IP address",
                format!("{}/{mask}", text(address, "address").unwrap_or("-")),
            ),
        ];
        let is_default = |r: &&Value| text(r, "target") == Some("0.0.0.0");
        let router = list(&i, "route").iter().find(is_default);
        let router = router.and_then(|r| text(r, "nexthop"));
        lines.extend(router.map(|r| ("Router", r.to_string())));
        for (label, key) in [("Name server", "dns-server"), ("Domain name", "dns-search")] {
            let values = texts(&i, key);
            if !values.is_empty() {
                lines.push((label, values.join(" ")));
            }
        }
        let data = i.get("data");
        let server = data.and_then(|d| text(d, "dhcpserver"));
        lines.extend(server.map(|s| ("DHCP server", s.to_string())));
        let time = data
            .and_then(|d| d.get("leasetime"))
            .and_then(Value::as_u64);
        lines.extend(time.map(|t| ("Lease time", uptime(t))));
        let since = i.get("uptime").and_then(Value::as_u64);
        lines.extend(since.map(|t| ("Up for", uptime(t))));
        blocks.push(aligned(&lines));
    }
    Ok(match blocks.is_empty() {
        true => "No leases\n".into(),
        false => blocks.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_rig::{rig, tree, DUMP};
    use super::*;

    #[test]
    fn dhcp_clients_are_found_by_their_device() {
        let (env, orders) = rig(DUMP);
        renew(&env, &tree(), "eth0", Family::V4).unwrap();
        release(&env, &tree(), "eth0", Family::V4).unwrap();
        assert_eq!(
            *orders.borrow(),
            [
                "ubus call network.interface.wan renew",
                "ubus call network.interface.wan down"
            ]
        );
        for (name, family) in [("eth0", Family::V6), ("eth1", Family::V4)] {
            let e = renew(&env, &tree(), name, family).unwrap_err();
            assert!(e.contains("has no 'address"), "{e}");
        }
        // a released client has to be started again
        let (env, orders) = rig(&DUMP.replace(r#""autostart":true"#, r#""autostart":false"#));
        renew(&env, &tree(), "eth0", Family::V4).unwrap();
        assert_eq!(*orders.borrow(), ["ubus call network.interface.wan up"]);
    }

    #[test]
    fn pppoe_is_connected_and_disconnected() {
        let (env, orders) = rig(DUMP);
        let done = connect(&env, &tree(), "pppoe0").unwrap();
        assert_eq!(done, "pppoe0 connects now\n");
        let done = disconnect(&env, &tree(), "pppoe0").unwrap();
        assert_eq!(done, "pppoe0 is not connected anyway\n");
        assert_eq!(*orders.borrow(), ["ubus call network.interface.pppoe0 up"]);
        assert!(connect(&env, &tree(), "pppoe1")
            .unwrap_err()
            .contains("disabled"));
        assert!(connect(&env, &tree(), "pppoe7")
            .unwrap_err()
            .contains("There is no interface"));

        let (env, orders) = rig(&DUMP.replace(r#""up":false"#, r#""up":true"#));
        let done = connect(&env, &tree(), "pppoe0").unwrap();
        assert_eq!(done, "pppoe0 is connected already\n");
        disconnect(&env, &tree(), "pppoe0").unwrap();
        assert_eq!(
            *orders.borrow(),
            ["ubus call network.interface.pppoe0 down"]
        );
    }

    #[test]
    fn leases_of_the_dhcp_clients() {
        let (env, _) = rig(DUMP);
        let out = leases(&env, Some("eth0")).unwrap();
        for part in ["192.0.2.1/24", "192.0.2.254", "192.0.2.3", "01:00:00"] {
            assert!(out.contains(part), "{part}: {out}");
        }
        assert_eq!(leases(&env, Some("eth1")).unwrap(), "No leases\n");
    }
}
