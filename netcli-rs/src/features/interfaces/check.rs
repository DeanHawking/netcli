//! What no interface or port can do. The kernel refuses it, and netifd does not
//! tell.
use super::model::interfaces;
use crate::config::address::Cidr;
use crate::config::tree::{instances, value, values, Node};
use crate::system::runner::Env;

pub fn check(env: &Env, old: &Node, new: &Node) -> Result<(), String> {
    check_addresses(new)?;
    check_mtus(env, old, new)
}

/// Refuses addresses that no interface can have.
fn check_addresses(tree: &Node) -> Result<(), String> {
    for interface in interfaces(tree) {
        for address in values(interface.config, "address") {
            if Cidr::parse(address).is_some_and(|a| !a.is_host()) {
                return Err(format!(
                    "[{}] {address} is not the address of a host but of a whole network",
                    interface.path
                ));
            }
        }
    }
    Ok(())
}

/// Physical ports with an MTU of their own.
fn mtus(tree: &Node) -> impl Iterator<Item = (&str, &str)> {
    let ports = instances(tree, "interfaces ethernet").into_iter();
    ports.filter_map(|(name, config)| Some((name, value(config, "mtu")?)))
}

/// Refuses a new MTU that a port does not support.
fn check_mtus(env: &Env, old: &Node, new: &Node) -> Result<(), String> {
    for (port, mtu) in mtus(new).filter(|new| !mtus(old).any(|old| old == *new)) {
        let link = ["ip", "-d", "link", "show", "dev", port];
        let link = env.runner.run_shielded(&link, "").stdout;
        let mut words = link.split_whitespace().skip_while(|w| *w != "maxmtu");
        let max = words.nth(1).and_then(|n| n.parse::<u32>().ok());
        // the kernel says 0 where there is no limit
        let max = max.filter(|n| *n > 0);
        if max.is_some_and(|max| mtu.parse::<u32>().is_ok_and(|mtu| mtu > max)) {
            let max = max.unwrap_or_default();
            return Err(format!(
                "[interfaces ethernet {port}] the port supports an MTU of {max} at most"
            ));
        }
    }
    Ok(())
}
