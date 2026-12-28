//! The rule sets between the zones.
use super::rules::Rule;
use super::*;

/// Accepts everything.
const ACCEPT_ALL: &str = "ACCEPT";

pub(super) fn write(
    zones: &[Zone],
    local: &str,
    forward: Policy,
    rules: &[Rule],
    trial: &mut Trial,
) {
    let ends: Vec<End> = [None].into_iter().chain(zones.iter().map(Some)).collect();
    let mut accepts_all = [false; 2];
    let refused = zones.iter().map(|z| z.input).find(|p| *p != Policy::Accept);
    let to_router = refused.unwrap_or(Policy::Drop);
    let name = |end: End| end.map_or(local.to_string(), |z| z.name.to_string());

    trial
        .settings
        .flag(&format!("firewall zone {local} local-zone"));
    for to in &ends {
        // for traffic without a rule set
        let default = match (to, forward) {
            (None, _) => to_router,
            (_, Policy::Accept) => Policy::Drop,
            _ => forward,
        };
        let path = format!("firewall zone {}", name(*to));
        trial
            .settings
            .add(&format!("{path} default-action"), default.word());
        for from in ends.iter().filter(|f| name(**f) != name(*to)) {
            let policy = match (from, to) {
                (Some(zone), None) => zone.input,
                (None, Some(zone)) => zone.output,
                _ => forward,
            };
            for (family, leaf) in [("ipv4", "name"), ("ipv6", "ipv6-name")] {
                let (first, own): (Vec<_>, Vec<_>) = rules
                    .iter()
                    .filter(|r| r.is_between(*from, *to) && r.settings(family).next().is_some())
                    // fw4 asks the rules for all zones first
                    .partition(|r| r.is_for_all());
                let mut policy = policy;
                let mut wanted = Vec::new();
                for rule in first.into_iter().chain(own) {
                    if rule.is_everything {
                        policy = Policy::Accept;
                        break;
                    }
                    wanted.push(rule);
                }
                let set = match wanted.is_empty() {
                    true if policy == default => continue,
                    true if policy == Policy::Accept => {
                        accepts_all[usize::from(family == "ipv6")] = true;
                        ACCEPT_ALL.to_string()
                    }
                    _ => format!("{}-{}", name(*from), name(*to)),
                };
                let from = name(*from);
                let link = format!("{path} from {from} firewall {leaf}");
                trial.settings.add(&link, &set);
                if set == ACCEPT_ALL {
                    continue;
                }
                let set = format!("firewall {family} name {set}");
                let action = format!("{set} default-action");
                trial.settings.add(&action, policy.word());
                let all = wanted.iter().flat_map(|r| r.settings(family));
                for (i, settings) in all.enumerate() {
                    let rule = format!("{set} rule {}", (i + 1) * 10);
                    settings.write(&rule, &mut trial.settings);
                }
            }
        }
    }
    for (is_used, family) in accepts_all.into_iter().zip(["ipv4", "ipv6"]) {
        if is_used {
            let path = format!("firewall {family} name {ACCEPT_ALL} default-action");
            trial.settings.add(&path, "accept");
        }
    }
}
