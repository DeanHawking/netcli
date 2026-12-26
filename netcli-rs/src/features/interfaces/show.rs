//! Interfaces as the kernel and netifd see them, under the names that the
//! configuration uses. NetCLI gives the kernel's devices the same names.
use crate::config::interfaces::{configured, kind_of};
use crate::config::tree::{natural, Node};
use crate::output::Done;
use crate::show::columns::{aligned, table};
use crate::system::json::{flag, parse, text, texts};
use crate::system::runner::Env;

/// What `show interfaces` tells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Summary,
    Brief,
    Detail,
    Counters,
    Physical,
}

/// Which interfaces to show.
pub enum Which<'a> {
    All,
    Kind(&'a str),
    One(&'a str),
}

impl Which<'_> {
    fn has(&self, name: &str) -> bool {
        match self {
            Which::All => true,
            Which::Kind(kind) => kind_of(name) == Some(kind),
            Which::One(one) => *one == name,
        }
    }
}

/// One interface in the output of `ip -s addr show`.
struct Link<'a> {
    name: &'a str,
    /// The first line without the number, and the following ones.
    lines: Vec<&'a str>,
}

impl<'a> Link<'a> {
    fn parse_all(text: &'a str) -> Vec<Link<'a>> {
        let mut found: Vec<Link> = Vec::new();
        for line in text.lines() {
            if line.starts_with(char::is_whitespace) {
                if let Some(link) = found.last_mut() {
                    link.lines.push(line);
                }
            } else if let Some((_, first)) = line.split_once(": ") {
                // a VLAN has its parent behind the name: `eth0.10@eth0`
                let name = first.split([':', '@']).next().unwrap_or(first);
                let lines = vec![first];
                found.push(Link { name, lines });
            }
        }
        found
    }

    /// The word after a keyword in the first line.
    fn after(&self, key: &str) -> Option<&'a str> {
        let mut words = self.lines[0].split_whitespace();
        words.find(|w| *w == key)?;
        words.next()
    }

    fn mac(&self) -> &'a str {
        let ether = |l: &&'a str| l.trim_start().strip_prefix("link/ether ");
        let mac = self.lines.iter().find_map(ether);
        mac.and_then(|m| m.split(' ').next()).unwrap_or("n/a")
    }

    /// Without the link-local ones, which every interface has.
    fn addresses(&self) -> Vec<String> {
        let address = |l: &&'a str| {
            let mut words = l.split_whitespace();
            let inet = words.next().is_some_and(|w| w == "inet" || w == "inet6");
            let address = words.next().filter(|a| inet && !a.starts_with("fe80:"))?;
            Some(address.to_string())
        };
        self.lines.iter().filter_map(address).collect()
    }

    /// Administrative state and link: `u/u`, `u/D` or `A/D`.
    fn state(&self) -> String {
        let flags = self.lines[0].split(['<', '>']).nth(1).unwrap_or("");
        let up = flags.split(',').any(|f| f == "UP");
        // tunnels do not know
        let link = matches!(self.after("state"), Some("UP" | "UNKNOWN"));
        let state = (if up { "u" } else { "A" }, if link { "u" } else { "D" });
        format!("{}/{}", state.0, state.1)
    }

    /// The numbers below `RX:` or `TX:`: bytes, packets, errors, dropped, ...
    fn counters(&self, direction: &str) -> Vec<&'a str> {
        let at = |l: &&'a str| l.trim_start().starts_with(direction);
        let numbers = self.lines.iter().position(at);
        let numbers = numbers.and_then(|i| self.lines.get(i + 1));
        numbers.map_or(Vec::new(), |l| l.split_whitespace().collect())
    }
}

/// `show interfaces ...`
pub fn show(env: &Env, tree: &Node, which: &Which, view: View) -> Done {
    if let (View::Physical, Which::One(name)) = (view, which) {
        return physical(env, name);
    }
    let r = env.runner.run(&["ip", "-s", "addr", "show"]);
    if !r.success {
        return Err(r.stderr);
    }
    let configured = configured(tree);
    let mut links = Link::parse_all(&r.stdout);
    links.retain(|l| which.has(l.name));
    links.sort_by(|a, b| natural(a.name, b.name));
    // a connection that is down has no device
    let missing = |name: &&String| which.has(name) && links.iter().all(|l| l.name != **name);
    let mut missing: Vec<&String> = configured.keys().filter(missing).collect();
    missing.sort_by(|a, b| natural(a, b));
    if let (true, true, Which::One(name)) = (links.is_empty(), missing.is_empty(), which) {
        return Err(format!("There is no interface {name}"));
    }
    let config = |name: &str| configured.get(name).copied();
    let description = |name: &str| {
        let node = config(name).and_then(|c| c.get("description"));
        node.and_then(|d| d.names().next()).unwrap_or("")
    };
    let is_off = |name: &str| config(name).is_some_and(|c| c.get("disable").is_some());
    // a VLAN goes down with its port
    let disabled = |name: &str| is_off(name) || name.split('.').next().is_some_and(is_off);
    Ok(match view {
        View::Counters => counters(&links),
        View::Detail => {
            let blocks = links.iter().map(|l| detail(l, description(l.name)));
            let down = missing.iter().map(|name| {
                let state = if disabled(name) {
                    "Disabled"
                } else {
                    "Not connected"
                };
                format!("{name}: {state}\n")
            });
            blocks.chain(down).collect::<Vec<_>>().join("\n")
        }
        View::Summary | View::Brief | View::Physical => {
            let mut rows = Vec::new();
            for l in &links {
                let mut addresses = l.addresses().into_iter();
                rows.push(vec![
                    l.name.to_string(),
                    addresses.next().unwrap_or_else(|| "-".into()),
                    l.mac().to_string(),
                    l.after("mtu").unwrap_or("n/a").to_string(),
                    l.state(),
                    description(l.name).to_string(),
                ]);
                rows.extend(addresses.map(|a| vec![String::new(), a]));
            }
            for name in missing {
                let state = if disabled(name) { "A/D" } else { "u/D" };
                let row = [name, "-", "n/a", "n/a", state, description(name)];
                rows.push(row.map(String::from).to_vec());
            }
            if rows.is_empty() {
                return Ok("No interfaces\n".into());
            }
            summary(rows, matches!(view, View::Brief))
        }
    })
}

fn summary(mut rows: Vec<Vec<String>>, brief: bool) -> String {
    let headers = [
        "Interface",
        "IP address",
        "MAC",
        "MTU",
        "S/L",
        "Description",
    ];
    let mut headers = headers.to_vec();
    if brief {
        headers.drain(2..4);
        for row in rows.iter_mut().filter(|r| r.len() > 2) {
            row.drain(2..4);
        }
    }
    format!(
        "S/L is state/link: u = up, D = down, A = switched off with 'disable'\n{}",
        table(&headers, &rows)
    )
}

/// What `ip` tells, with the description before the counters.
fn detail(link: &Link, description: &str) -> String {
    let mut text = String::new();
    for line in &link.lines {
        if line.trim_start().starts_with("RX:") {
            if !description.is_empty() {
                text.push_str(&format!("    Description: {description}\n"));
            }
            text.push('\n');
        }
        text.push_str(&format!("{}\n", line.trim_end()));
    }
    text
}

fn counters(links: &[Link]) -> String {
    let rows = links.iter().map(|l| {
        let (rx, tx) = (l.counters("RX:"), l.counters("TX:"));
        let mut row = vec![l.name.to_string()];
        // packets come before bytes
        for (numbers, i) in [
            (&rx, 1),
            (&rx, 0),
            (&tx, 1),
            (&tx, 0),
            (&rx, 3),
            (&tx, 3),
            (&rx, 2),
            (&tx, 2),
        ] {
            row.push(numbers.get(i).unwrap_or(&"-").to_string());
        }
        row
    });
    let headers = [
        "Interface",
        "Rx packets",
        "Rx bytes",
        "Tx packets",
        "Tx bytes",
        "Rx dropped",
        "Tx dropped",
        "Rx errors",
        "Tx errors",
    ];
    table(&headers, &rows.collect::<Vec<_>>())
}

/// Speed and link modes, which netifd reads from the driver.
fn physical(env: &Env, name: &str) -> Done {
    let argument = format!("{{\"name\":\"{name}\"}}");
    let status = env
        .runner
        .run(&["ubus", "call", "network.device", "status", &argument]);
    let status = parse(&status.stdout).filter(|s| flag(s, "present"));
    let Some(s) = status else {
        return Err(format!("There is no interface {name}"));
    };
    let yes_no = |key| if flag(&s, key) { "yes" } else { "no" }.to_string();
    let modes = |key| match texts(&s, key) {
        modes if modes.is_empty() => "not reported".to_string(),
        modes => modes.join(" "),
    };
    let driver = format!("/sys/class/net/{name}/device/driver");
    let driver = env.runner.run(&["readlink", &driver]).stdout;
    let driver = driver.trim().rsplit('/').next().unwrap_or("");
    let or_unknown = |text: &str| if text.is_empty() { "unknown" } else { text }.to_string();
    // `1000F`: the number of megabits, full or half duplex
    let speed = text(&s, "speed").unwrap_or("");
    let speed = match (speed.strip_suffix('F'), speed.strip_suffix('H')) {
        (Some(n), _) => format!("{n} Mbit/s, full duplex"),
        (_, Some(n)) => format!("{n} Mbit/s, half duplex"),
        _ => or_unknown(speed),
    };
    let lines = [
        ("Link detected", yes_no("carrier")),
        ("Speed", speed),
        ("Auto-negotiation", yes_no("autoneg")),
        ("Supported modes", modes("link-supported")),
        ("Offered modes", modes("link-advertising")),
        ("Modes of the other end", modes("link-partner-advertising")),
        ("MAC address", or_unknown(text(&s, "macaddr").unwrap_or(""))),
        ("Driver", or_unknown(driver)),
    ];
    Ok(aligned(&lines))
}

#[cfg(test)]
mod tests {
    use super::super::test_rig::{rig, tree, DUMP};
    use super::*;

    fn shown(which: Which, view: View) -> Done {
        show(&rig(DUMP).0, &tree(), &which, view)
    }

    #[test]
    fn summary_has_all_interfaces_in_order() {
        let out = shown(Which::All, View::Summary).unwrap();
        let lines: Vec<Vec<&str>> = out
            .lines()
            .skip(3)
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(
            lines[0],
            [
                "eth0",
                "192.0.2.1/24",
                "52:54:00:00:00:01",
                "1500",
                "u/u",
                "uplink"
            ]
        );
        assert_eq!(lines[1], ["2001:db8::1/64"]);
        assert_eq!(
            lines[2],
            ["eth0.10", "-", "52:54:00:00:00:01", "1500", "A/D"]
        );
        assert_eq!(lines[4], ["wg0", "-", "n/a", "1420", "u/u"]);
        assert_eq!(lines[5][..5], ["eth5", "-", "n/a", "n/a", "A/D"]);
        assert_eq!(lines[6][..5], ["eth5.7", "-", "n/a", "n/a", "A/D"]);
        assert_eq!(lines[7], ["pppoe0", "-", "n/a", "n/a", "u/D"]);
        assert_eq!(lines[8], ["pppoe1", "-", "n/a", "n/a", "A/D"]);
    }

    #[test]
    fn one_kind_or_one_interface() {
        let out = shown(Which::Kind("pppoe"), View::Brief).unwrap();
        assert!(!out.contains("eth0") && out.contains("pppoe1"), "{out}");
        assert_eq!(
            shown(Which::Kind("bridge"), View::Brief).unwrap(),
            "No interfaces\n"
        );
        let out = shown(Which::One("eth0"), View::Detail).unwrap();
        assert!(out.starts_with("eth0: <BROADCAST"), "{out}");
        assert!(out.contains("    Description: uplink\n\n    RX:"), "{out}");
        assert!(!out.contains("eth0.10"), "{out}");
        assert!(shown(Which::One("pppoe0"), View::Detail)
            .unwrap()
            .contains("Not connected"));
        assert!(shown(Which::One("eth7"), View::Detail).is_err());
    }

    #[test]
    fn counters_have_packets_before_bytes() {
        let out = shown(Which::One("eth0"), View::Counters).unwrap();
        let line: Vec<&str> = out.lines().last().unwrap().split_whitespace().collect();
        assert_eq!(
            line,
            ["eth0", "3", "1290", "17", "2770", "7", "8", "5", "6"]
        );
    }
}
