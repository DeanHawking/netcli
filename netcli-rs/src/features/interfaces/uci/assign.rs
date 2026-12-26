//! Which section of `/etc/config/network` an interface is configured in.
use super::pppoe::{is_pppoe, PPPOE_NAME};
use super::*;

/// Finds the section of each interface. A new interface takes over that of a
/// port or bridge it replaces: `lan` stays `lan` when `eth0` joins a bridge.
pub(super) fn assign<'a, 'b>(
    sections: &'a [Section],
    tree: &'b Node,
) -> Vec<(Interface<'b>, Option<&'a Section>)> {
    let mut found: Vec<(Interface, Option<&Section>)> = interfaces(tree)
        .into_iter()
        .filter(|i| !i.member)
        .map(|i| (i, None))
        .collect();
    let mut taken = Vec::new();
    // PPPoE shares the port with the section of the port itself. One that
    // OpenWrt already has there is taken over.
    for (interface, owner) in &mut found {
        if interface.kind == InterfaceKind::Wireguard {
            let own = |s: &&Section| wireguard::is_ours(s) && s.id == interface.name;
            *owner = sections.iter().find(own);
            taken.extend(owner.map(|s| s.id.as_str()));
        }
        if interface.kind != InterfaceKind::Pppoe {
            continue;
        }
        let source = value(interface.config, "source-interface").map(|s| device(tree, s));
        let mut candidates = sections.iter().filter(|s| s.kind == "interface");
        *owner = candidates
            .clone()
            .find(|s| s.marked() && s.is(PPPOE_NAME, &interface.name))
            .or_else(|| {
                candidates.find(|s| {
                    is_pppoe(s) && !s.marked() && source.as_ref().is_some_and(|d| s.is("device", d))
                })
            })
            .filter(|s| !taken.contains(&s.id.as_str()));
        taken.extend(owner.map(|s| s.id.as_str()));
    }
    let mut take = |devices: &[&str]| {
        let candidates = || {
            sections
                .iter()
                .filter(|s| s.kind == "interface" && !ipv6::is_client(s))
                .filter(|s| !(is_pppoe(s) && s.marked()))
                .filter(|s| devices.iter().any(|d| s.is("device", d)))
                .filter(|s| !taken.contains(&s.id.as_str()))
        };
        let section = candidates()
            .find(|s| s.marked())
            .or_else(|| candidates().next())?;
        taken.push(section.id.as_str());
        Some(section)
    };
    let ports = |i: &Interface| !i.kind.is_tunnel();
    for (interface, owner) in found.iter_mut().filter(|(i, _)| ports(i)) {
        *owner = take(&[&interface.device]);
    }
    let bridges = instances(tree, "interfaces bridge");
    let members = members(tree);
    let without = |(i, owner): &&mut (Interface, Option<&Section>)| ports(i) && owner.is_none();
    for (interface, owner) in found.iter_mut().filter(without) {
        let name = interface.name.as_str();
        let vlan1 = format!("{name}.1");
        let mut replaced = vec![name];
        let is_bridge = bridges.iter().any(|(b, _)| *b == name);
        if is_bridge {
            replaced.push(&vlan1);
            let own = members.iter().filter(|m| m.bridge == name);
            replaced.extend(own.map(|m| m.port));
        }
        let mut old_bridges = Vec::new();
        for s in sections.iter().filter(|s| s.is("type", "bridge")) {
            let bridge = s.values("name").first().map_or("", String::as_str);
            let gone = !bridges.iter().any(|(b, _)| *b == bridge);
            if gone
                && s.values("ports")
                    .iter()
                    .any(|p| replaced.contains(&p.as_str()))
            {
                old_bridges.extend([bridge.to_string(), format!("{bridge}.1")]);
            }
        }
        replaced.extend(old_bridges.iter().map(String::as_str));
        *owner = take(&replaced);
    }
    found
}

/// Name of the interface section that belongs to `name` after a commit.
pub fn section_name(sections: &[Section], tree: &Node, name: &str) -> String {
    assign(sections, tree)
        .iter()
        .find(|(i, _)| i.name == name)
        .map_or(new_id(name), |(i, owner)| i.section_id(*owner))
}
