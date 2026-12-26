//! When odhcpd has to be restarted.
use crate::apply::Change;
use std::collections::BTreeMap;

/// If an interface went to another device, odhcpd keeps sending through the old
/// one until it is restarted (OpenWrt 25.12, `config_parse_interface`).
pub fn is_needed(change: &Change) -> bool {
    change.name == "network" && moved(&change.old, &change.new)
}

/// The device of every interface in `/etc/config/network`.
fn devices(network: &[u8]) -> BTreeMap<String, String> {
    let text = String::from_utf8_lossy(network);
    let mut interface = None;
    let mut found = BTreeMap::new();
    for line in text.lines() {
        if let Some(section) = line.strip_prefix("config ") {
            interface = section.strip_prefix("interface ");
        } else if let Some(device) = line.trim_start().strip_prefix("option device ") {
            if let Some(name) = interface {
                found.insert(name.to_string(), device.to_string());
            }
        }
    }
    found
}

/// Whether an interface uses another device than before.
fn moved(old: &[u8], new: &[u8]) -> bool {
    let new = devices(new);
    let differs = |(name, device): (&String, &String)| new.get(name).is_some_and(|d| d != device);
    devices(old).iter().any(differs)
}
