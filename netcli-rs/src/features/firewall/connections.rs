//! The table of tracked connections.
use crate::config::address::Family;
use crate::show::columns::table;
use std::net::IpAddr;

/// `/proc/net/nf_conntrack`: the connection as it began, and how answers come.
pub fn connections(text: &str, family: Family) -> String {
    let wanted = if family == Family::V6 { "ipv6" } else { "ipv4" };
    let mut rows = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let (Some(&found), Some(protocol)) = (words.first(), words.get(2)) else {
            continue;
        };
        if found != wanted {
            continue;
        }
        let values =
            |key: &str| -> Vec<&str> { words.iter().filter_map(|w| w.strip_prefix(key)).collect() };
        // each key appears twice: there and back
        let end = |address: &str, port: &str, direction: usize| {
            let Some(address) = values(address).get(direction).copied() else {
                return "-".to_string();
            };
            let address = match address.parse::<IpAddr>() {
                Ok(address) => address.to_string(),
                Err(_) => address.to_string(),
            };
            match values(port).get(direction) {
                Some(port) if address.contains(':') => format!("[{address}]:{port}"),
                Some(port) => format!("{address}:{port}"),
                None => address,
            }
        };
        // offloaded connections have neither timeout nor state
        let before: Vec<&str> = words[4.min(words.len())..]
            .iter()
            .take_while(|w| !w.contains('='))
            .copied()
            .collect();
        let timeout = before.iter().find(|w| w.parse::<u64>().is_ok());
        let state = before.iter().find(|w| w.parse::<u64>().is_err());
        let flag = |name| words.contains(&name);
        let state = match state {
            _ if flag("[OFFLOAD]") || flag("[HW_OFFLOAD]") => "OFFLOAD",
            Some(state) => state,
            None if flag("[UNREPLIED]") => "UNREPLIED",
            None => "",
        };
        rows.push(vec![
            end("src=", "sport=", 0),
            end("dst=", "dport=", 0),
            end("src=", "sport=", 1),
            end("dst=", "dport=", 1),
            protocol.to_string(),
            state.to_string(),
            timeout.unwrap_or(&"n/a").to_string(),
            values("mark=").first().unwrap_or(&"").to_string(),
        ]);
    }
    if rows.is_empty() {
        return "No connections\n".into();
    }
    table(
        &[
            "Original src",
            "Original dst",
            "Reply src",
            "Reply dst",
            "Protocol",
            "State",
            "Timeout",
            "Mark",
        ],
        &rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connections_of_both_families() {
        let text = "ipv4     2 tcp      6 7439 ESTABLISHED src=10.0.0.2 dst=192.0.2.9 sport=1234 dport=443 \
packets=1 bytes=2 src=192.0.2.9 dst=192.0.2.1 sport=443 dport=1234 packets=1 bytes=2 [ASSURED] mark=5 zone=0 use=2\n\
ipv4     2 icmp     1 29 src=10.0.0.2 dst=192.0.2.9 type=8 code=0 id=1 packets=1 bytes=2 [UNREPLIED] \
src=192.0.2.9 dst=10.0.0.2 type=0 code=0 id=1 packets=0 bytes=0 mark=0 zone=0 use=2\n\
ipv4     2 tcp      6 src=10.0.0.3 dst=192.0.2.9 sport=1 dport=2 src=192.0.2.9 dst=192.0.2.1 sport=2 dport=1 [OFFLOAD] mark=0 use=2\n\
ipv6     10 udp      17 9 src=2001:0db8:0000:0000:0000:0000:0000:0001 dst=2001:0db8:0000:0000:0000:0000:0000:0002 sport=5 dport=6 \
src=2001:0db8:0000:0000:0000:0000:0000:0002 dst=2001:0db8:0000:0000:0000:0000:0000:0001 sport=6 dport=5 mark=0 use=2\n";
        let rows = |family| -> Vec<String> {
            let out = connections(text, family);
            let words = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
            out.lines().skip(2).map(words).collect()
        };
        assert_eq!(
            rows(Family::V4),
            [
                "10.0.0.2:1234 192.0.2.9:443 192.0.2.9:443 192.0.2.1:1234 tcp ESTABLISHED 7439 5",
                "10.0.0.2 192.0.2.9 192.0.2.9 10.0.0.2 icmp UNREPLIED 29 0",
                "10.0.0.3:1 192.0.2.9:2 192.0.2.9:2 192.0.2.1:1 tcp OFFLOAD n/a 0",
            ]
        );
        assert_eq!(
            rows(Family::V6),
            ["[2001:db8::1]:5 [2001:db8::2]:6 [2001:db8::2]:6 [2001:db8::1]:5 udp 9 0"]
        );
        assert_eq!(connections("", Family::V4), "No connections\n");
    }
}
