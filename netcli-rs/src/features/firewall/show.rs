//! The rules of the firewall and of NAT with their counters.
use crate::show::columns::table;

/// One rule of `nft list table`, as fw4 writes them.
struct NftRule<'a> {
    matches: &'a str,
    packets: u64,
    bytes: u64,
    action: &'a str,
    name: &'a str,
}

/// The rules in the output of `nft list table` that have a name.
fn nft_rules(text: &str) -> impl Iterator<Item = NftRule<'_>> {
    text.lines().filter_map(|line| {
        let (rule, name) = line.trim().split_once(" comment \"!fw4: ")?;
        let (matches, rest) = match rule.strip_prefix("counter packets ") {
            Some(rest) => ("", rest),
            None => rule.split_once(" counter packets ")?,
        };
        let mut words = rest.splitn(4, ' ');
        let after_log = |action: &'_ str| {
            let logged = action.strip_prefix("log prefix \"");
            logged.and_then(|l| l.split_once('"')).map(|(_, a)| a.len())
        };
        Some(NftRule {
            matches,
            packets: words.next()?.parse().ok()?,
            bytes: words.nth(1)?.parse().ok()?,
            action: {
                let action = words.next().unwrap_or("");
                let kept = after_log(action).unwrap_or(action.len());
                action[action.len() - kept..].trim_start()
            },
            name: name.strip_suffix('"')?,
        })
    })
}

/// The names of the rules come from `uci/rules.rs`:
/// `<from zone> <to zone> <rule set> <rule>`.
pub fn firewall(text: &str) -> String {
    let mut rows = Vec::new();
    for rule in nft_rules(text) {
        let name: Vec<&str> = rule.name.split(' ').collect();
        let (from, to, set, number) = match name[..] {
            // fw4's own rules: "accept LAN IPv4/IPv6 traffic"
            [_, _, _, "traffic"] => continue,
            [from, to, set, number] => (from, to, set, number),
            _ => continue,
        };
        // a jump into fw4's chain for the verdict
        let action = rule.action.trim_start_matches("jump ");
        let action = action.trim_start_matches("handle_");
        let action = action.split('_').next().unwrap_or(action);
        rows.push(vec![
            from.to_string(),
            to.to_string(),
            set.to_string(),
            number.to_string(),
            match action {
                "" => "accept".to_string(), // left to the zones
                action => action.to_string(),
            },
            rule.packets.to_string(),
            rule.bytes.to_string(),
            match number.starts_with("ipv6-") {
                true => "what IPv6 needs to work".to_string(),
                false => rule.matches.replace("meta ", ""),
            },
        ]);
    }
    if rows.is_empty() {
        return "No firewall rules are configured\n".into();
    }
    let headers = [
        "From", "To", "Rule set", "Rule", "Action", "Packets", "Bytes", "Match",
    ];
    table(&headers, &rows)
}

/// Counters of the source NAT rules.
pub fn nat_source(text: &str) -> String {
    nat(text, "nat source ")
}

/// Counters of the destination NAT rules.
pub fn nat_destination(text: &str) -> String {
    nat(text, "nat destination ")
}

fn nat(text: &str, prefix: &str) -> String {
    let mut rows = Vec::new();
    for rule in nft_rules(text) {
        if let Some(number) = rule.name.strip_prefix(prefix) {
            rows.push(vec![
                number.to_string(),
                rule.action.to_string(),
                rule.packets.to_string(),
                rule.bytes.to_string(),
                rule.matches.replace("meta ", ""),
            ]);
        }
    }
    if rows.is_empty() {
        return "No rules\n".into();
    }
    table(&["Rule", "Action", "Packets", "Bytes", "Match"], &rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines copied from a running router.
    #[test]
    fn firewall_and_nat_tables() {
        let text = r#"
	chain input_WAN {
		meta nfproto ipv4 icmp type echo-request counter packets 3 bytes 252 jump accept_from_WAN comment "!fw4: WAN LOCAL WAN-LOCAL 10"
		counter packets 7 bytes 400 jump drop_from_WAN comment "!fw4: WAN LOCAL WAN-LOCAL default"
		tcp dport 22 counter packets 1 bytes 2 jump handle_reject comment "!fw4: WAN LOCAL WAN-LOCAL 20"
		tcp dport 23 limit rate 1/second burst 5 packets counter packets 4 bytes 5 log prefix "[ipv4-NAM-A-30-A]" jump accept_from_WAN comment "!fw4: WAN LOCAL A 30"
		counter packets 6 bytes 7 comment "!fw4: any router input 5"
		ct status dnat accept comment "!fw4: Accept port redirections"
	}
	chain srcnat {
		meta nfproto ipv4 oifname "eth1" counter packets 1 bytes 60 masquerade comment "!fw4: nat source 100"
	}
	chain dstnat_WAN {
		meta nfproto ipv4 tcp dport 8080 counter packets 0 bytes 0 dnat ip to 192.168.1.5:80 comment "!fw4: nat destination 10"
	}
"#;
        let table = firewall(text);
        let lines: Vec<&str> = table.lines().skip(2).collect();
        assert_eq!(
            lines,
            [
                "WAN   LOCAL   WAN-LOCAL  10       accept  3        252    nfproto ipv4 icmp type echo-request",
                "WAN   LOCAL   WAN-LOCAL  default  drop    7        400",
                "WAN   LOCAL   WAN-LOCAL  20       reject  1        2      tcp dport 22",
                "WAN   LOCAL   A          30       accept  4        5      tcp dport 23 limit rate 1/second burst 5 packets",
                "any   router  input      5        accept  6        7",
            ]
        );
        let line = |t: String| t.lines().nth(2).unwrap().to_string();
        assert!(line(nat_source(text)).starts_with("100   masquerade  1        60"));
        assert!(line(nat_destination(text)).starts_with("10    dnat ip to 192.168.1.5:80  0"));
        assert_eq!(nat_source(""), "No rules\n");
    }
}
