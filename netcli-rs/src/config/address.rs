//! IP addresses, with and without a prefix length.
use std::net::IpAddr;

/// IPv4 or IPv6.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    V4,
    V6,
}

/// An address with its prefix length.
#[derive(Clone, Copy, PartialEq)]
pub struct Cidr {
    pub address: u128,
    pub prefix: u32,
    pub v6: bool,
}

impl Cidr {
    pub fn parse(s: &str) -> Option<Cidr> {
        let (address, prefix) = s.split_once('/')?;
        let (address, v6) = address_number(address)?;
        let bits = if v6 { 128 } else { 32 };
        let prefix = prefix.parse().ok().filter(|n| *n <= bits)?;
        Some(Cidr {
            address,
            prefix,
            v6,
        })
    }

    /// The address without its host bits.
    pub fn network(self) -> u128 {
        let bits = if self.v6 { 128 } else { 32 };
        self.address & u128::MAX.checked_shl(bits - self.prefix).unwrap_or(0)
    }

    /// Whether it can be the address of a host, not that of the network itself
    /// or the one for broadcasts.
    pub fn is_host(self) -> bool {
        let bits = if self.v6 { 128 } else { 32 };
        let host_bits = u128::MAX.checked_shr(128 - bits + self.prefix).unwrap_or(0);
        let host = self.address & host_bits;
        host_bits <= 1 || host != 0 && (self.v6 || host != host_bits)
    }

    /// Whether an address is in this network.
    pub fn contains(self, address: &str) -> bool {
        address_number(address).is_some_and(|(address, v6)| {
            let prefix = self.prefix;
            self.has(&Cidr {
                address,
                prefix,
                v6,
            })
        })
    }

    /// The same for an address with a prefix length of its own.
    pub fn has(self, other: &Cidr) -> bool {
        let there = Cidr {
            address: other.address,
            ..self
        };
        other.v6 == self.v6 && there.network() == self.network()
    }
}

/// An address as a number, and whether it is IPv6.
pub fn address_number(s: &str) -> Option<(u128, bool)> {
    Some(match s.parse::<IpAddr>().ok()? {
        IpAddr::V4(ip) => (u32::from(ip).into(), false),
        IpAddr::V6(ip) => (ip.into(), true),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_have_a_limit() {
        for (address, is_valid) in [
            ("10.0.0.0/32", true),
            ("10.0.0.0/33", false),
            ("fd00::/128", true),
            ("fd00::/129", false),
        ] {
            assert_eq!(Cidr::parse(address).is_some(), is_valid, "{address}");
        }
    }

    #[test]
    fn addresses_of_hosts() {
        for (address, is_host) in [
            ("10.0.0.1/24", true),
            ("10.0.0.0/24", false),
            ("10.0.0.255/24", false),
            ("10.0.0.0/8", false),
            ("10.0.1.0/8", true),
            ("10.0.0.0/31", true),
            ("10.0.0.1/32", true),
            ("0.0.0.0/0", false),
            ("2001:db8::1/64", true),
            ("2001:db8::/64", false),
            ("2001:db8::ffff:ffff:ffff:ffff/64", true),
            ("2001:db8::/127", true),
            ("2001:db8::/128", true),
        ] {
            assert_eq!(
                Cidr::parse(address).unwrap().is_host(),
                is_host,
                "{address}"
            );
        }
    }

    #[test]
    fn addresses_within_a_network() {
        let net = Cidr::parse("2001:db8:0:1::/64").unwrap();
        for (address, is_within) in [
            ("2001:db8:0:1::1/64", true),
            ("2001:db8:0:1::1/48", true),
            ("2001:db8:0:2::1/48", false),
            ("10.0.0.1/8", false),
        ] {
            assert_eq!(net.has(&Cidr::parse(address).unwrap()), is_within);
        }
    }
}
