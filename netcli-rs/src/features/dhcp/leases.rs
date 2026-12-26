//! Tables of the addresses given out. `None` if the text is not as expected: it
//! is then shown as it is.
use crate::show::columns::{table, uptime};
use crate::system::json::{parse, Value};

/// dnsmasq's lease file: expiry, MAC, address, name, client id.
pub fn leases(text: &str) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    leases_at(text, now.map_or(0, |d| d.as_secs()))
}

/// `ubus call dhcp ipv6leases`
pub fn leases6(json: &str) -> Option<String> {
    let root = parse(json)?;
    let mut rows = Vec::new();
    // older versions of odhcpd list devices
    let interfaces = root.get("interface").or_else(|| root.get("device"))?;
    for (name, content) in interfaces.as_obj()? {
        let device = content.get("device").and_then(Value::as_str);
        for lease in content.get("leases").and_then(Value::as_arr).unwrap_or(&[]) {
            let text = |key| {
                let value = lease.get(key).and_then(Value::as_str);
                value.filter(|v| !v.is_empty()).unwrap_or("-").to_string()
            };
            let remaining = match lease.get("valid").and_then(Value::as_u64) {
                Some(s) => uptime(s),
                None => "infinite".into(),
            };
            let given = lease.get("ipv6-addr").and_then(Value::as_arr);
            for address in given.unwrap_or(&[]) {
                let address = address.get("address").and_then(Value::as_str)?;
                rows.push(vec![
                    address.to_string(),
                    text("duid"),
                    remaining.clone(),
                    text("hostname"),
                    device.unwrap_or(name).to_string(),
                ]);
            }
        }
    }
    if rows.is_empty() {
        return Some("No leases\n".into());
    }
    Some(table(
        &["IPv6 address", "DUID", "Remaining", "Hostname", "Interface"],
        &rows,
    ))
}

/// `leases` at a given time.
fn leases_at(text: &str, now: u64) -> String {
    let mut rows = Vec::new();
    for line in text.lines() {
        // DHCPv6 leases follow a `duid` line and have another form
        let words: Vec<&str> = line.split_whitespace().collect();
        let [expiry, mac, ip, name, ..] = words[..] else {
            continue;
        };
        if ip.parse::<std::net::Ipv4Addr>().is_err() {
            continue;
        }
        let remaining = match expiry.parse::<u64>() {
            Ok(0) => "infinite".to_string(),
            Ok(t) if t > now => uptime(t - now),
            _ => "expired".to_string(),
        };
        let name = if name == "*" { "-" } else { name };
        rows.push([ip, mac, &remaining, name].map(String::from).to_vec());
    }
    if rows.is_empty() {
        return "No leases\n".into();
    }
    table(
        &["IP address", "MAC address", "Remaining", "Hostname"],
        &rows,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leases_table() {
        let text = "1000 52:54:00:00:02:02 192.168.1.184 pc ff:6f\n\
                    0 52:54:00:00:02:03 192.168.1.10 * *\n\
                    duid 00:01\n1000 1 host fd00::5 00:01\n";
        assert_eq!(
            leases_at(text, 940),
            "IP address     MAC address        Remaining  Hostname\n\
             -------------  -----------------  ---------  --------\n\
             192.168.1.184  52:54:00:00:02:02  00:01:00   pc\n\
             192.168.1.10   52:54:00:00:02:03  infinite   -\n"
        );
        assert_eq!(leases_at("", 0), "No leases\n");
    }

    #[test]
    fn dhcpv6_leases() {
        let json = r#"{"device":{"eth0":{"leases":[{"duid":"0003","hostname":"","valid":60,
            "ipv6-addr":[{"address":"2001:db8::5"}]}]},"":{}}}"#;
        let out = leases6(json).unwrap();
        let line = out.lines().last().unwrap();
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(words, ["2001:db8::5", "0003", "00:01:00", "-", "eth0"]);
        assert_eq!(leases6(r#"{"device":{}}"#).unwrap(), "No leases\n");
    }
}
