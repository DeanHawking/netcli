//! A router for the tests of interfaces and their clients.
use crate::config::schema::walk;
use crate::config::tree::Node;
use crate::features::REGISTRY;
use crate::system::paths::Paths;
use crate::system::runner::{Env, RunResult, Runner};
use std::cell::RefCell;
use std::rc::Rc;

pub const LINKS: &str = "\
1: lo: <LOOPBACK,UP,LOWER_UP> mtu 65536 qdisc noqueue state UNKNOWN group default qlen 1000
    link/loopback 00:00:00:00:00:00 brd 00:00:00:00:00:00
    inet 127.0.0.1/8 scope host lo
10: eth0.10@eth0: <BROADCAST,MULTICAST> mtu 1500 qdisc noqueue state DOWN group default qlen 1000
    link/ether 52:54:00:00:00:01 brd ff:ff:ff:ff:ff:ff
2: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500 qdisc fq_codel state UP group default qlen 1000
    link/ether 52:54:00:00:00:01 brd ff:ff:ff:ff:ff:ff
    inet 192.0.2.1/24 brd 192.0.2.255 scope global eth0
       valid_lft forever preferred_lft forever
    inet6 2001:db8::1/64 scope global
    inet6 fe80::1/64 scope link
    RX:  bytes packets errors dropped  missed   mcast
          1290       3      5       7       0       0
    TX:  bytes packets errors dropped carrier collsns
          2770      17      6       8       0       0
3: wg0: <POINTOPOINT,NOARP,UP,LOWER_UP> mtu 1420 qdisc noqueue state UNKNOWN group default qlen 1000
    link/none
";
pub const DUMP: &str = r#"{"interface":[
        {"interface":"wan","up":true,"autostart":true,"uptime":61,"l3_device":"eth0",
         "device":"eth0","proto":"dhcp","ipv4-address":[{"address":"192.0.2.1","mask":24}],
         "route":[{"target":"0.0.0.0","mask":0,"nexthop":"192.0.2.254"}],
         "dns-server":["192.0.2.3"],"data":{"leasetime":3600,"dhcpserver":"192.0.2.2"}},
        {"interface":"pppoe0","up":false,"pending":false,"device":"eth1","proto":"pppoe"}]}"#;

/// Answers `ip`, `uci` and `ubus`, and remembers what else ran.
pub struct Fake {
    dump: String,
    orders: Rc<RefCell<Vec<String>>>,
}

impl Runner for Fake {
    fn run(&self, argv: &[&str]) -> RunResult {
        let stdout = match argv {
            ["ip", ..] => LINKS,
            ["uci", ..] => "network.pppoe0=interface\nnetwork.pppoe0.pppname='pppoe0'\n",
            [.., "dump"] => &self.dump,
            _ => {
                self.orders.borrow_mut().push(argv.join(" "));
                ""
            }
        };
        RunResult {
            stdout: stdout.to_string(),
            stderr: String::new(),
            success: true,
        }
    }
}

pub fn rig(dump: &str) -> (Env, Rc<RefCell<Vec<String>>>) {
    let orders = Rc::new(RefCell::new(Vec::new()));
    let runner = Fake {
        dump: dump.to_string(),
        orders: orders.clone(),
    };
    let env = Env {
        paths: Paths::default(),
        runner: Box::new(runner),
    };
    (env, orders)
}

pub fn tree() -> Node {
    let mut tree = Node::default();
    for path in [
        "ethernet eth0 address dhcp",
        "ethernet eth0 description uplink",
        "ethernet eth0 vif 10",
        "pppoe pppoe0 source-interface eth1",
        "pppoe pppoe1 disable",
        "ethernet eth5 disable",
        "ethernet eth5 vif 7",
    ] {
        let words: Vec<&str> = ["interfaces"].into_iter().chain(path.split(' ')).collect();
        tree.set(&walk(REGISTRY.parts.tree, &words, false).unwrap());
    }
    tree
}
