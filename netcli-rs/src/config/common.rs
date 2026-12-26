//! Settings that several features have.
use super::param::ParamType;
use super::schema::{flag, leaf, node, Schema};

pub const DESCRIPTION: Schema = leaf("description", "Description", ParamType::Text);

pub const DISABLE_ENTRY: Schema = flag("disable", "Disable this entry");

pub const PORT_NUMBER: ParamType = ParamType::Number(1, 65_535, &[("<1-65535>", "Port number")]);

/// `service`, where every feature adds its own ones.
pub const fn service(children: &'static [Schema]) -> Schema {
    node("service", "Services", children)
}

/// `system`, the same.
pub const fn system(children: &'static [Schema]) -> Schema {
    node("system", "System parameters", children)
}
