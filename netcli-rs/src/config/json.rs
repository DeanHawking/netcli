//! A tree as JSON.
use super::schema::{Kind, Schema};
use super::tree::Node;

/// A tree as JSON: a value is a string, several are
/// a list. Comments are left out.
pub fn to_json(schemas: &[Schema], tree: &Node) -> String {
    format!("{}\n", json_object(schemas, tree))
}

fn json_object(schemas: &[Schema], tree: &Node) -> String {
    let object = |members: Vec<String>| format!("{{{}}}", members.join(", "));
    let known = schemas.iter().filter_map(|s| Some((s, tree.get(s.name)?)));
    let members = known.map(|(s, node)| {
        let mut values = node.names().map(json_string);
        let value = match s.kind {
            Kind::Node(children) => json_object(children, node),
            Kind::Tag(_, children) => object(
                node.names()
                    .filter_map(|name| Some((name, node.get(name)?)))
                    .map(|(n, c)| format!("{}: {}", json_string(n), json_object(children, c)))
                    .collect(),
            ),
            Kind::Leaf(_) => values.next().unwrap_or_default(),
            Kind::Multi(_) => format!("[{}]", values.collect::<Vec<_>>().join(", ")),
            Kind::Flag => "{}".into(),
        };
        format!("{}: {value}", json_string(s.name))
    });
    object(members.collect())
}

/// Values have no control characters, see `ParamType`.
fn json_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::super::text::tests::{tree, ETH0};
    use super::*;
    use crate::features::REGISTRY;

    #[test]
    fn json_form() {
        let t = tree(&[ETH0, &["system", "name-server", "1.1.1.1"]]);
        assert_eq!(
            to_json(REGISTRY.parts.tree, &t),
            "{\"interfaces\": {\"ethernet\": {\"eth0\": {\"address\": [\"10.0.0.1/24\"]}}}, \
             \"system\": {\"name-server\": [\"1.1.1.1\"]}}\n"
        );
        assert_eq!(json_string(r#"a"b\c"#), r#""a\"b\\c""#);
    }
}
