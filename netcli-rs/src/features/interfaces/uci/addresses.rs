//! IPv4 addresses the way UCI writes them.
use crate::uci::Options;

/// `192.168.1.1/24`, which older versions wrote as two options.
pub fn addresses(o: &Options) -> Result<Vec<String>, String> {
    let mask = o.one("netmask");
    let addresses = o.all("ipaddr").into_iter();
    let complete = |a: &str| match (a.contains('/'), mask.and_then(prefix)) {
        (true, _) => Ok(a.to_string()),
        (false, Some(prefix)) => Ok(format!("{a}/{prefix}")),
        _ => Err(format!("{a} has no netmask")),
    };
    addresses.map(complete).collect()
}

/// 24 for `255.255.255.0`.
pub fn prefix(mask: &str) -> Option<u32> {
    let mask = u32::from(mask.parse::<std::net::Ipv4Addr>().ok()?);
    (mask.leading_ones() + mask.trailing_zeros() == 32 || mask == u32::MAX)
        .then(|| mask.leading_ones())
}
