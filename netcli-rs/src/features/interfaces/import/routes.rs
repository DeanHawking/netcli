//! `route` sections as `protocols static`.
use super::super::uci::{destination, gateway};
use super::*;

/// The distance of a route without a metric.
const FIRST: &str = "1";

/// OpenWrt's metric as a distance.
fn distance<'a>(o: &Options<'a>) -> &'a str {
    o.one("metric").filter(|m| *m != "0").unwrap_or(FIRST)
}

/// The routes so far. A second one to the same network needs a distance of its
/// own.
#[derive(Clone, Default)]
pub(super) struct Routes(Vec<Route>);

#[derive(Clone, PartialEq)]
struct Route {
    target: String,
    distance: String,
    /// The router or the interface.
    via: String,
}

impl Routes {
    /// Whether the route is a new one.
    fn add(&mut self, target: &str, distance: &str, via: &str) -> Result<bool, String> {
        let route = Route {
            target: target.into(),
            distance: distance.into(),
            via: via.into(),
        };
        if self.0.contains(&route) {
            return Ok(false);
        }
        let same = |r: &Route| r.target == target && r.distance == distance;
        if self.0.iter().any(same) {
            return Err(format!("another route to {target} has the same metric"));
        }
        self.0.push(route);
        Ok(true)
    }

    /// The default route of an interface.
    pub(super) fn via(&mut self, to: &str, port: &Taken, v6: bool) -> Result<Settings, String> {
        let (kind, target) = match v6 {
            true => ("route6", "::/0"),
            false => ("route", "0.0.0.0/0"),
        };
        let mut settings = Settings::default();
        let distance = distance(&port.options);
        if self.add(target, distance, to)? {
            let path = format!("protocols static {kind} {target} next-hop {to}");
            settings.add(&format!("{path} interface"), &port.name);
            if distance != FIRST {
                settings.add(&format!("{path} distance"), distance);
            }
        }
        Ok(settings)
    }

    /// A route to what is behind an interface.
    pub(super) fn behind(&mut self, target: &str, port: &str) -> Result<Settings, String> {
        self.add(target, FIRST, port)?;
        let kind = if target.contains(':') {
            "route6"
        } else {
            "route"
        };
        let mut settings = Settings::default();
        settings.add(&format!("protocols static {kind} {target} interface"), port);
        Ok(settings)
    }

    pub(super) fn import(&mut self, network: &[Section], taken: &[Taken], into: &mut Import) {
        for t in taken {
            let Some(to) = gateway(t.section, true) else {
                continue;
            };
            let route = self.via(to, t, true);
            if let Err(why) = route.and_then(|r| into.set(&r)) {
                into.notes
                    .keep(PACKAGE, t.section, &format!("ip6gw: {why}"));
            }
        }
        let is_route = |s: &&Section| ["route", "route6"].contains(&s.kind.as_str());
        for s in network.iter().filter(is_route) {
            let o = Options::of(s);
            if o.is_on("disabled", false) {
                continue;
            }
            let route = self.route(&o, taken);
            if let Err(why) = route.and_then(|r| into.set(&r)) {
                into.notes.keep(PACKAGE, s, &why);
            }
        }
    }

    fn route(&mut self, o: &Options, taken: &[Taken]) -> Result<Settings, String> {
        let target = destination(o.section).ok_or("it has no valid 'target'")?;
        let mut path = format!("protocols static {} {target}", o.section.kind);
        let distance = distance(o);
        let mut settings = Settings::default();
        o.skip(&["target", "netmask"]);
        if let Some(kind) = o.one("type").filter(|k| *k != "unicast") {
            if kind != "blackhole" {
                return Err(format!("a route of type '{kind}'"));
            }
            o.skip(&["interface"]);
            o.all_read()?;
            self.add(&target, "254", kind)?;
            settings.flag(&format!("{path} blackhole"));
            return Ok(settings);
        }
        let id = o.one("interface").unwrap_or_default();
        let port = taken.iter().find(|t| t.section.id == id);
        let port = port.ok_or_else(|| format!("network '{id}' is not imported"))?;
        match o.one("gateway") {
            Some(gateway) => {
                path.push_str(&format!(" next-hop {gateway}"));
                settings.add(&format!("{path} interface"), &port.name);
            }
            None => {
                path.push_str(&format!(" interface {}", port.name));
                settings.flag(&path);
            }
        }
        if distance != FIRST {
            settings.add(&format!("{path} distance"), distance);
        }
        o.all_read()?;
        match self.add(&target, distance, o.one("gateway").unwrap_or(&port.name))? {
            true => Ok(settings),
            // a commit removes the second of two equal ones
            false => Ok(Settings::default()),
        }
    }
}
