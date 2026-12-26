//! PPPoE clients.
use super::*;

/// Options of a PPPoE section, cleared when it stops being one.
const PPPOE_OPTIONS: [&str; 9] = [
    "ac",
    "defaultroute",
    "host_uniq",
    "ipv6",
    "mtu",
    "peerdns",
    "password",
    "service",
    "username",
];

/// netifd's name for the device of the connection; tells which interface of
/// the tree a section belongs to.
pub(super) const PPPOE_NAME: &str = "pppname";

/// Whether a section is a PPPoE client.
pub(super) fn is_pppoe(s: &Section) -> bool {
    s.kind == "interface" && s.is("proto", "pppoe")
}

/// A PPPoE client. Returns its section.
pub(super) fn translate(
    e: &mut Edits,
    tree: &Node,
    interface: &Interface,
    owner: Option<&Section>,
) -> Result<String, String> {
    let fail = |why: String| format!("[{}] {why}", interface.path);
    let config = interface.config;
    let Some(source) = value(config, "source-interface") else {
        return Err(fail("'source-interface' must be set".into()));
    };
    check_port(tree, source).map_err(fail)?;
    if source.starts_with("pppoe") || source.starts_with("wg") {
        return Err(fail(format!("{source} cannot be the source-interface")));
    }
    let username = values(config, "authentication username");
    let password = values(config, "authentication password");
    if username.is_empty() || password.is_empty() {
        return Err(fail(
            "'authentication' needs 'username' and 'password'".into(),
        ));
    }
    let id = interface.section_id(owner);
    if owner.is_none() {
        if e.sections.iter().any(|s| s.id == id) {
            return Err(fail(format!("the UCI section 'network.{id}' is in use")));
        }
        e.create(&id, "interface");
    }
    let source_down = interfaces(tree)
        .iter()
        .any(|i| i.name == source && i.disabled);
    let device = device(tree, source);
    let flag = |on: bool, value: &'static str| if on { vec![value] } else { vec![] };
    let options = [
        ("netcli", vec!["1"]),
        ("proto", vec!["pppoe"]),
        ("device", vec![device.as_str()]),
        (PPPOE_NAME, vec![interface.name.as_str()]),
        ("username", username),
        ("password", password),
        ("ac", values(config, "access-concentrator")),
        ("service", values(config, "service-name")),
        ("host_uniq", values(config, "host-uniq")),
        ("mtu", values(config, "mtu")),
        (
            "ipv6",
            vec![if ipv6::wants_client(config) { "1" } else { "0" }],
        ),
        (
            "defaultroute",
            flag(config.get("no-default-route").is_some(), "0"),
        ),
        (
            "metric",
            vec![value(config, "default-route-distance").unwrap_or(STATIC_DISTANCE)],
        ),
        ("peerdns", flag(config.get("no-peer-dns").is_some(), "0")),
        ("disabled", flag(interface.disabled || source_down, "1")),
    ];
    for (name, values) in &options {
        e.option(&id, name, values);
    }
    Ok(id)
}

/// A PPPoE interface left the tree.
pub(super) fn release(e: &mut Edits, s: &Section) {
    if s.values(PPPOE_NAME).first() == Some(&s.id) {
        e.delete(&s.id);
        return;
    }
    // the provider's account stays in no file that the tree does not have
    for option in PPPOE_OPTIONS {
        e.option(&s.id, option, &[]);
    }
    e.option(&s.id, PPPOE_NAME, &[]);
    e.option(&s.id, "metric", &[]);
    e.option(&s.id, "proto", &["none"]);
    e.option(&s.id, "disabled", &["1"]);
}
