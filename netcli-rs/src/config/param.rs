//! Types of the values that commands and settings take: what is valid, and
//! what `?` says about it.
use super::interfaces::is_port;
use super::tree::Node;
use crate::system::runner::Env;
use std::net::IpAddr;

/// Values or placeholders, each with its meaning.
pub type Choices = &'static [(&'static str, &'static str)];

/// Finds the names of things that exist, on the system or in a configuration.
pub type Names = fn(&Env, &Node) -> Vec<String>;

/// A type of value that only one feature has.
#[derive(Debug)]
pub struct CustomType {
    pub is_valid: fn(&str) -> bool,
    pub help: Choices,
    /// What Tab offers besides.
    pub names: Option<Names>,
}

/// What a value must look like.
#[derive(Clone, Copy, Debug)]
pub enum ParamType {
    /// `[A-Za-z0-9_.-]+`, never starting with `-` (it must not be mistaken
    /// for an option by the program it is passed to).
    Word,
    /// A file name, never starting with `-`.
    Path,
    /// Which packets `tcpdump` shows.
    Filter,
    /// A single-label router hostname (letters, digits, hyphens; no leading/trailing hyphen).
    Hostname,
    /// A syntactically valid IPv4 address.
    Ipv4,
    Ipv6,
    /// IPv4 or IPv6 address.
    Ip,
    /// Address with an explicit CIDR prefix, or `dhcp`, or `dhcpv6`.
    InterfaceAddress,
    /// `eth0`, `eth1`, ...
    EthernetName,
    /// `br0`, `br1`, ...
    BridgeName,
    /// `pppoe0`, `pppoe1`, ...
    PppoeName,
    /// `wg0`, `wg1`, ...
    WireguardName,
    /// `wlan0`, `wlan1`, ...
    WirelessName,
    /// 32 bytes in base64.
    WireguardKey,
    /// IPv4 or IPv6 network, without host bits.
    AnySubnet,
    /// Name of a group, `!` in front negates.
    GroupMatch,
    /// `10/minute`
    Rate,
    /// `2026-01-31`
    Date,
    /// `08:00`, `08:00:00`
    Time,
    /// Days separated by commas, `!` in front negates.
    Weekdays,
    /// MAC address, `!` in front negates.
    MacMatch,
    /// Belongs to a feature.
    Custom(&'static CustomType),
    /// IP address or DNS name.
    Host,
    /// Whatever `ping` may resolve: an IP address or a `Word`.
    Destination,
    /// Hash of a password as in `/etc/shadow`; `!` or `*` for none.
    PasswordHash,
    /// `user@host`
    KeyName,
    /// Bytes in base64.
    Base64,
    /// 1..=18 bytes in hexadecimal.
    HostUniq,
    /// Ethernet port or a VLAN on it, `eth0.10`.
    BridgeMember,
    /// Any interface, with or without a VLAN.
    InterfaceName,
    /// VLAN number, or a range of them.
    VlanRange,
    /// `x.x.x.x/x` without host bits.
    Subnet,
    /// The same for IPv6.
    Subnet6,
    /// Address or subnet to match, `!` in front negates.
    AddressMatch,
    /// The same for IPv6.
    AddressMatch6,
    /// DHCPv6 identifier: bytes in hexadecimal, separated by colons.
    Duid,
    /// 1..=65535, or a range of them: `8000-8010`.
    Port,
    /// Ports and port ranges, separated by commas.
    PortList,
    /// Address, or `masquerade`.
    Translation,
    Mac,
    /// Labels separated by dots.
    DomainName,
    /// Name of a zone, rule set, pool, ...
    Label,
    /// A number from..=to, and its placeholder and meaning.
    Number(u32, u32, Choices),
    /// One of these words.
    OneOf(Choices),
    /// Any printable text up to 255 characters.
    Text,
}

impl ParamType {
    /// Whether `s` is a value of this type.
    pub(crate) fn matches(&self, s: &str) -> bool {
        match self {
            ParamType::Word => {
                !s.is_empty()
                    && !s.starts_with('-')
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
            }
            ParamType::Custom(custom) => (custom.is_valid)(s),
            ParamType::Path => {
                !s.is_empty() && !s.starts_with('-') && !s.chars().any(char::is_control)
            }
            ParamType::Filter => !s.is_empty(),
            ParamType::Hostname => {
                !s.is_empty()
                    && s.len() <= 63
                    && s.as_bytes()[0].is_ascii_alphanumeric()
                    && s.as_bytes()[s.len() - 1].is_ascii_alphanumeric()
                    && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            }
            ParamType::Ipv4 => s.parse::<std::net::Ipv4Addr>().is_ok(),
            ParamType::Ipv6 => s.parse::<std::net::Ipv6Addr>().is_ok(),
            ParamType::Ip => s.parse::<std::net::IpAddr>().is_ok(),
            ParamType::InterfaceAddress => ["dhcp", "dhcpv6"].contains(&s) || network(s).is_some(),
            ParamType::EthernetName => is_port(s),
            ParamType::BridgeName => s.strip_prefix("br").and_then(number).is_some(),
            ParamType::PppoeName => s.strip_prefix("pppoe").and_then(number).is_some(),
            ParamType::WireguardName => s.strip_prefix("wg").and_then(number).is_some(),
            ParamType::WirelessName => s.strip_prefix("wlan").and_then(number).is_some(),
            ParamType::WireguardKey => s.len() == 44 && base64_digits(s) == Some(43),
            ParamType::Destination => ParamType::Ip.matches(s) || ParamType::Word.matches(s),
            ParamType::Host => ParamType::Ip.matches(s) || ParamType::DomainName.matches(s),
            ParamType::PasswordHash => {
                let hash = |len: usize, fields: &[&str]| {
                    let is_field = |f: &&str| {
                        f.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"./=".contains(&b))
                    };
                    fields.iter().all(is_field) && fields.last().is_some_and(|h| h.len() == len)
                };
                match s.split('$').collect::<Vec<_>>()[..] {
                    ["!" | "*"] => true,
                    ["", "1", salt, h] => hash(22, &[salt, h]),
                    ["", "5", salt, h] => hash(43, &[salt, h]),
                    ["", "6", salt, h] => hash(86, &[salt, h]),
                    ["", "5", rounds, salt, h] => hash(43, &[rounds, salt, h]),
                    ["", "6", rounds, salt, h] => hash(86, &[rounds, salt, h]),
                    _ => false,
                }
            }
            ParamType::KeyName => ParamType::Word.matches(&s.replace('@', "")),
            ParamType::Base64 => base64_digits(s).is_some(),
            ParamType::AnySubnet => matches!(network(s), Some((_, true))),
            ParamType::GroupMatch => ParamType::Label.matches(plain(s)),
            ParamType::Rate => s.split_once('/').is_some_and(|(n, unit)| {
                number(n).is_some_and(|n| n > 0)
                    && ["second", "minute", "hour", "day"].contains(&unit)
            }),
            ParamType::Date => {
                let parts: Vec<_> = s.split('-').map(digits).collect();
                matches!(
                    parts[..],
                    [Some((4, year @ 1970..)), Some((2, month)), Some((2, day))]
                        if (1..=days_in(year, month)).contains(&day)
                )
            }
            ParamType::Time => {
                let parts: Vec<_> = s.split(':').map(digits).collect();
                matches!(
                    parts[..],
                    [Some((2, 0..=23)), Some((2, 0..=59))]
                        | [Some((2, 0..=23)), Some((2, 0..=59)), Some((2, 0..=59))]
                )
            }
            ParamType::Weekdays => plain(s).split(',').all(|d| WEEKDAYS.contains(&d)),
            ParamType::MacMatch => ParamType::Mac.matches(plain(s)),
            ParamType::HostUniq => {
                (2..=36).contains(&s.len())
                    && s.len().is_multiple_of(2)
                    && s.bytes().all(|b| b.is_ascii_hexdigit())
            }
            ParamType::BridgeMember => {
                ParamType::EthernetName.matches(without_vlan(s).unwrap_or_default())
                    || ParamType::WirelessName.matches(s)
            }
            ParamType::InterfaceName => {
                let parent = without_vlan(s).unwrap_or_default();
                ParamType::EthernetName.matches(parent)
                    || ParamType::BridgeName.matches(parent)
                    || ParamType::PppoeName.matches(s)
                    || ParamType::WireguardName.matches(s)
                    || ParamType::WirelessName.matches(s)
            }
            ParamType::VlanRange => match s.split_once('-') {
                None => vlan(s).is_some(),
                Some((a, b)) => matches!((vlan(a), vlan(b)), (Some(a), Some(b)) if a < b),
            },
            ParamType::Subnet => matches!(network(s), Some((IpAddr::V4(_), true))),
            ParamType::Subnet6 => matches!(network(s), Some((IpAddr::V6(_), true))),
            ParamType::AddressMatch => {
                let s = plain(s);
                ParamType::Ipv4.matches(s) || ParamType::Subnet.matches(s)
            }
            ParamType::AddressMatch6 => {
                let s = plain(s);
                ParamType::Ipv6.matches(s) || ParamType::Subnet6.matches(s)
            }
            ParamType::Duid => hex_pairs(s).is_some_and(|n| (3..=130).contains(&n)),
            ParamType::Port => {
                let port = |s| number(s).filter(|n| (1..=65535).contains(n));
                match s.split_once('-') {
                    None => port(s).is_some(),
                    Some((a, b)) => matches!((port(a), port(b)), (Some(a), Some(b)) if a < b),
                }
            }
            ParamType::PortList => s.split(',').all(|p| ParamType::Port.matches(p)),
            ParamType::Translation => s == "masquerade" || ParamType::Ipv4.matches(s),
            ParamType::Mac => hex_pairs(s) == Some(6),
            ParamType::DomainName => {
                s.len() <= 253 && s.split('.').all(|l| ParamType::Hostname.matches(l))
            }
            ParamType::Label => {
                s.len() <= 32
                    && s.starts_with(|c: char| c.is_ascii_alphabetic())
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            }
            ParamType::Number(from, to, _) => number(s).is_some_and(|n| (*from..=*to).contains(&n)),
            ParamType::OneOf(words) => words.iter().any(|(w, _)| *w == s),
            ParamType::Text => {
                !s.is_empty() && s.chars().count() <= 255 && !s.chars().any(char::is_control)
            }
        }
    }

    /// What `?` shows for a value: placeholder or literal, and its meaning.
    /// Entries without `<` can be completed.
    pub fn help(&self) -> &'static [(&'static str, &'static str)] {
        match self {
            ParamType::Word => &[("<name>", "Host name or address")],
            ParamType::Path => &[("<file>", "File name")],
            ParamType::Filter => &[("<filter>", "For example: 'tcp port 443', in quotes")],
            ParamType::Custom(custom) => custom.help,
            ParamType::Hostname => &[("<name>", "Letters, digits and hyphens")],
            ParamType::Ipv4 => &[("<x.x.x.x>", "IPv4 address")],
            ParamType::InterfaceAddress => &[
                ("<x.x.x.x/x>", "IPv4 address with the size of its network"),
                (
                    "<h:h:h:h:h:h:h:h/h>",
                    "IPv6 address with the size of its network",
                ),
                ("dhcp", "Address from a DHCP server"),
                ("dhcpv6", "Address from a DHCPv6 server"),
            ],
            ParamType::Ipv6 => &[("<h:h:h:h:h:h:h:h>", "IPv6 address")],
            ParamType::Ip => &[
                ("<x.x.x.x>", "IPv4 address"),
                ("<h:h:h:h:h:h:h:h>", "IPv6 address"),
            ],
            ParamType::Subnet6 => &[("<h:h:h:h:h:h:h:h/h>", "IPv6 network")],
            ParamType::AddressMatch6 => &[
                ("<h:h:h:h:h:h:h:h>", "IPv6 address"),
                ("<h:h:h:h:h:h:h:h/h>", "IPv6 network"),
                (
                    "<!h:h:h:h:h:h:h:h[/h]>",
                    "Everything except this address or network",
                ),
            ],
            ParamType::Duid => &[("<hh:hh:...>", "DHCP unique identifier of the host")],
            ParamType::BridgeName => &[("<brN>", "Name of a bridge")],
            ParamType::PppoeName => &[("<pppoeN>", "Name of a PPPoE connection")],
            ParamType::WireguardName => &[("<wgN>", "Name of a WireGuard tunnel")],
            ParamType::WirelessName => &[("<wlanN>", "Name of a WiFi network")],
            ParamType::WireguardKey => &[("<base64>", "Key, see 'generate pki wireguard'")],
            ParamType::Host | ParamType::Destination => &[
                ("<x.x.x.x>", "IPv4 address"),
                ("<h:h:h:h:h:h:h:h>", "IPv6 address"),
                ("<name>", "Host name"),
            ],
            ParamType::PasswordHash => &[
                ("<$6$...>", "Hash as in /etc/shadow"),
                ("!", "No password, only public keys"),
            ],
            ParamType::KeyName => &[("<user@host>", "Name of the key")],
            ParamType::Base64 => &[("<base64>", "Public key without type and name")],
            ParamType::AnySubnet => &[
                ("<x.x.x.x/x>", "IPv4 network"),
                ("<h:h:h:h:h:h:h:h/h>", "IPv6 network"),
            ],
            ParamType::GroupMatch => &[
                ("<name>", "Name of a group"),
                ("<!name>", "Everything that is not in this group"),
            ],
            ParamType::Rate => &[("<n/unit>", "Per second, minute, hour or day: 10/minute")],
            ParamType::Date => &[("<yyyy-mm-dd>", "Date")],
            ParamType::Time => &[("<hh:mm[:ss]>", "Time of the day")],
            ParamType::Weekdays => &[
                ("<Monday,Friday>", "Days, separated by commas"),
                ("<!Sunday>", "All days except these"),
            ],
            ParamType::MacMatch => &[
                ("<xx:xx:xx:xx:xx:xx>", "MAC address"),
                ("<!xx:xx:xx:xx:xx:xx>", "Everything except this address"),
            ],
            ParamType::HostUniq => &[("<hex>", "Up to 18 bytes in hexadecimal")],
            ParamType::BridgeMember => &[
                ("<ethN>", "Ethernet interface"),
                ("<ethN.V>", "VLAN on an Ethernet interface"),
                ("<wlanN>", "WiFi network"),
            ],
            ParamType::InterfaceName => &[
                ("<ethN>", "Ethernet interface"),
                ("<brN>", "Bridge"),
                ("<pppoeN>", "PPPoE interface"),
                ("<wgN>", "WireGuard interface"),
                ("<wlanN>", "WiFi network"),
                ("<ethN.V>, <brN.V>", "VLAN on an interface"),
            ],
            ParamType::VlanRange => &[
                ("<1-4094>", "VLAN number"),
                ("<start-end>", "Range of VLANs, e.g. 10-19"),
            ],
            ParamType::EthernetName => &[(
                "<ethN>",
                "Ethernet interface name, on home routers also lan1 or wan",
            )],
            ParamType::Subnet => &[("<x.x.x.x/x>", "IPv4 network")],
            ParamType::AddressMatch => &[
                ("<x.x.x.x>", "IPv4 address"),
                ("<x.x.x.x/x>", "IPv4 network"),
                (
                    "<!x.x.x.x[/x]>",
                    "Everything except this address or network",
                ),
            ],
            ParamType::Port => &[
                ("<1-65535>", "Port number"),
                ("<start-end>", "Port range, e.g. 8000-8010"),
            ],
            ParamType::PortList => &[
                ("<1-65535>", "Port number"),
                ("<start-end>", "Port range, e.g. 8000-8010"),
                ("<port,port>", "Several ports or ranges"),
            ],
            ParamType::Translation => &[
                ("<x.x.x.x>", "IPv4 address"),
                ("masquerade", "Address of the outbound interface"),
            ],
            ParamType::Mac => &[("<xx:xx:xx:xx:xx:xx>", "MAC address")],
            ParamType::DomainName => &[("<name>", "Host or domain name")],
            ParamType::Label => &[("<name>", "Letters, digits, '-' and '_'")],
            ParamType::Number(_, _, help) | ParamType::OneOf(help) => help,
            ParamType::Text => &[("<text>", "Text, quoted if it contains spaces")],
        }
    }
}

const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// `address/prefix`, and whether it is a network, without host bits.
fn network(s: &str) -> Option<(IpAddr, bool)> {
    let (ip, prefix) = s.split_once('/')?;
    let ip = ip.parse::<IpAddr>().ok()?;
    let (bits, host_bits) = match ip {
        IpAddr::V4(ip) => (32, (u128::from(u32::from(ip)) << 96)),
        IpAddr::V6(ip) => (128, u128::from(ip)),
    };
    let prefix = number(prefix).filter(|n| *n <= bits)?;
    Some((ip, host_bits.checked_shl(prefix).unwrap_or(0) == 0))
}

/// A VLAN number.
fn vlan(s: &str) -> Option<u32> {
    number(s).filter(|n| (1..=4094).contains(n))
}

/// The interface below `eth0.10`, or `eth0` itself; `None` if the VLAN is invalid.
fn without_vlan(s: &str) -> Option<&str> {
    match s.split_once('.') {
        None => Some(s),
        Some((parent, vid)) => vlan(vid).map(|_| parent),
    }
}

/// A plain decimal number: no sign, no leading zeros, so that each number has
/// exactly one spelling.
fn number(s: &str) -> Option<u32> {
    s.parse::<u32>().ok().filter(|n| n.to_string() == s)
}

/// The length and value of a number that may start with zeros.
fn digits(s: &str) -> Option<(usize, u32)> {
    let plain = s.bytes().all(|b| b.is_ascii_digit());
    Some((s.len(), s.parse().ok().filter(|_| plain)?))
}

/// Number of days in a month; 0 if there is no such month.
fn days_in(year: u32, month: u32) -> u32 {
    let leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    }
}

/// Without the `!` that negates it.
fn plain(s: &str) -> &str {
    s.strip_prefix('!').unwrap_or(s)
}

/// How many bytes `aa:bb:cc` has.
fn hex_pairs(s: &str) -> Option<usize> {
    let is_byte = |b: &str| b.len() == 2 && b.bytes().all(|c| c.is_ascii_hexdigit());
    s.split(':').all(is_byte).then(|| s.split(':').count())
}

/// How many digits come before the padding of base64.
fn base64_digits(s: &str) -> Option<usize> {
    let digits = s.trim_end_matches('=');
    let is_digit = |b: u8| b.is_ascii_alphanumeric() || b == b'+' || b == b'/';
    let padded = s.len().is_multiple_of(4) && s.len() - digits.len() <= 2;
    (padded && !digits.is_empty() && digits.bytes().all(is_digit)).then_some(digits.len())
}

/// Whether `n` is in `range`, a number or two with `-` between them.
pub fn in_range(range: &str, n: &str) -> bool {
    let (first, last) = range.split_once('-').unwrap_or((range, range));
    match (first.parse::<u32>(), last.parse::<u32>(), n.parse::<u32>()) {
        (Ok(first), Ok(last), Ok(n)) => (first..=last).contains(&n),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_checked_strictly() {
        for (ty, good, bad) in [
            (
                ParamType::Date,
                &["2026-01-31", "2028-02-29", "2000-02-29"][..],
                &[
                    "2026-+1-+2",
                    "2026-02-29",
                    "2100-02-29",
                    "2026-13-01",
                    "2026-04-31",
                    "26-01-01",
                ][..],
            ),
            (
                ParamType::Time,
                &["08:00", "23:59:59"],
                &["+8:+5", "24:00", "8:00", "08:00:60", "08"],
            ),
            (
                ParamType::Destination,
                &["::1", "192.0.2.1", "my_host", "example.com"],
                &["-f", "::1::", "a b", ""],
            ),
            (
                ParamType::Port,
                &["22", "8000-8010"],
                &["0", "+22", "022", "10-5"],
            ),
            (ParamType::VlanRange, &["1", "10-19"], &["4095", "10-10"]),
        ] {
            for s in good {
                assert!(ty.matches(s), "{ty:?} {s}");
            }
            for s in bad {
                assert!(!ty.matches(s), "{ty:?} {s}");
            }
        }
    }
}
