//! Ports, VLANs and what they are called in the tree.
use super::bridges::Bridge;
use super::*;
use crate::config::interfaces::is_port;
use crate::features::interfaces::uci::addresses::addresses;

/// Where the devices of OpenWrt are in the tree.
pub(super) struct Place<'a> {
    pub network: &'a [Section],
    pub bridges: Vec<Bridge<'a>>,
    /// Networks that only have WiFi, and what that is called in the tree.
    pub wireless: Vec<(&'a str, String)>,
}

impl Place<'_> {
    /// Name and path of a device, and the settings that it needs to exist.
    pub fn of(&self, device: &str) -> Result<Found, String> {
        if let Some(b) = self.bridges.iter().find(|b| b.old == device) {
            let path = format!("interfaces bridge {}", b.new);
            return Ok(Found {
                name: b.new.clone(),
                path,
                settings: b.settings.clone(),
            });
        }
        let path = port_path(self.network, device)?;
        let mut settings = Settings::default();
        settings.flag(&path);
        Ok(Found {
            name: device.into(),
            path,
            settings,
        })
    }

    /// MTUs of the ports that `used` selects.
    pub fn devices(&self, used: impl Fn(&str) -> bool) -> Vec<Settings> {
        let network = self.network;
        let own = |s: &&Section| s.kind == "device" && !s.is("type", "bridge");
        let mut found = Vec::new();
        for s in network.iter().filter(own) {
            let o = Options::of(s);
            let (Some(name), Some(mtu)) = (o.one("name"), o.one("mtu")) else {
                continue;
            };
            if let (true, Ok(path)) = (used(name), port_path(network, name)) {
                let mut settings = Settings::default();
                settings.add(&format!("{path} mtu"), mtu);
                found.push(settings);
            }
        }
        found
    }
}

/// `interfaces ethernet eth0 vif 2` for `eth0.2`.
pub(super) fn port_path(network: &[Section], device: &str) -> Result<String, String> {
    let unknown = || Err(format!("device '{device}'"));
    let mut own = network.iter().filter(|s| s.kind == "device");
    let own = own.find(|s| s.is("name", device));
    let is = |option: &str, value: &str| own.is_some_and(|s| s.is(option, value));
    let has_type = own.is_some_and(|s| !s.values("type").is_empty());
    match device.split_once('.') {
        None if is_port(device) && !has_type => Ok(format!("interfaces ethernet {device}")),
        Some((parent, vid)) if is_port(parent) => {
            let is_vlan = is("type", "8021q") && is("ifname", parent) && is("vid", vid);
            match has_type && !is_vlan {
                true => unknown(),
                false => Ok(format!("interfaces ethernet {parent} vif {vid}")),
            }
        }
        _ => unknown(),
    }
}

fn wlan(name: &str) -> Found {
    let path = format!("interfaces wireless {name}");
    let mut settings = Settings::default();
    settings.flag(&path);
    Found {
        name: name.into(),
        path,
        settings,
    }
}

/// A port, a VLAN, a WiFi network or a bridge with its IPv4 addresses.
pub(super) fn port(o: &Options, place: &Place, taken: &[Taken]) -> Result<Found, String> {
    let proto = o.one("proto").ok_or("it has no 'proto'")?;
    if !["static", "dhcp", "none"].contains(&proto) {
        return Err(format!("protocol '{proto}'"));
    }
    if !o.all("type").is_empty() || !o.all("ifname").is_empty() {
        return Err("the form of old versions of OpenWrt".into());
    }
    let wireless = place.wireless.iter().find(|(id, _)| *id == o.section.id);
    let found = match (o.one("device"), wireless) {
        (Some(device), _) => place.of(device)?,
        (None, Some((_, name))) => wlan(name),
        _ => return Err("it has no 'device'".into()),
    };
    let Found {
        name,
        path,
        mut settings,
    } = found;
    if let Some(other) = taken.iter().find(|t| t.name == name) {
        return Err(format!("'{}' uses {name}, too", other.section.id));
    }
    if proto == "none" {
        // without effect there
        o.skip(&["ipaddr", "netmask"]);
    }
    if proto == "dhcp" {
        settings.add(&format!("{path} address"), "dhcp");
    }
    if proto == "static" {
        for address in addresses(o)? {
            settings.add(&format!("{path} address"), &address);
        }
    }
    if o.is_on("disabled", false) {
        settings.flag(&format!("{path} disable"));
    }
    Ok(Found {
        name,
        path,
        settings,
    })
}
