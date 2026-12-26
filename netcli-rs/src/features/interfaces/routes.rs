//! Tables of routes and neighbours, from what `ip` prints.
use crate::config::address::Family;
use crate::show::columns::table;

/// `ip neigh show`: Address, then pairs of a keyword and its value, and the
/// state at the end.
pub fn neighbors(text: &str, only: Option<&str>) -> String {
    let mut rows = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let after = |key| {
            let at = words.iter().position(|w| *w == key)?;
            words.get(at + 1).copied()
        };
        let (Some(address), Some(device)) = (words.first(), after("dev")) else {
            continue;
        };
        if only.is_some_and(|name| name != device) {
            continue;
        }
        let state = words.last().copied().unwrap_or("-");
        let row = [address, device, after("lladdr").unwrap_or("-"), state];
        rows.push(row.map(String::from).to_vec());
    }
    if rows.is_empty() {
        return "No neighbors\n".into();
    }
    table(&["Address", "Interface", "MAC address", "State"], &rows)
}

/// `ip route show`: a destination followed by pairs of a keyword and its value.
pub fn routes(text: &str, family: Family) -> String {
    let default = match family {
        Family::V4 => "0.0.0.0/0",
        Family::V6 => "::/0",
    };
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut words: Vec<&str> = line.split_whitespace().collect();
        // routes that lead nowhere begin with their type
        let refusal = words.first().copied();
        let refusal =
            refusal.filter(|w| ["blackhole", "prohibit", "throw", "unreachable"].contains(w));
        if refusal.is_some() {
            words.remove(0);
        }
        let Some(target) = words.first() else {
            continue;
        };
        let after = |key: &str| {
            let at = words.iter().position(|w| *w == key)?;
            words.get(at + 1).copied()
        };
        let next_hop = after("via").or(refusal).unwrap_or("connected");
        rows.push(
            [
                if *target == "default" {
                    default
                } else {
                    target
                },
                next_hop,
                after("dev").unwrap_or("-"),
                after("metric").unwrap_or("0"),
            ]
            .map(String::from)
            .to_vec(),
        );
    }
    if rows.is_empty() {
        return "No routes\n".into();
    }
    table(&["Destination", "Next hop", "Interface", "Metric"], &rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_table() {
        let text = "default via 10.0.2.2 dev eth1  src 10.0.2.15  metric 210 \n\
                    blackhole 10.0.0.0/8  metric 254 \n\
                    192.168.1.0/24 dev eth0 scope link  src 192.168.1.1 \n";
        assert_eq!(
            routes(text, Family::V4),
            "Destination     Next hop   Interface  Metric\n\
             --------------  ---------  ---------  ------\n\
             0.0.0.0/0       10.0.2.2   eth1       210\n\
             10.0.0.0/8      blackhole  -          254\n\
             192.168.1.0/24  connected  eth0       0\n"
        );
    }

    #[test]
    fn neighbors_of_one_interface() {
        let text = "192.0.2.9 dev eth0 lladdr 52:54:00:00:00:09 REACHABLE\n\
                    fe80::2 dev eth1 lladdr 52:54:00:00:00:02 router STALE\n\
                    192.0.2.8 dev eth0  FAILED\n";
        let out = neighbors(text, Some("eth0"));
        let rows: Vec<Vec<&str>> = out
            .lines()
            .skip(2)
            .map(|l| l.split_whitespace().collect())
            .collect();
        assert_eq!(
            rows[0],
            ["192.0.2.9", "eth0", "52:54:00:00:00:09", "REACHABLE"]
        );
        assert_eq!(rows[1], ["192.0.2.8", "eth0", "-", "FAILED"]);
        assert_eq!(rows.len(), 2);
        assert_eq!(neighbors(text, Some("eth9")), "No neighbors\n");
    }
}
